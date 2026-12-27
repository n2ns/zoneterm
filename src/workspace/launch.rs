//! Resolve the launch on its destination host and register the terminal before
//! the window installs it in a pane. Deferred terminals start when first visible.
use super::{HostContext, restore};
use crate::{
    Session, root,
    session::{Launch, LaunchPolicy},
    settings::{LaunchDefault, Settings},
    tabs::Tabs,
};
use alacritty_terminal::event::WindowSize;
use zoneterm_engine::host::Host;

impl HostContext {
    pub(super) fn default_launch(&self, settings: &Settings, root: &str) -> LaunchDefault {
        use LaunchDefault::*;
        let remote = self.id.is_ssh();
        match settings.launch_default(&self.id, Some(root::path(root))) {
            Shell => Shell,
            // An SSH server without the helper can only open shells.
            _ if remote && self.clients.unavailable() => Shell,
            // The installed clients are unknown before the first SSH login, and on Windows until
            // they are needed. The terminal then tells if this one is missing.
            Agent(agent)
                if self.agents.contains(&agent)
                    || remote && !self.loaded
                    || self.id == Host::Windows && !self.clients.probed() =>
            {
                Agent(agent)
            }
            Ask | Agent(_) => Ask,
        }
    }

    /// AI History limits the current settings to the original session's permissions.
    /// Saved layouts supply their own restrictions.
    pub(super) fn policy_for(&self, settings: &Settings, launch: Option<&Launch>) -> LaunchPolicy {
        let mut policy = settings.launch_policy();
        if let Some(Launch::Resume(agent, id)) = launch {
            self.history.restrict(&mut policy, *agent, id);
        }
        policy
    }
}

impl Tabs {
    pub(super) fn register(
        &mut self,
        host: &HostContext,
        settings: &Settings,
        root: String,
        cwd: String,
        launch: Option<Launch>,
        size: WindowSize,
    ) -> Result<(usize, Option<async_channel::Receiver<()>>), String> {
        if !restore::can_launch(self.len()) {
            let limit = restore::MAX_TERMINALS;
            return Err(tr_fmt!(
                "每个窗口最多打开 {limit} 个终端",
                "A window can have up to {limit} terminals"
            ));
        }
        if host.id.is_unknown() {
            return Err(if cfg!(windows) {
                tr!("WSL 不可用", "WSL is not available.").into()
            } else {
                tr!("本机 shell 不可用", "The local shell is not available.").into()
            });
        }
        #[cfg(any(test, feature = "window-test"))]
        assert!(
            matches!(launch, None | Some(Launch::Cmd)) || super::window_test::live_enabled(),
            "普通窗口测试不能启动真实 AI 客户端"
        );
        let policy = host.policy_for(settings, launch.as_ref());
        #[cfg(any(test, feature = "window-test"))]
        let policy = LaunchPolicy {
            isolate_extensions: super::window_test::isolate_extensions(),
            ..policy
        };
        if !host.ready()
            || matches!(launch, Some(Launch::Resume(agent, _)) if agent.requires_verified_resume())
        {
            return Ok((self.defer_launch(root, cwd, policy, launch), None));
        }
        let (session, rx) = Session::launch(&host.id, &cwd, size, launch.clone(), &policy)
            .map_err(|error| host.start_error(error))?;
        let id = self.insert(root, session, policy);
        let tab = self.get_mut(id).unwrap();
        tab.cwd = cwd;
        tab.track_launch(launch);
        Ok((id, Some(rx)))
    }

    /// A conversation chosen by the user resumes independently of startup settings.
    pub(super) fn defer_launch(
        &mut self,
        root: String,
        cwd: String,
        policy: LaunchPolicy,
        launch: Option<Launch>,
    ) -> usize {
        let manual = matches!(launch, Some(Launch::Resume(..)));
        self.defer(root, cwd, policy, launch, manual)
    }

    pub(super) fn defer(
        &mut self,
        root: String,
        cwd: String,
        policy: LaunchPolicy,
        launch: Option<Launch>,
        manual: bool,
    ) -> usize {
        let id = self.insert(root, Session::dormant(), policy);
        let tab = self.get_mut(id).unwrap();
        tab.cwd = cwd;
        if let Some(Launch::New(agent)) = launch {
            tab.idle.start = Some(agent);
        }
        tab.track_launch(launch);
        tab.idle.manual_resume = manual;
        tab.idle.sleeping = true;
        id
    }
}

#[test]
fn ssh_launch_default_follows_client_detection() {
    let mut host = HostContext {
        id: Host::Ssh("dev".into()),
        ..Default::default()
    };
    let root = "ssh:dev:/srv";
    let agent = crate::Agent::Claude;
    let preferred = LaunchDefault::Agent(agent);
    let mut settings = Settings::default();
    settings.set_launch_default(&host.id, Some("/srv"), Some(preferred));

    assert_eq!(host.default_launch(&settings, root), preferred);
    host.loaded = true;
    assert_eq!(host.default_launch(&settings, root), LaunchDefault::Ask);
    host.agents.push(agent);
    assert_eq!(host.default_launch(&settings, root), preferred);
    host.clients.available = Some(false);
    assert_eq!(host.default_launch(&settings, root), LaunchDefault::Shell);
}

#[test]
fn windows_starts_its_preferred_client_unless_it_is_known_to_be_missing() {
    let mut host = HostContext {
        id: Host::Windows,
        loaded: true,
        ..Default::default()
    };
    let agent = crate::Agent::Codex;
    let preferred = LaunchDefault::Agent(agent);
    let mut settings = Settings::default();
    settings.set_launch_default(&host.id, Some("/D:/work"), Some(preferred));
    let default = |host: &HostContext| host.default_launch(&settings, "windows:local:/D:/work");

    assert_eq!(default(&host), preferred);
    host.clients.available = Some(true);
    assert_eq!(default(&host), LaunchDefault::Ask);
    host.agents.push(agent);
    assert_eq!(default(&host), preferred);
}
