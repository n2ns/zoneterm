//! Where and how new terminals start: the default type of a folder and the launcher.

use super::*;
use crate::{root, session::Launch};

impl Workspace {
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
}
