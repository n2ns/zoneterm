//! The context menu of a terminal tab.

use super::*;
use gpui::Point;

impl Workspace {
    pub(crate) fn show_tab_menu(
        &mut self,
        id: usize,
        position: Point<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlays.pending_close.is_some() || !self.tabs.contains(id) {
            return;
        }
        self.overlays.menu = None;
        self.overlays.context_menu = Some((ContextMenu::Tab(id), position));
        self.overlays.clicked = false;
        self.text.cancel_composition();
        self.pointer.pressed.clear();
        self.focus_workspace(win, cx);
        cx.notify();
    }

    /// Run a tab context-menu item if the menu still belongs to `id`.
    pub(crate) fn run_tab_menu_item(
        &mut self,
        id: usize,
        run: fn(&mut Self, usize, &mut Window, &mut Context<Self>),
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlays.tab_menu_id() != Some(id) {
            return;
        }
        self.overlays.context_menu = None;
        self.focus.focus(win, cx);
        run(self, id, win, cx);
        cx.notify();
    }

    pub(crate) fn open_tab_theme(&mut self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        self.activate(id, cx);
        self.open_settings(win, cx);
        self.select_settings_section(super::preferences::page::Section::Appearance, win, cx);
        self.select_theme_scope(crate::theme::Scope::Tab, cx);
    }

    pub(crate) fn close_context_menu(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.overlays.context_menu = None;
        self.focus.focus(win, cx);
        cx.notify();
    }
}
