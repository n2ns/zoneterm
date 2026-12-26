//! File actions for the read-only explorer. Keep the destination bound to the
//! foreground client that owned the terminal when the context menu opened.
use super::{
    ContextMenu, Workspace, paste_bytes,
    preview_content::{self, Content, markdown::Document},
};
use crate::{session::InputTarget, ui::drop_files::paths};
use alacritty_terminal::term::TermMode;
use gpui::{AppContext, Context, Pixels, Point, SharedString, Task, Window};
use std::sync::Arc;
use unicode_width::UnicodeWidthStr;
use zoneterm_engine::host::windows;

fn widest_line<'a>(lines: impl Iterator<Item = &'a str>) -> Option<usize> {
    let widths = lines.map(UnicodeWidthStr::width).enumerate();
    widths.max_by_key(|(_, n)| *n).map(|(i, _)| i)
}

pub(crate) struct FilePreview {
    pub path: SharedString,
    pub content: Option<gpui::Entity<Content>>,
    pub widest: Option<usize>,
    pub markdown: std::cell::RefCell<Option<crate::ui::markdown::Layout>>,
    pub scroll: gpui::UniformListScrollHandle,
    pub grip: crate::ui::scrollbar::Grip,
    _load: Task<()>,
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
        self.close_find(cx);
        self.text.cancel_composition();
        self.text.edit = None;
        self.overlays.menu = None;
        self.pointer.pressed.clear();
        self.focus.focus(win, cx);
        let host = self.host.name.clone();
        let source = path.clone();
        let (owner, query) = zoneterm_engine::host::Query::cancellable();
        let read = cx.background_spawn(async move {
            let content = preview_content::load(&query, &host, &source);
            let widest = match &content {
                Content::Text(lines) => widest_line(lines.iter().map(String::as_str)),
                Content::Styled(lines) => widest_line(lines.iter().map(|line| line.text.as_ref())),
                _ => None,
            };
            (content, widest)
        });
        // Replacing this task cancels the previous query, even on a rapid A-B-A switch.
        let load = cx.spawn(async move |view, cx| {
            let (content, widest) = read.await;
            drop(owner);
            let document = match &content {
                Content::Markdown(document) => Some(Arc::downgrade(document)),
                _ => None,
            };
            let _ = view.update(cx, |app, cx| {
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
                    cx.notify();
                }
            });
            if let Some(document) = document {
                cx.background_spawn(async move { Document::highlight(&document) })
                    .await;
                let _ = view.update(cx, |_, cx| cx.notify());
            }
        });
        self.overlays.preview = Some(FilePreview {
            path,
            content: None,
            widest: None,
            markdown: Default::default(),
            scroll: Default::default(),
            grip: Default::default(),
            _load: load,
        });
        cx.notify();
    }

    pub(crate) fn close_preview(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.overlays.preview = None;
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
        let destination = self.tabs.active.and_then(|id| {
            let tab = self.tabs.live(id)?;
            let target = tab.session.input_target(tab.agent, tab.thread.clone())?;
            let text = if self.host.name == windows::NAME {
                paths::windows_reference(&path, tab.cmd)
            } else {
                paths::reference(&path, tab.agent.is_some())?
            };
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
        if self.tabs.active != Some(id) || self.overlays.protects_confirmation() {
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
