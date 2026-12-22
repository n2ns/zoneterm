use gpui::{
    Context, Pixels, Point, ScrollStrategy, Size, Task, UniformListScrollHandle, Window,
    prelude::*, px, size,
};

use crate::Workspace;

pub(super) fn parent_path(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .filter(|p| !p.is_empty())
        .unwrap_or("/")
}

pub(crate) struct FolderPicker {
    pub(crate) path: String,
    entries: Vec<String>,
    pub(crate) visible: Vec<usize>,
    pub(crate) resize_origin: Option<(Point<Pixels>, Size<Pixels>)>,
    resize_preview: Option<Size<Pixels>>,
    pub(crate) selected: Option<usize>,
    pub(crate) scroll: UniformListScrollHandle,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
    // Cancel pending callbacks on navigation or close so late results cannot replace the new listing.
    pub(crate) _load: Task<()>,
}

impl FolderPicker {
    pub(super) fn filter(&mut self, show_hidden: bool) {
        self.visible.clear();
        self.visible.extend(
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(i, name)| (show_hidden || !name.starts_with('.')).then_some(i)),
        );
        self.selected = None;
        self.scroll = Default::default();
    }

    pub(crate) fn entry(&self, index: usize) -> Option<&str> {
        self.visible.get(index).map(|&i| self.entries[i].as_str())
    }

    fn child(&self, index: usize) -> Option<String> {
        let name = self.entry(index)?;
        Some(format!("{}/{name}", self.path.trim_end_matches('/')))
    }
}

impl Workspace {
    pub(crate) fn picker_size(&self, window: &Window) -> Size<Pixels> {
        let preferred = self
            .overlays
            .picker
            .as_ref()
            .and_then(|picker| picker.resize_preview)
            .or(self.settings.picker_size)
            .unwrap_or_else(|| size(self.settings.ui_extent(752.), px(484.)));
        Self::fit_picker(preferred, window.viewport_size())
    }

    fn fit_picker(preferred: Size<Pixels>, viewport: Size<Pixels>) -> Size<Pixels> {
        size(
            preferred
                .width
                .max(px(520.))
                .min((viewport.width - px(44.)).max(px(0.))),
            preferred
                .height
                .max(px(300.))
                .min((viewport.height - px(48.)).max(px(0.))),
        )
    }

    pub(crate) fn start_picker_resize(&mut self, point: Point<Pixels>, current: Size<Pixels>) {
        if let Some(picker) = &mut self.overlays.picker {
            picker.resize_origin = Some((point, current));
        }
    }

    pub(crate) fn resize_picker(
        &mut self,
        point: Point<Pixels>,
        window: &Window,
        finish: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(picker) = &mut self.overlays.picker else {
            return;
        };
        let Some((start, original)) = picker.resize_origin else {
            return;
        };
        // The centered dialog expands on both sides of each axis.
        let requested = size(
            original.width + (point.x - start.x) * 2.,
            original.height + (point.y - start.y) * 2.,
        );
        let adjusted = Self::fit_picker(requested, window.viewport_size());
        if finish {
            picker.resize_origin = None;
            picker.resize_preview = None;
            if adjusted != original {
                self.settings.picker_size = Some(adjusted);
                self.save_settings(cx);
                return;
            }
        } else {
            picker.resize_preview = Some(adjusted);
        }
        cx.notify();
    }

    pub(crate) fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlays.menu = None;
        if self.ssh_alias().is_some() {
            self.error = Some(n2n_terminal::dirs::no_ssh().into());
            cx.notify();
            return;
        }
        self.focus.focus(window, cx);
        self.pointer.pressed.clear();
        self.text.cancel_composition();
        let path = if self.host.directory.starts_with('/') && !self.host.directory.starts_with("//")
        {
            self.host.directory.clone()
        } else {
            "/".into()
        };
        self.browse(path, cx);
    }

    pub(crate) fn browse(&mut self, path: String, cx: &mut Context<Self>) {
        let host = self.host.name.clone();
        let directory = path.clone();
        let (owner, query) = n2n_terminal::host::Query::cancellable();
        let read = cx.background_spawn(async move { query.list(&host, &directory) });
        let load = cx.spawn(async move |view, cx| {
            let result = read.await;
            drop(owner);
            let _ = view.update(cx, |this, cx| {
                if let Some(picker) = &mut this.overlays.picker {
                    picker.loading = false;
                    match result {
                        Ok(names) => {
                            picker.entries = names;
                            picker.filter(this.settings.show_hidden_directories);
                        }
                        Err(message) => picker.error = Some(message),
                    }
                    cx.notify();
                }
            });
        });
        self.overlays.picker = Some(FolderPicker {
            path,
            entries: Vec::new(),
            visible: Vec::new(),
            resize_origin: None,
            resize_preview: None,
            selected: None,
            scroll: Default::default(),
            loading: true,
            error: None,
            _load: load,
        });
        cx.notify();
    }

    pub(crate) fn enter_folder(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(path) = self.overlays.picker.as_ref().and_then(|p| p.child(index)) {
            self.browse(path, cx);
        }
    }

    pub(crate) fn folder_key(&mut self, key: &str, win: &mut Window, cx: &mut Context<Self>) {
        let Some(picker) = &mut self.overlays.picker else {
            return;
        };
        match key {
            "escape" => self.overlays.picker = None,
            "backspace" | "left" if picker.path != "/" => {
                let path = parent_path(&picker.path).to_owned();
                self.browse(path, cx);
            }
            "down" | "up" if !picker.visible.is_empty() => {
                let last = picker.visible.len() - 1;
                let i = if key == "down" {
                    picker.selected.map_or(0, |i| (i + 1).min(last))
                } else {
                    picker.selected.map_or(last, |i| i.saturating_sub(1))
                };
                picker.selected = Some(i);
                picker.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
            }
            "right" => {
                if let Some(index) = picker.selected {
                    self.enter_folder(index, cx);
                }
            }
            "enter" if !picker.loading && picker.error.is_none() => {
                let path = picker
                    .selected
                    .and_then(|i| picker.child(i))
                    .unwrap_or_else(|| picker.path.clone());
                self.overlays.picker = None;
                if self.projects.index(&path).is_some() {
                    self.switch_project(&path, cx);
                } else {
                    self.new_in_workspace(path, win, cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }
}
