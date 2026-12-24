//! Start and close terminals. Restoration registers sessions before installing any layout.
use super::*;
use crate::{
    root,
    session::{Launch, LaunchPolicy},
    ui::LaunchTarget,
};

pub(super) enum PaneTarget {
    InsertAfter(usize),
    Split { target: usize, down: bool },
}

impl Workspace {
    pub(super) fn initial_grid(&self, area: Size<Pixels>) -> WindowSize {
        let area = if area.width > px(0.) && area.height > px(0.) {
            area
        } else {
            size(px(900.), px(630.))
        };
        grid_size(area, &self.metrics)
    }

    pub(crate) fn open(&mut self, root: String, cx: &mut Context<Self>) {
        if self.project_tabs(&root).is_empty() {
            self.new_in_project(&root, cx);
        } else {
            self.switch_project(&root, cx);
        }
    }

    pub(crate) fn split_current(&mut self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        if self.panes.members(id).len() > 1 {
            self.panes.split_cell(id, id, false);
            self.activate(id, cx);
        } else {
            self.split_in_direction(id, false, win, cx);
        }
    }

    pub(crate) fn split_in_direction(
        &mut self,
        id: usize,
        down: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_near(id, LaunchTarget::Split { id, down }, win, cx);
    }

    /// Start `launch`, or a shell, in a new pane beside or below terminal `id`.
    pub(super) fn split_with(
        &mut self,
        id: usize,
        down: bool,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) {
        if self.panes.index(id).is_none() {
            return;
        }
        let Some(tab) = self.tabs.get(id) else {
            return;
        };
        self.launch_in_project(
            tab.directory.clone(),
            tab.cwd.clone(),
            Some(PaneTarget::Split { target: id, down }),
            launch,
            cx,
        );
    }

    pub(super) fn launch_at(
        &mut self,
        directory: String,
        beside: Option<usize>,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) {
        let root = match self.project_root() {
            Some(root) => root.to_owned(),
            None => root::join(&self.host.name, &directory),
        };
        self.launch_in_project(
            root,
            directory,
            beside.map(PaneTarget::InsertAfter),
            launch,
            cx,
        );
    }

    pub(crate) fn resume_ai(
        &mut self,
        root: String,
        directory: String,
        agent: Agent,
        id: crate::SessionId,
        cx: &mut Context<Self>,
    ) {
        self.launch_in_project(root, directory, None, Some(Launch::Resume(agent, id)), cx);
    }

    pub(super) fn launch_in_project(
        &mut self,
        root: String,
        directory: String,
        beside: Option<PaneTarget>,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) {
        let root = self.projects.known(root);
        let Some(id) = self.register_session(root, directory.clone(), launch, cx) else {
            return;
        };
        let index = self.projects.ensure(&self.tabs.get(id).unwrap().directory);
        self.load_project(index, cx);
        match beside {
            Some(PaneTarget::InsertAfter(target)) => self.split_right(id, target, cx),
            Some(PaneTarget::Split { target, down }) => {
                self.panes.split_cell(id, target, down);
                self.activate(id, cx);
            }
            None => self.activate(id, cx),
        }
        self.remember_dir(&directory, cx);
    }

    /// The settings, limited for a session from AI History to what that session had. Saved
    /// layouts bring their own policy.
    pub(super) fn policy_for(&self, root: &str, launch: Option<&Launch>) -> LaunchPolicy {
        let mut policy = self.settings.launch_policy();
        if let Some(Launch::Resume(agent, id)) = launch {
            let history = &self.host.of(root).history;
            history.restrict(&mut policy, *agent, id);
        }
        policy
    }

