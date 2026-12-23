//! Client detection and installation are window state, independent of saved permissions.
use super::Workspace;
use crate::{Agent, cli};
use gpui::{AppContext, Context};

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
    available: Option<bool>,
    pub(super) checking: bool,
    installs: [Option<CliState>; Agent::ALL.len()],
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
        if self.ssh_alias().is_some() {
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
        let slot = &mut self.host.clients.installs[agent as usize];
        if *slot == Some(CliState::NotFound) {
            *slot = None;
        }
        self.refresh_clients(cx);
    }

    pub(crate) fn cli_state(&self, agent: Agent) -> CliState {
        self.host
            .clients
            .state(agent, self.host.agents.contains(&agent))
    }

    pub(crate) fn refresh_clients(&mut self, cx: &mut Context<Self>) {
        if self.host.name.is_empty() {
            return;
        }
        let clients = &mut self.host.clients;
        clients.checking = true;
        clients.revision += 1;
        let revision = clients.revision;
        let host = self.host.name.clone();
        let probe = cx.background_spawn(async move { cli::probe(&host) });
        cx.spawn(async move |view, cx| {
            let agents = probe.await;
            let _ = view.update(cx, |app, cx| {
                let clients = &mut app.host.clients;
                // A newer post-install scan wins over a slow startup or settings scan.
                if clients.revision != revision {
                    return;
                }
                let first = !clients.probed();
                clients.checking = false;
                clients.available = Some(agents.is_some());
                if let Some(agents) = agents {
                    for agent in &agents {
                        let slot = &mut clients.installs[*agent as usize];
                        if *slot != Some(CliState::Installing) {
                            *slot = None;
                        }
                    }
                    app.host.agents = agents;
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

    /// Detect the clients again if that failed on an SSH host whose connection was lost.
    pub(super) fn retry_clients(&mut self, cx: &mut Context<Self>) {
        let clients = &self.host.clients;
        if clients.unavailable() && !clients.checking && self.ssh_alias().is_some() {
            self.refresh_clients(cx);
        }
    }

    pub(crate) fn install_cli(&mut self, agent: Agent, cx: &mut Context<Self>) {
        if !matches!(self.cli_state(agent), CliState::Missing | CliState::Failed) {
            return;
        }
        self.host.clients.installs[agent as usize] = Some(CliState::Installing);
        cx.notify();
        let host = self.host.name.clone();
        let job = cx.background_spawn(async move {
            // Window tests exercise the click and recheck without changing installed software.
            !cfg!(any(test, feature = "window-test")) && cli::install(&host, agent)
        });
        cx.spawn(async move |view, cx| {
            let success = job.await;
            let _ = view.update(cx, |app, cx| {
                app.host.clients.installs[agent as usize] = Some(if success {
                    CliState::NotFound
                } else {
                    CliState::Failed
                });
                app.refresh_clients(cx);
            });
        })
        .detach();
    }
}
