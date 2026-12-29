//! Selection, pane membership and terminal focus reporting.
use super::*;
use crate::{inbox::Inbox, tabs::Tabs};

/// Native window activation and DECSET 1004 reporting are independent of the
/// GPUI focus handle shared by the text fields.
pub(super) struct TerminalFocus {
    pub(super) active: bool,
    pub(super) reported: Option<usize>,
}

impl TerminalFocus {
    pub(super) fn new(active: bool) -> Self {
        Self {
            active,
            reported: None,
        }
    }

    fn target(&self, active: Option<usize>, overlays: &overlays::Overlays) -> Option<usize> {
        active.filter(|_| {
            self.active
                && overlays.preview.is_none()
                && overlays.preferences.is_none()
                && !overlays.protects_confirmation()
        })
    }

    fn report(&mut self, focused: Option<usize>, tabs: &Tabs, inbox: &mut Inbox) {
        if focused == self.reported {
            return;
        }
        if let Some(id) = focused {
            inbox.mark_read(id);
        }
        for (id, bytes) in [(self.reported, b"\x1b[O"), (focused, b"\x1b[I")] {
            if let Some(tab) = id.and_then(|id| tabs.live(id))
                && tab.session.mode().contains(TermMode::FOCUS_IN_OUT)
            {
                tab.session.reply(bytes.to_vec());
            }
        }
        self.reported = focused;
    }
}

impl Workspace {
    pub(super) fn clear_tab_input(&mut self, cx: &mut Context<Self>) {
        self.save_edit(cx);
        self.text.cancel_composition();
        self.pointer.pressed.clear();
    }

    pub(super) fn focused_terminal(&self) -> Option<usize> {
        self.terminal_focus.target(self.active(), &self.overlays)
    }

    pub(super) fn set_window_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.terminal_focus.active = active;
        if !active {
            self.save_edit(cx);
        }
        self.report_focus();
        cx.notify();
    }

    pub(super) fn report_focus(&mut self) {
        self.terminal_focus
            .report(self.focused_terminal(), &self.tabs, &mut self.alerts.inbox);
    }

    pub(super) fn sync_visible_tabs(&mut self, cx: &mut Context<Self>) {
        if self
            .overlays
            .find
            .as_ref()
            .is_some_and(|f| Some(f.id) != self.active())
        {
            self.close_find(cx);
        }
        for index in 0..self.tabs.len() {
            if Some(self.tabs[index].id) != self.active() {
                self.tabs[index].cancel_restart_check();
            }
            let visible = self
                .projects
                .panes()
                .visible()
                .contains(&self.tabs[index].id);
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
        self.overlays.context_menu = None;
        self.yield_preview(cx);
        self.save_edit(cx);
        if self.active() != Some(id) {
            self.text.cancel_composition();
        }
        self.projects.select_tab(&self.tabs, index);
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
        if self.projects.relocate(&self.tabs, id, dest) {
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
        if let Some(next) = self.projects.collapse(&self.tabs, id, area) {
            self.activate(next, cx);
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
            .position(|id| Some(id) == self.active())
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
