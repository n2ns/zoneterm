//! File previews and the file actions of the explorer. Keep the destination bound to the
//! foreground client that owned the terminal when the context menu opened.
use super::{
    ContextMenu, Workspace,
    editor::{Editor, Leave},
    paste_bytes,
    preview_content::{self, Content, markdown::Document},
};
use crate::session::InputTarget;
use crate::{scroll::Blocks, theme::Ink};
use alacritty_terminal::term::TermMode;
use gpui::{AppContext, Context, Pixels, Point, SharedString, Task, Window};
use gpui_base::text::editor_host::RenderContext;
use std::{rc::Rc, sync::Arc};
use unicode_width::UnicodeWidthStr;
use zoneterm_engine::host::{self, Host, Query};

fn widest_line<'a>(lines: impl Iterator<Item = &'a str>) -> Option<usize> {
    let widths = lines.map(UnicodeWidthStr::width).enumerate();
    widths.max_by_key(|(_, n)| *n).map(|(i, _)| i)
}

pub(crate) struct FilePreview {
    pub host: Host,
    pub path: SharedString,
    /// The text can be edited.
    pub editable: bool,
    pub editor: Option<Editor>,
    pub content: Option<gpui::Entity<Content>>,
    pub widest: Option<usize>,
    pub markdown: std::cell::RefCell<Option<MarkdownLayout>>,
    pub scroll: gpui::UniformListScrollHandle,
    pub grip: crate::scroll::Grip,
    load: Task<()>,
}

impl FilePreview {
    pub fn unsaved(&self) -> bool {
        self.editor.as_ref().is_some_and(|editor| editor.unsaved)
    }
}

/// The ink, the text font and size, and the code font and size.
pub(crate) type Appearance = (Ink, SharedString, u32, SharedString, u32);

/// Rendered blocks and their measured heights, kept until the document or its fonts change.
pub(crate) struct MarkdownLayout {
    pub(crate) document: Arc<Document>,
    pub(crate) highlighted: bool,
    pub(crate) appearance: Appearance,
    pub(crate) blocks: Blocks,
    pub(crate) context: Rc<RenderContext>,
}

pub(crate) struct FileMenu {
    destination: Option<(usize, InputTarget, String)>,
}

impl FileMenu {
    pub fn available(&self) -> bool {
        self.destination.is_some()
    }
}

impl Workspace {
    pub(crate) fn preview_file(
        &mut self,
        path: SharedString,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A click on the edited file itself changes nothing.
        if self.overlays.unsaved()
            && let Some(preview) = &self.overlays.preview
            && preview.path == path
            && preview.host == self.hosts.current().id
        {
            return;
        }
        if !self.keep_unsaved(Leave::Open(path.clone()), cx) {
            self.open_preview(path, false, win, cx);
        }
    }

    /// Read the file and show it, in an editor if `edit`. Unsaved changes are gone.
    pub(super) fn open_preview(
        &mut self,
        path: SharedString,
        edit: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_find(cx);
        self.text.cancel_composition();
        self.text.edit = None;
        self.overlays.menu = None;
        self.pointer.pressed.clear();
        self.focus.focus(win, cx);
        // The preview can outlive a switch to a workspace on another host.
        let host = match &self.overlays.preview {
            Some(preview) if edit => preview.host.clone(),
            _ => self.hosts.current().id.clone(),
        };
        let (source, reader) = (path.clone(), host.clone());
        self.overlays.preview = Some(FilePreview {
            host,
            path,
            editable: false,
            editor: None,
            content: None,
            widest: None,
            markdown: Default::default(),
            scroll: Default::default(),
            grip: Default::default(),
            load: Task::ready(()),
        });
        let (owner, query) = Query::cancellable();
        let read =
            cx.background_spawn(async move { preview_content::load(&query, &reader, &source) });
        self.show_content(read, Some(owner), edit, win, cx);
        cx.notify();
    }

