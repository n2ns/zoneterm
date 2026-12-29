//! Closing terminals and the window, with confirmation for busy AI clients.

use super::*;
use crate::CloseTarget;

impl Workspace {
    pub(crate) fn other_unpinned(&self, keep: usize) -> impl Iterator<Item = &Tab> {
        self.tabs()
            .get(keep)
            .into_iter()
            .flat_map(|tab| self.project_tabs(&tab.directory))
            .filter(move |tab| tab.id != keep && !self.tabs().is_pinned(tab.id))
    }

    pub(crate) fn ask_close(&mut self, target: CloseTarget) {
        self.overlays.pending_close = Some(target);
        self.overlays.clicked = false;
        self.text.cancel_composition();
        self.overlays.menu = None;
        self.overlays.context_menu = None;
        self.pointer.pressed.clear();
    }

    pub(crate) fn save_window_state(&self, win: &Window, cx: &Context<Self>) {
        self.save_layout();
        crate::placement::save(win, cx, &self.storage);
    }

    pub(crate) fn request_window_close(&mut self, win: &Window, cx: &mut Context<Self>) -> bool {
        self.save_edit(cx);
        if self.overlays.pending_close.is_some() {
            return false;
        }
        if self.keep_unsaved(super::editor::Leave::Window, cx) {
            return false;
        }
        if !self.tabs.iter().any(Tab::protected) {
            self.save_window_state(win, cx);
            return true;
        }
        self.ask_close(CloseTarget::Window);
        cx.notify();
        false
    }
    pub(crate) fn cancel_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlays.pending_close = None;
        self.cancel_leave();
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// The close confirmation was accepted.
    pub(crate) fn confirm_close(
        &mut self,
        target: CloseTarget,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlays.pending_close != Some(target) {
            return;
        }
        self.overlays.pending_close = None;
        match target {
            CloseTarget::Unsaved => self.discard_changes(win, cx),
            CloseTarget::Changed => self.overwrite_file(win, cx),
            CloseTarget::Project(index) => {
                self.close_project(index, cx);
                self.focus.focus(win, cx);
            }
            CloseTarget::Tab(id) => {
                self.close_now(id, cx);
                self.focus.focus(win, cx);
            }
            CloseTarget::Others(id) => {
                if self.tabs.contains(id) {
                    let ids: Vec<_> = self.other_unpinned(id).map(|tab| tab.id).collect();
                    self.activate(id, cx);
                    for other in ids {
                        self.close_now(other, cx);
                    }
                }
                self.focus.focus(win, cx);
                cx.notify();
            }
            CloseTarget::Window => {
                self.save_window_state(win, cx);
                win.remove_window();
            }
        }
    }
}
