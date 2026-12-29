//! Window chrome actions: full screen, menus, sidebar, pane arrangement and the tab
//! context menu.

use super::*;
use crate::panes::{Arrangement, Destination, Direction, Divider, DividerId};
use crate::{root, session::Launch};
use gpui::Point;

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
}

impl Workspace {
    pub(crate) fn copy_current_directory(&self, cx: &mut Context<Self>) {
        if let Some(path) = self.status_path() {
            clipboard::write(cx, path.to_string());
        }
    }

    pub(crate) fn toggle_menu(&mut self, menu: Menu, win: &mut Window, cx: &mut Context<Self>) {
        self.focus_workspace(win, cx);
        self.text.cancel_composition();
        self.overlays.menu = (self.overlays.menu != Some(menu)).then_some(menu);
        cx.notify();
    }
    pub(crate) fn toggle_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.fullscreen() && self.overlays.preferences.is_none() {
            if self.fullscreen_sidebar_visible() {
                self.reveal_panel(None, cx);
            }
            return;
        }
        self.settings.sidebar_hidden = !self.settings.sidebar_hidden;
        self.sync_sidebar_visibility();
        self.focus.focus(window, cx);
        self.save_settings(cx);
    }

    pub(super) fn sync_sidebar_visibility(&mut self) {
        // Microsoft Pinyin keeps an open candidate popup at its original screen
        // position. Apply the requested layout once preedit ends or is cancelled.
        if self.sidebar.hidden == self.settings.sidebar_hidden || !self.text.marked.is_empty() {
            return;
        }
        self.sidebar.hidden = self.settings.sidebar_hidden;
        if let Some(id) = self.active() {
            self.reveal_tab(id);
        }
    }
}

impl Workspace {
    pub(crate) fn resize_sidebar(&mut self, x: gpui::Pixels, window: &Window) {
        let width = f32::from(window.viewport_size().width);
        let count = self
            .projects
            .panes()
            .layout()
            .outer_count(self.projects.panes().len());
        let value = self.sidebar_width(width, Some(f32::from(x).round()), count);
        if value != self.sidebar_width(width, self.sidebar.width, count) {
            self.sidebar.width = Some(value);
        }
    }
}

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
}

fn min_panes(mode: Arrangement) -> usize {
    if mode == Arrangement::Grid { 4 } else { 2 }
}

impl Workspace {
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

