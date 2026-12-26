//! Find the window's own host before creating tabs, without blocking the first frame.
use super::{HostContext, Workspace};
use crate::{Session, root, settings};
use gpui::{AppContext, Context, Window};
use zoneterm_engine::host::{self, Host, ssh, windows};

/// What a new window opens, read in the background.
pub(super) struct Startup {
    /// The SSH host or Windows from the command line, with a directory.
    named: Option<(Host, Option<String>)>,
    /// The window's own host and its saved layout, or why there is none.
    own: Result<(HostContext, Option<super::restore::Snapshot>), String>,
    others: Vec<HostContext>,
}

/// The hosts to offer besides the window's own one: Windows itself, and the SSH hosts that have
/// saved folders and are still in the user's configuration.
fn other_hosts(own: &Host) -> Vec<HostContext> {
    let mut hosts = Vec::new();
    if cfg!(windows) && *own != Host::Windows {
        hosts.extend(HostContext::load(Host::Windows, None));
    }
    let saved = settings::hosts_with_folders();
    if saved.iter().any(Host::is_ssh) {
        let known = ssh::hosts().concat();
        hosts.extend(
            saved
                .into_iter()
                .filter(|host| {
                    host.alias()
                        .is_some_and(|name| known.iter().any(|n| n == name))
                })
                .map(|id| HostContext {
                    recent: settings::recent_dirs(&id),
                    pinned: settings::pinned_dirs(&id),
                    id,
                    ..Default::default()
                }),
        );
    }
    hosts
}

impl Workspace {
    /// Open what the command line names: a WSL distribution, an SSH host or Windows itself, and
    /// a directory on it. Without a directory, the last layout returns.
    pub(crate) fn start_host(
        &mut self,
        host: Option<Host>,
        directory: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let restore = directory.is_none();
        let (named, own) = match host {
            Some(host @ (Host::Ssh(_) | Host::Windows)) => (Some((host, directory)), (None, None)),
            host => (None, (host, directory)),
        };
        let own = move || {
            let (host, directory) = own;
            let host = host
                .filter(|host| !host.is_unknown())
                .or_else(host::default_host)
                .ok_or_else(|| {
                    tr!(
                        "无法获取 WSL 默认发行版",
                        "Could not find the default WSL distribution."
                    )
                    .to_owned()
                })?;
            let layout = if restore {
                super::restore::Snapshot::load(&host)
            } else {
                None
            };
            let host = HostContext::load(host, directory).ok_or_else(|| {
                tr!("无法获取启动目录", "Could not find the startup directory.").to_owned()
            })?;
            Ok::<_, String>((host, layout))
        };
        let startup = cx.background_spawn(async move {
            Session::prepare_processes().map_err(|e| e.to_string())?;
            let own = own();
            let id = own.as_ref().map(|(host, _)| host.id.clone());
            let others = other_hosts(&id.unwrap_or_default());
            Ok::<_, String>((own, others))
        });
        self.overlays.approval = self.settings.undecided_approvals().next().is_some();
        cx.spawn(async move |view, cx| {
            let result = startup.await;
            let _ = view.update(cx, |app, cx| {
                match result {
                    Ok((own, others)) => {
                        let startup = Startup { named, own, others };
                        if app.overlays.approval {
                            app.startup = Some(startup);
                        } else {
                            app.finish_startup(startup, cx);
                        }
                    }
                    Err(message) => app.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The user decided whether AI clients may act without asking, or with `None` put it off:
    /// they then keep asking, and so does ZoneTerm at the next start.
    pub(crate) fn answer_approval(
        &mut self,
        allow: Option<bool>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !std::mem::take(&mut self.overlays.approval) {
            return;
        }
        if let Some(allow) = allow {
            self.settings.decide_approvals(allow);
            self.save_settings(cx);
        }
        self.focus.focus(win, cx);
        if let Some(startup) = self.startup.take() {
            self.finish_startup(startup, cx);
        }
        cx.notify();
    }

    fn finish_startup(&mut self, startup: Startup, cx: &mut Context<Self>) {
        let Startup { named, own, others } = startup;
        // The other hosts can be used without the window's own one.
        let (host, layout, error) = match own {
            Ok((host, layout)) => (host, layout, None),
            Err(message) => {
                let host = HostContext {
                    loaded: true,
                    ..Default::default()
                };
                (host, None, Some(message))
            }
        };
        let (id, home) = (host.id.clone(), host.start_directory.clone());
        self.hosts.start(host, others);
        #[cfg(not(target_os = "macos"))]
        self.start_shared_sync(cx);
        self.start_idle_timer(cx);
        let restored = self.restore_layout(layout, cx);
        match named {
            Some((host, Some(path))) if path.starts_with('/') => {
                self.hosts.ensure(&host);
                self.open(root::join(&host, &path), cx);
            }
            Some((host @ Host::Windows, Some(path))) => {
                let home = self
                    .hosts
                    .get(&host)
                    .map(|host| self.directory_on(host).to_owned());
                if let Some(path) = windows::from_native(&path).or(home) {
                    self.open(root::join(&host, &path), cx);
                }
            }
            Some((host, _)) => self.pick_folder(host, cx),
            None if !restored && error.is_none() => self.open(root::join(&id, &home), cx),
            None => {}
        }
        if error.is_some() {
            self.error = error;
        } else {
            self.refresh_clients(&id, cx);
        }
    }
}
