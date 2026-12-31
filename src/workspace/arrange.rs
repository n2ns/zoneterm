//! Pane actions: arranging, merging, resizing and zooming.

use super::*;
use crate::panes::{Arrangement, Destination, Direction, Divider, DividerId};
use crate::session::Launch;

fn min_panes(mode: Arrangement) -> usize {
    if mode == Arrangement::Grid { 4 } else { 2 }
}

impl Workspace {
    pub(crate) fn merge_neighbor(
        &mut self,
        id: usize,
        direction: Direction,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.projects.panes().index(id) else {
            return;
        };
        if let Some(i) = self.projects.panes().layout().neighbor(
            index,
            self.projects.panes().len(),
            self.pane_area(window),
            direction,
        ) {
            let target = self.projects.panes()[i];
            let slot = self.projects.panes().members(target).len();
            self.relocate(id, Destination::Merge { target, slot }, cx);
        }
    }

    pub(crate) fn arrange(&mut self, mode: Arrangement, win: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.active() else {
            return;
        };
        if self.projects.panes().len() < min_panes(mode) {
            self.new_near(active, LaunchTarget::Arrange(mode), win, cx);
        } else {
            self.arrange_with(mode, None, win, cx);
        }
    }

    /// Arrange the panes and start `launch`, or a shell, in each missing one.
    pub(super) fn arrange_with(
        &mut self,
        mode: Arrangement,
        launch: Option<Launch>,
        win: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.active() else {
            return;
        };
        self.projects.arrange(mode, self.pane_area(win));
        // Only a failure below may skip activation. Activation clears older errors anyway.
        self.error = None;
        let directory = self.directory().to_owned();
        for _ in self.projects.panes().len()..min_panes(mode) {
            let last = self.projects.panes().last().copied();
            self.launch_at(directory.clone(), last, launch.clone(), cx);
            if self.error.is_some() {
                break;
            }
        }
        if self.error.is_none() {
            self.activate(active, cx);
        }
        cx.notify();
    }

    pub(crate) fn start_divider_drag(&mut self, id: DividerId, offset: f32) {
        if let Some(layout) = self.projects.layout_mut() {
            layout.start_resize(id, offset);
        }
    }

    pub(crate) fn drag_divider(&mut self, divider: Divider, position: f32) {
        if let Some(layout) = self.projects.layout_mut() {
            layout.drag_divider(divider, position);
        }
    }

    pub(crate) fn end_divider_drag(&mut self) {
        self.projects.cancel_resize();
    }

    pub(crate) fn zoom_pane(&mut self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(win, cx);
        self.activate(id, cx);
        if let Some(layout) = self.projects.layout_mut() {
            layout.toggle_zoom(id);
        }
        self.sync_visible_tabs(cx);
        cx.notify();
    }
}
