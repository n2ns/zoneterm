//! Notification center actions.

use super::*;

impl Workspace {
    /// Mute or unmute system notifications for a distribution and directory.
    pub(crate) fn toggle_mute(&mut self, key: (String, String), cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.settings.muted_dirs.remove(&key) {
            self.settings.muted_dirs.insert(key.clone());
        }
        self.save_settings(cx);
    }

    pub(crate) fn mark_all_read(&mut self, cx: &mut Context<Self>) {
        self.alerts.inbox.mark_all_read();
        cx.notify();
    }

    /// Open a notification: switch to its terminal, or mark it read if the terminal closed.
    pub(crate) fn open_notice(&mut self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.contains(id) {
            self.overlays.menu = None;
            self.activate(id, cx);
            self.focus.focus(win, cx);
        } else {
            self.alerts.inbox.mark_read(id);
            cx.notify();
        }
    }
}