    pub(super) fn register_session(
        &mut self,
        root: String,
        directory: String,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if !restore::can_launch(self.tabs.len()) {
            let limit = restore::MAX_TERMINALS;
            self.error = Some(tr_fmt!(
                "每个窗口最多打开 {limit} 个终端",
                "A window can have up to {limit} terminals"
            ));
            cx.notify();
            return None;
        }
        if self.host.of(&root).name.is_empty() {
            self.error = Some(if cfg!(windows) {
                tr!("WSL 不可用", "WSL is not available.").into()
            } else {
                tr!("本机 shell 不可用", "The local shell is not available.").into()
            });
            cx.notify();
            return None;
        }
        #[cfg(any(test, feature = "window-test"))]
        assert!(
            matches!(launch, None | Some(Launch::Cmd))
                || crate::workspace::window_test::live_enabled(),
            "普通窗口测试不能启动真实 AI 客户端"
        );
        let area = self
            .current()
            .map(|t| t.view.bounds.size)
            .unwrap_or_default();
        let size = self.initial_grid(area);
        let policy = self.policy_for(&root, launch.as_ref());
        #[cfg(any(test, feature = "window-test"))]
        let policy = n2n_terminal::ai::LaunchPolicy {
            isolate_extensions: super::window_test::isolate_extensions(),
            ..policy
        };
        if !self.host.of(&root).ready() {
            // The terminal starts when it is shown, after the login.
            return Some(self.wait_for_login(root, directory, policy, launch));
        }
        let launch = match launch {
            Some(resume @ Launch::Resume(agent, _)) if agent.requires_verified_resume() => {
                return Some(self.queue_resume(root, directory, policy, resume, true));
            }
            other => other,
        };
        let host = self.host.name_of(&root);
        let (session, rx) = match Session::launch(host, &directory, size, launch.clone(), &policy) {
            Ok(s) => s,
            Err(e) => {
                self.error = Some(self.host.of(&root).start_error(e));
                cx.notify();
                return None;
            }
        };
        let id = self.tabs.insert(root, session, policy);
        let tab = self.tabs.get_mut(id).unwrap();
        tab.cwd = directory;
        tab.track_launch(launch);
        self.watch_session(id, rx, cx);
        Some(id)
    }

    /// Add a terminal that starts when it is shown, after the login to its host.
    pub(super) fn wait_for_login(
        &mut self,
        root: String,
        directory: String,
        policy: n2n_terminal::ai::LaunchPolicy,
        launch: Option<Launch>,
    ) -> usize {
        match launch {
            // The user chose this session, so it resumes whatever the settings say.
            Some(resume @ Launch::Resume(..)) => {
                self.queue_resume(root, directory, policy, resume, true)
            }
            launch => self.queue(root, directory, policy, launch),
        }
    }

    pub(crate) fn close(&mut self, id: usize, cx: &mut Context<Self>) {
        if self.overlays.pending_close.is_some() {
            return;
        }
        if self.tabs.get(id).is_some_and(Tab::protected) {
            self.ask_close(crate::CloseTarget::Tab(id));
            cx.notify();
            return;
        }
        self.close_now(id, cx);
    }

    pub(super) fn close_now(&mut self, id: usize, cx: &mut Context<Self>) {
        if !self.tabs.contains(id) {
            return;
        }
        self.alerts.notifications.dismiss(id);
        let tab = self.tabs.remove(id).unwrap();
        let next = self.remove_from_project(&tab);
        self.overlays.context_menu = None;
        if self.project_tabs(&tab.directory).is_empty() {
            self.sidebar.collapsed.remove(&tab.directory);
        }
        if self.tabs.active == Some(id) {
            self.tabs.active = None;
            self.pointer.pressed.clear();
            self.text.cancel_composition();
            self.text.edit = None;
            if let Some(next) = next {
                self.activate(next, cx);
            } else {
                self.host.directory.clone_from(&tab.cwd);
            }
        }
        // A choice for a pane that is gone would do nothing.
        if let Some((target, _)) = &self.overlays.launcher
            && match target {
                LaunchTarget::Split { id, .. } => !self.tabs.contains(*id),
                LaunchTarget::Arrange(_) => self.tabs.active.is_none(),
                LaunchTarget::Current(_) | LaunchTarget::Workspace(_) => false,
            }
        {
            self.overlays.launcher = None;
        }
        self.sync_visible_tabs(cx);
        cx.notify();
    }
}
