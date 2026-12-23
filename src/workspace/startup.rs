//! Find the host before creating tabs, without blocking the first frame.
use super::{HostContext, Workspace, settings};
use crate::{Session, history::History};
use gpui::{AppContext, Context};
use n2n_terminal::host;

/// What the command line asks the window to open.
#[derive(Clone, Default)]
pub(super) struct Target {
    pub host: Option<String>,
    pub directory: Option<String>,
}

impl Workspace {
    /// The SSH configuration entry this window connects to.
    pub fn ssh_alias(&self) -> Option<&str> {
        host::ssh::alias(self.target.host.as_deref()?)
    }

    /// Whether connecting to the SSH server failed, so the user can try again.
    pub fn login_failed(&self) -> bool {
        self.error.is_some() && self.ssh_alias().is_some()
    }

    pub(crate) fn start_host(&mut self, cx: &mut Context<Self>) {
        let Target { host, directory } = self.target.clone();
        self.error = None;
        let restore = directory.is_none();
        let startup = cx.background_spawn(async move {
            Session::prepare_processes().map_err(|e| e.to_string())?;
            let host = host
                .filter(|d| !d.is_empty())
                .or_else(host::default_host)
                .ok_or_else(|| {
                    tr!(
                        "无法获取 WSL 默认发行版",
                        "Could not find the default WSL distribution."
                    )
                    .to_owned()
                })?;
            let ssh = host::ssh::alias(&host).is_some();
            if ssh {
                super::ssh::connect(&host)?;
            }
            let recent = settings::recent_dirs(&host);
            let directory = match directory.as_deref() {
                Some("~") => host::start_directory(&host, None),
                Some(_) => directory,
                None => host::start_directory(&host, recent.first().map(String::as_str)),
            }
            .ok_or_else(|| {
                if ssh {
                    tr!(
                        "无法获取 SSH 主机的启动目录",
                        "Could not resolve the startup directory of the SSH host."
                    )
                } else {
                    tr!(
                        "无法获取 WSL 启动目录",
                        "Could not resolve the WSL startup directory."
                    )
                }
                .to_owned()
            })?;
            let history = History::load(&host);
            let pinned = settings::pinned_dirs(&host);
            let layout = if restore {
                super::restore::Snapshot::load(&host)
            } else {
                None
            };
            Ok::<_, String>((
                HostContext {
                    name: host,
                    directory,
                    recent,
                    pinned,
                    directory_revision: 0,
                    directory_pending: 0,
                    agents: Vec::new(),
                    clients: Default::default(),
                },
                history,
                layout,
            ))
        });
        cx.spawn(async move |view, cx| {
            let result = startup.await;
            let _ = view.update(cx, |app, cx| {
                match result {
                    Ok((host, history, layout)) => {
                        app.host = host;
                        app.history = history;
                        #[cfg(windows)]
                        app.start_shared_sync(cx);
                        app.start_idle_timer(cx);
                        if !app.restore_layout(layout, cx) {
                            app.open(app.host.directory.clone(), cx);
                        }
                        app.refresh_clients(cx);
                    }
                    Err(message) => app.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
