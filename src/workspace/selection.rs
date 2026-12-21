//! Selection, pane membership and terminal focus reporting.
use super::*;
use crate::order::pane_insert_index;

impl Workspace {
    pub(super) fn focused_terminal(&self) -> Option<usize> {
        self.tabs.active.filter(|_| {
            self.window_active
                && self.overlays.preview.is_none()
                && self.overlays.preferences.is_none()
                && !self.overlays.protects_confirmation()
        })
    }

    pub(super) fn set_window_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.window_active = active;
        self.report_focus();
        cx.notify();
    }

    /// Send focus in/out (CSI I / CSI O) when the focused terminal changes, to
    /// terminals whose programs enabled focus reporting.
    pub(super) fn report_focus(&mut self) {
        let focused = self.focused_terminal();
        if focused == self.focus_reported {
            return;
        }
        if let Some(id) = focused {
            self.alerts.inbox.mark_read(id);
        }
        for (id, bytes) in [(self.focus_reported, b"\x1b[O"), (focused, b"\x1b[I")] {
            if let Some(tab) = id.and_then(|id| self.tabs.live(id))
                && tab.session.mode().contains(TermMode::FOCUS_IN_OUT)
            {
                tab.session.reply(bytes.to_vec());
            }
        }
        self.focus_reported = focused;
    }

    pub(super) fn sync_visible_tabs(&mut self, cx: &mut Context<Self>) {
        if self
            .overlays
            .find
            .as_ref()
            .is_some_and(|f| Some(f.id) != self.tabs.active)
        {
            self.close_find(cx);
        }
        for index in 0..self.tabs.len() {
            if Some(self.tabs[index].id) != self.tabs.active {
                self.tabs[index].cancel_restart_check();
            }
            let visible = self.panes.visible().contains(&self.tabs[index].id);
            if self.tabs[index].idle.set_visible(visible) {
                self.tabs[index].session.set_visible(visible);
            }
            if visible {
                self.wake_tab(index, cx);
            }
        }
    }

    pub(crate) fn activate(&mut self, id: usize, cx: &mut Context<Self>) {
        self.select_terminal(id, true, cx);
    }

    pub(super) fn select_terminal(
        &mut self,
        id: usize,
        expand_group: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.tabs.index_of(id) else {
            return;
        };
        if self.project_root() != Some(self.tabs[index].directory.as_str()) {
            let project = self.projects.ensure(&self.tabs[index].directory);
            self.load_project(project, cx);
        }
        let tab = &self.tabs[index];
        self.panes.select(id, self.tabs.active, |members| {
            let peers = self
                .tabs
                .iter()
                .filter(|t| t.directory == tab.directory && !self.tabs.is_pinned(t.id))
                .map(|t| (t.id, t.number));
            pane_insert_index(members, peers, tab.number)
        });
        self.overlays.context_menu = None;
        self.overlays.preview = None;
        if self.tabs.active != Some(id) || self.text.edit.is_some() {
            self.text.cancel_composition();
        }
        self.tabs.active = Some(id);
        self.host.directory.clone_from(&self.tabs[index].cwd);
        self.text.edit = None;
        self.error = None;
        self.sync_visible_tabs(cx);
        self.pointer.pressed.clear();
        if expand_group {
            self.sidebar.collapsed.remove(&self.tabs[index].directory);
        }
        self.reveal_tab(id);
        cx.notify();
    }

    pub(crate) fn relocate(
        &mut self,
        id: usize,
        dest: crate::panes::Destination,
        cx: &mut Context<Self>,
    ) {
        if !self
            .tabs
            .get(id)
            .is_some_and(|tab| self.project_root() == Some(&tab.directory))
        {
            return;
        }
        if self.panes.relocate(id, dest, &self.tabs.pinned) {
            self.activate(id, cx);
        }
    }

    pub(super) fn split_right(&mut self, id: usize, target: usize, cx: &mut Context<Self>) {
        self.relocate(
            id,
            crate::panes::Destination::Split {
                target,
                before: false,
            },
            cx,
        );
    }

    pub(crate) fn collapse(&mut self, id: usize, win: &Window, cx: &mut Context<Self>) {
        let area = self.pane_area(win);
        if let Some(next) = self.panes.collapse(id, area, &self.tabs.pinned) {
            self.activate(
                if self.tabs.active == Some(id) {
                    next
                } else {
                    self.tabs.active.unwrap_or(next)
                },
                cx,
            );
        }
    }

    pub(crate) fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if self.tabs.reorder(from, to) {
            cx.notify();
        }
    }

    pub(super) fn cycle_terminal(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .ordered_sessions()
            .position(|id| Some(id) == self.tabs.active)
        else {
            return;
        };
        if let Some(next) = crate::order::cycle_index(index, self.project_tab_count(), forward) {
            let id = self.ordered_sessions().nth(next).unwrap();
            self.activate(id, cx);
        }
        self.focus.focus(window, cx);
    }
}