    /// Show the content once it is read, together with the bytes of a file that can be edited.
    /// Replacing the task cancels the query of `owner`, even on a rapid A-B-A switch.
    pub(super) fn show_content(
        &mut self,
        read: Task<(Content, Option<Vec<u8>>)>,
        owner: Option<Arc<()>>,
        edit: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read = cx.background_spawn(async move {
            let (content, data) = read.await;
            let widest = match &content {
                Content::Text(lines) => widest_line(lines.iter().map(String::as_str)),
                Content::Styled(lines) => widest_line(lines.iter().map(|line| line.text.as_ref())),
                _ => None,
            };
            (content, widest, data)
        });
        let load = cx.spawn_in(win, async move |view, cx| {
            let (content, widest, data) = read.await;
            drop(owner);
            let document = match &content {
                Content::Markdown(document) => Some(Arc::downgrade(document)),
                _ => None,
            };
            let _ = view.update_in(cx, |app, win, cx| {
                if let Some(preview) = &mut app.overlays.preview {
                    preview.content = Some(cx.new(|cx: &mut Context<Content>| {
                        if matches!(content, Content::Image(_)) {
                            cx.on_release(|content, cx| {
                                if let Content::Image(image) = content {
                                    cx.drop_image(image.clone(), None);
                                }
                            })
                            .detach();
                        }
                        content
                    }));
                    preview.widest = widest;
                    preview.editable |= data.is_some();
                    cx.notify();
                }
                if let Some(data) = data.filter(|_| edit) {
                    app.start_editor(data, win, cx);
                }
            });
            if let Some(document) = document {
                cx.background_spawn(async move { Document::highlight(&document) })
                    .await;
                let _ = view.update(cx, |_, cx| cx.notify());
            }
        });
        if let Some(preview) = &mut self.overlays.preview {
            preview.load = load;
        }
    }

    pub(crate) fn close_preview(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.yield_preview(cx);
        self.focus.focus(win, cx);
        cx.notify();
    }

    pub(crate) fn show_file_menu(
        &mut self,
        path: SharedString,
        position: Point<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let destination = self.active().and_then(|id| {
            let tab = self.tabs.live(id)?;
            let target = tab.session.input_target(tab.agent, tab.thread.clone())?;
            let host = &self.hosts.current().id;
            let text = host::file_reference(host, &path, tab.agent.is_some(), tab.cmd)?;
            Some((id, target, text))
        });
        self.text.cancel_composition();
        self.pointer.pressed.clear();
        self.overlays.menu = None;
        self.overlays.context_menu = Some((ContextMenu::File(FileMenu { destination }), position));
        self.overlays.clicked = false;
        self.focus.focus(win, cx);
        cx.notify();
    }

    pub(crate) fn send_tree_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some((ContextMenu::File(menu), _)) = self.overlays.context_menu.take() else {
            return;
        };
        cx.notify();
        let Some((id, target, text)) = menu.destination else {
            return;
        };
        if self.active() != Some(id) || self.overlays.protects_confirmation() {
            return;
        }
        let Some(tab) = self.tabs.live_mut(id) else {
            return;
        };
        tab.cancel_restart_check();
        if target.deliver(&tab.session, |mode| {
            paste_bytes(&text, mode.contains(TermMode::BRACKETED_PASTE))
        }) {
            self.text.edit = None;
            self.close_find(cx);
            self.close_preview(win, cx);
        } else {
            self.error = Some(
                tr!(
                    "终端会话已切换，请重新选择文件",
                    "The terminal session changed. Select the file again."
                )
                .into(),
            );
        }
    }
}

#[test]
fn the_widest_line_is_measured_by_columns() {
    // More bytes, but fewer columns.
    let lines = ["\u{4e2d}\u{6587}\u{5b57}", "eight ch"];
    assert_eq!(widest_line(lines.into_iter()), Some(1));
}
