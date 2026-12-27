//! Client detection and installation are window state, independent of saved permissions.
use super::Workspace;
use crate::{Agent, cli};
use gpui::{AppContext, Context};
use zoneterm_engine::host::Host;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CliState {
    Checking,
    Unavailable,
    Missing,
    Installed,
    Installing,
    Failed,
    NotFound,
}

#[derive(Default)]
pub(super) struct Clients {
    revision: u64,
    pub(super) available: Option<bool>,
    pub(super) checking: bool,
    installs: [Option<CliState>; Agent::ALL.len()],
    /// The clients that ZoneTerm wraps in the login shell of the host.
    pub(super) wrapped: Vec<Agent>,
}

impl Clients {
    pub(super) fn probed(&self) -> bool {
        self.available.is_some()
    }

    /// The last detection failed.
    pub(super) fn unavailable(&self) -> bool {
        self.available == Some(false)
    }

    fn state(&self, agent: Agent, detected: bool) -> CliState {
        let install = self.installs[agent as usize];
        if install == Some(CliState::Installing) {
            return CliState::Installing;
        }
        match self.available {
            None => CliState::Checking,
            Some(false) if self.checking => CliState::Checking,
            Some(false) => CliState::Unavailable,
            Some(true) if detected => CliState::Installed,
            Some(true) if self.checking => CliState::Checking,
            Some(true) => install.unwrap_or(CliState::Missing),
        }
    }
}

impl Workspace {
    pub(super) fn missing_client(&self, agent: Agent) -> String {
        if self.hosts.current().id == Host::Windows {
            tr_fmt!(
                "这台电脑的 PATH 中未找到 {}",
                "{} was not found on PATH on this PC.",
                agent.label()
            )
        } else if self.ssh_alias().is_some() {
            tr_fmt!(
                "当前 SSH 主机未检测到 {}",
                "{} was not found on this SSH host.",
                agent.label()
            )
        } else if cfg!(windows) {
            tr_fmt!(
                "当前 WSL 未检测到 {}",
                "{} was not found in this WSL distribution.",
                agent.label()
            )
        } else {
            tr_fmt!("未检测到 {}", "{} was not found.", agent.label())
        }
    }

    pub(crate) fn recheck_cli(&mut self, agent: Agent, cx: &mut Context<Self>) {
        let slot = &mut self.hosts.current_mut().clients.installs[agent as usize];
        if *slot == Some(CliState::NotFound) {
            *slot = None;
        }
        let host = self.hosts.current().id.clone();
        self.refresh_clients(&host, cx);
    }

    pub(crate) fn cli_state(&self, agent: Agent) -> CliState {
        let host = self.hosts.current();
        match host.clients.state(agent, host.agents.contains(&agent)) {
            // The installers need a Unix shell.
            CliState::Missing if host.id == Host::Windows => CliState::NotFound,
            state => state,
        }
    }

    /// Whether the automatic approval switch of `agent` has an effect on this host.
    pub(crate) fn can_auto_approve(&self, agent: Agent) -> bool {
        self.cli_state(agent) == CliState::Installed
            && self.hosts.current().clients.wrapped.contains(&agent)
    }

    pub(crate) fn refresh_clients(&mut self, host: &Host, cx: &mut Context<Self>) {
        let Some(context) = self.hosts.get_mut(host).filter(|host| host.loaded) else {
            return;
        };
        let clients = &mut context.clients;
        clients.checking = true;
        clients.revision += 1;
        let revision = clients.revision;
        let host = host.to_owned();
        let name = host.clone();
        let probe = cx.background_spawn(async move { cli::probe(&name) });
        cx.spawn(async move |view, cx| {
            let found = probe.await;
            let _ = view.update(cx, |app, cx| {
                let Some(context) = app.hosts.get_mut(&host) else {
                    return;
                };
                let clients = &mut context.clients;
                // A newer post-install scan wins over a slow startup or settings scan.
                if clients.revision != revision {
                    return;
                }
                let first = !clients.probed();
                clients.checking = false;
                clients.available = Some(found.is_some());
                if let Some(cli::Probe { agents, wrapped }) = found {
                    clients.wrapped = wrapped;
                    for agent in &agents {
                        let slot = &mut clients.installs[*agent as usize];
                        if *slot != Some(CliState::Installing) {
                            *slot = None;
                        }
                    }
                    context.agents = agents;
                }
                if first {
                    app.sync_visible_tabs(cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Detect the clients of Windows itself when they are first needed, because that starts a
    /// PowerShell with the user's profile. The other hosts do it when they are opened.
    pub(super) fn ensure_clients(&mut self, host: &Host, cx: &mut Context<Self>) {
        let needed = *host == Host::Windows
            && self
                .hosts
                .get(host)
                .is_some_and(|host| !host.clients.probed() && !host.clients.checking);
        if needed {
            self.refresh_clients(host, cx);
        }
    }

    /// Detect the clients again if that failed.
    pub(super) fn retry_clients(&mut self, host: &Host, cx: &mut Context<Self>) {
        let retry = self.hosts.get(host).is_some_and(|context| {
            let clients = &context.clients;
            clients.unavailable() && !clients.checking
        });
        if retry {
            self.refresh_clients(host, cx);
        }
    }

    pub(crate) fn install_cli(&mut self, agent: Agent, cx: &mut Context<Self>) {
        if !matches!(self.cli_state(agent), CliState::Missing | CliState::Failed) {
            return;
        }
        self.hosts.current_mut().clients.installs[agent as usize] = Some(CliState::Installing);
        cx.notify();
        let host = self.hosts.current().id.clone();
        let name = host.clone();
        let job = cx.background_spawn(async move {
            // Window tests exercise the click and recheck without changing installed software.
            !cfg!(any(test, feature = "window-test")) && cli::install(&name, agent)
        });
        cx.spawn(async move |view, cx| {
            let success = job.await;
            let _ = view.update(cx, |app, cx| {
                let Some(context) = app.hosts.get_mut(&host) else {
                    return;
                };
                context.clients.installs[agent as usize] = Some(if success {
                    CliState::NotFound
                } else {
                    CliState::Failed
                });
                app.refresh_clients(&host, cx);
            });
        })
        .detach();
    }
}