    /// Leave the rename field without renaming.
    pub(crate) fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.text.edit = None;
        self.text.cancel_composition();
        self.error = None;
        cx.notify();
    }

    pub(crate) fn dismiss_error(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
    }

    pub(crate) fn rename_selected(&self) -> bool {
        self.text.edit.as_ref().is_some_and(|edit| edit.selected)
    }

    /// Keep the name and continue at its end.
    pub(crate) fn deselect_rename(&mut self, cx: &mut Context<Self>) {
        if let Some(edit) = &mut self.text.edit {
            edit.selected = false;
            cx.notify();
        }
    }

    /// GPUI started dragging a tab.
    pub(crate) fn start_terminal_drag(&mut self, drag: super::pointer::TerminalDrag) {
        self.pointer.drag = Some(drag);
    }

    /// Resolve the destination before changing the active workspace.
    pub(crate) fn new_terminal(
        &mut self,
        target: LaunchTarget,
        bounds: gpui::Bounds<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::settings::LaunchDefault;
        let root = match &target {
            LaunchTarget::Current(cwd) => self.project_root().unwrap_or(cwd),
            LaunchTarget::Workspace(path) => path,
            LaunchTarget::Split { id, .. } => match self.tabs.get(*id) {
                Some(tab) => &tab.directory,
                None => return,
            },
            LaunchTarget::Arrange(_) => self.project_root().unwrap_or(self.directory()),
        };
        let host = self.target_host(&target);
        let launch = match host.default_launch(&self.settings, root) {
            LaunchDefault::Shell => None,
            LaunchDefault::Agent(agent) => Some(Launch::New(agent)),
            LaunchDefault::Ask => return self.open_launcher(target, bounds, win, cx),
        };
        self.launch_target(target, launch, win, cx);
    }

    /// Start the default terminal type at `root`. The launcher has no button to open from,
    /// because the dialog that chose the directory is gone, so an empty anchor centers it.
    pub(crate) fn new_in_workspace(
        &mut self,
        root: String,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let size = win.viewport_size();
        self.new_terminal(
            LaunchTarget::Workspace(root),
            gpui::Bounds::new(
                gpui::point(size.width / 2., size.height / 3.),
                Default::default(),
            ),
            win,
            cx,
        );
    }

    /// Start the default terminal type for `target`, asking next to the pane with terminal `id`.
    pub(super) fn new_near(
        &mut self,
        id: usize,
        target: LaunchTarget,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The pane may be showing another of its tabs.
        let shown = self
            .projects
            .panes()
            .index(id)
            .map(|index| self.projects.panes()[index]);
        if let Some(tab) = shown.and_then(|id| self.tabs.get(id)) {
            let anchor = gpui::Bounds::new(tab.view.bounds.top_right(), Default::default());
            self.new_terminal(target, anchor, win, cx);
        }
    }

    /// Open a directory from the recent list or the folder picker.
    pub(crate) fn open_recent(&mut self, root: String, win: &mut Window, cx: &mut Context<Self>) {
        let root = self.projects.known(root);
        if self.project_tabs(&root).is_empty() {
            self.new_in_workspace(root, win, cx);
        } else {
            self.switch_project(&root, cx);
        }
    }

    /// The host where the launcher starts a terminal for `target`.
    pub(crate) fn target_host(&self, target: &LaunchTarget) -> &HostContext {
        match target {
            LaunchTarget::Workspace(root) => self.hosts.of(root),
            _ => self.hosts.current(),
        }
    }

    /// Open the new-terminal launcher anchored at `bounds`. An SSH host needs a login before it
    /// can list its AI clients.
    pub(crate) fn open_launcher(
        &mut self,
        target: LaunchTarget,
        bounds: gpui::Bounds<Pixels>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host = self.target_host(&target);
        let id = host.id.clone();
        let login = !host.ready() && id.is_ssh();
        self.overlays.launcher = Some((target, bounds));
        self.overlays.search = None;
        self.text.cancel_composition();
        if login {
            self.connect_host(&id, cx);
        } else {
            self.ensure_clients(&id, cx);
        }
        self.overlays.menu = None;
        self.focus_workspace(win, cx);
        cx.notify();
    }

    pub(crate) fn close_launcher(&mut self, cx: &mut Context<Self>) {
        self.overlays.launcher = None;
        cx.notify();
    }

    /// Start a shell or AI client chosen in the launcher.
    pub(crate) fn launch_from_launcher(
        &mut self,
        launch: Option<Launch>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((target, _)) = self.overlays.launcher.take() {
            self.launch_target(target, launch, win, cx);
        }
    }

    fn launch_target(
        &mut self,
        target: LaunchTarget,
        launch: Option<Launch>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.overlays.menu = None;
        self.overlays.launcher = None;
        self.focus_workspace(win, cx);
        cx.notify();
        match target {
            LaunchTarget::Current(cwd) => self.launch_at(cwd, None, launch, cx),
            LaunchTarget::Workspace(root) => {
                self.launch_in_project(root.clone(), root::path(&root).to_owned(), None, launch, cx)
            }
            LaunchTarget::Split { id, down } => self.split_with(id, down, launch, cx),
            LaunchTarget::Arrange(mode) => self.arrange_with(mode, launch, win, cx),
        }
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

    /// Where the IME candidate window anchors, measured while painting.
    pub(crate) fn set_caret(&mut self, bounds: gpui::Bounds<Pixels>, window: &mut Window) {
        if self.text.caret != bounds {
            self.text.caret = bounds;
            if cfg!(target_os = "linux") || !self.text.marked.is_empty() {
                window.invalidate_character_coordinates();
            }
        }
    }

    pub(crate) fn start_sidebar_drag(&mut self, offset: Pixels) {
        self.sidebar.drag_offset = Some(offset);
    }

    /// Stop dragging the sidebar divider and return the pointer offset, if dragging.
    pub(crate) fn end_sidebar_drag(&mut self) -> Option<Pixels> {
        self.sidebar.drag_offset.take()
    }

    /// Collapse or expand a directory group in the sidebar.
    pub(crate) fn toggle_group(&mut self, dir: &str, win: &mut Window, cx: &mut Context<Self>) {
        if !self.sidebar.collapsed.remove(dir) {
            self.sidebar.collapsed.insert(dir.to_owned());
        }
        self.focus.focus(win, cx);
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

    /// Switch to a terminal chosen in a menu.
    pub(crate) fn switch_from_menu(&mut self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        self.overlays.menu = None;
        self.activate(id, cx);
        self.focus.focus(win, cx);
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
}
