//! Window chrome actions: full screen, title-bar menus and the status bar.

use super::*;
use crate::root;

impl Workspace {
    pub(crate) fn toggle_fullscreen(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.cancel_terminal_drag(win, cx);
        self.projects.cancel_resize();
        self.end_sidebar_drag();
        self.overlays.menu = None;
        self.overlays.context_menu = None;
        self.overlays.launcher = None;
        self.overlays.revealed = None;
        if !win.is_fullscreen() {
            crate::placement::save(win, cx, &self.storage);
        }
        win.toggle_fullscreen();
        self.focus.focus(win, cx);
        cx.notify();
    }

    // GPUI applies native full screen asynchronously. Always lay out the frame
    // for the actual window state, including transitions initiated by the OS.
    // Full screen on macOS keeps the title bar and sidebar, because the system slides its own
    // menu bar and window buttons over the top edge.
    pub(crate) fn sync_fullscreen(&mut self, win: &Window) {
        self.fullscreen = !cfg!(target_os = "macos") && win.is_fullscreen();
        if !self.fullscreen
            || self.overlays.preferences.is_some()
            || self.overlays.blocks_chrome()
            || self.overlays.search.is_some()
        {
            self.overlays.revealed = None;
        }
    }

    pub(crate) fn fullscreen_titlebar_visible(&self) -> bool {
        self.fullscreen
            && (self.overlays.revealed == Some(FullscreenPanel::TitleBar)
                || self
                    .overlays
                    .menu
                    .is_some_and(|m| !m.in_footer() && m != Menu::Layout))
    }

    pub(crate) fn fullscreen_sidebar_visible(&self) -> bool {
        self.fullscreen
            && (self.overlays.revealed == Some(FullscreenPanel::Sidebar)
                || self.overlays.menu == Some(Menu::Layout))
    }

    pub(crate) fn reveal_panel(&mut self, panel: Option<FullscreenPanel>, cx: &mut Context<Self>) {
        if self.overlays.revealed != panel {
            self.overlays.revealed = panel;
            cx.notify();
        }
    }

    pub(crate) fn toggle_menu(&mut self, menu: Menu, win: &mut Window, cx: &mut Context<Self>) {
        self.focus_workspace(win, cx);
        self.text.cancel_composition();
        self.overlays.menu = (self.overlays.menu != Some(menu)).then_some(menu);
        cx.notify();
    }

    /// Move between title-bar menus while one is open.
    pub(crate) fn hover_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.overlays.menu = Some(menu);
        cx.notify();
    }

    pub(crate) fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.overlays.menu = None;
        cx.notify();
    }

    /// Run a command chosen in a title-bar menu.
    pub(crate) fn run_menu_command(
        &mut self,
        action: Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.overlays.menu = None;
        // The macOS menu bar stays available while the search has the text input. Only these
        // leave it there.
        if self.overlays.search.is_some() && !matches!(action, Action::Paste | Action::Fullscreen) {
            self.text.cancel_composition();
            self.overlays.search = None;
        }
        self.focus.focus(win, cx);
        self.run_shortcut(action, win, cx);
        cx.notify();
    }

    /// Switch to a terminal chosen in a menu.
    pub(crate) fn switch_from_menu(&mut self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        self.overlays.menu = None;
        self.activate(id, cx);
        self.focus.focus(win, cx);
    }

    pub(crate) fn copy_current_directory(&self, cx: &mut Context<Self>) {
        if let Some(path) = self.status_path() {
            clipboard::write(cx, path.to_string());
        }
    }

    /// Without a workspace there is no current folder.
    pub(crate) fn status_path(&self) -> Option<gpui::SharedString> {
        let root = self.project_root()?;
        let tab = self.current();
        let path = tab.map_or(self.directory(), |tab| tab.cwd.as_str());
        // A nested SSH shell can name its own directory. Keep the full monitored path
        // when the login shell just abbreviated its home directory in the title.
        if let Some(tab) = tab
            && let Some((host, dir)) = tab.title.split_once(':')
            && let Some((user, _)) = host.split_once('@')
            && tab.title.chars().count() < crate::session::TITLE_LIMIT
        {
            // VTE trims the OSC title. Compare like with like, but copy the
            // original cwd, including whitespace in the last folder name.
            let dir = dir.trim_start();
            let monitored = path.trim_end();
            let abbreviated = dir
                .strip_prefix('~')
                .filter(|tail| tail.is_empty() || tail.starts_with('/'))
                .and_then(|tail| monitored.strip_suffix(tail))
                .is_some_and(|home| home.rsplit('/').next() == Some(user));
            if dir != monitored && !abbreviated && dir.starts_with(['~', '/']) {
                return Some(dir.to_owned().into());
            }
        }
        (!path.is_empty()).then(|| root::folder(&self.hosts().host_of(root), path).into())
    }

    pub(crate) fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }
}
