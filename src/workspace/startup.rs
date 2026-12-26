//! Find the window's own host before creating tabs, without blocking the first frame.
use super::{HostContext, Workspace};
use crate::{Session, root, settings};
use gpui::{AppContext, Context};
use zoneterm::host::{self, ssh, windows};

/// The hosts to offer besides the window's own one: Windows itself, and the SSH hosts that have
/// saved folders and are still in the user's configuration.
fn other_hosts(own: &str) -> Vec<HostContext> {
    let mut hosts = Vec::new();
    if cfg!(windows) && own != windows::NAME {
        hosts.extend(HostContext::load(windows::NAME.into(), None));
    }
    let saved = settings::hosts_with_folders();
    if saved.iter().any(|name| ssh::alias(name).is_some()) {
        let known = ssh::hosts().concat();
        hosts.extend(
            saved
                .into_iter()
                .filter(|name| ssh::alias(name).is_some_and(|name| known.iter().any(|n| n == name)))
                .map(|name| HostContext {
                    recent: settings::recent_dirs(&name),
                    pinned: settings::pinned_dirs(&name),
                    name,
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
        host: Option<String>,
        directory: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let restore = directory.is_none();
        let (named, own) = match host {
            Some(host) if ssh::alias(&host).is_some() || host == windows::NAME => {
                (Some((host, directory)), (None, None))
            }
            host => (None, (host, directory)),
        };
        let own = move || {
            let (host, directory) = own;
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
            let layout = if restore {
                super::restore::Snapshot::load(&host)
            } else {
                None
            };
            let host = HostContext::load(host, directory).ok_or_else(|| {
                tr!(
                    "无法获取 WSL 启动目录",
                    "Could not resolve the WSL startup directory."
                )
                .to_owned()
            })?;
            Ok::<_, String>((host, layout))
        };
        let startup = cx.background_spawn(async move {
            Session::prepare_processes().map_err(|e| e.to_string())?;
            let own = own();
            let name = own.as_ref().map_or("", |(host, _)| &host.name);
            let others = other_hosts(name);
            Ok::<_, String>((own, others))
        });
        cx.spawn(async move |view, cx| {
            let result = startup.await;
            let _ = view.update(cx, |app, cx| {
                let (own, others) = match result {
                    Ok(hosts) => hosts,
                    Err(message) => {
                        app.error = Some(message);
                        cx.notify();
                        return;
                    }
                };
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
                let (name, home) = (host.name.clone(), host.directory.clone());
                app.host.start(host, others);
                #[cfg(not(target_os = "macos"))]
                app.start_shared_sync(cx);
                app.start_idle_timer(cx);
                let restored = app.restore_layout(layout, cx);
                match named {
                    Some((host, Some(path))) if path.starts_with('/') => {
                        app.host.ensure(&host);
                        app.open(root::join(&host, &path), cx);
                    }
                    Some((host, Some(path))) if host == windows::NAME => {
                        let home = app.host.named(&host).map(|host| host.directory.clone());
                        if let Some(path) = windows::from_native(&path).or(home) {
                            app.open(root::join(&host, &path), cx);
                        }
                    }
                    Some((host, _)) => app.pick_folder(host, cx),
                    None if !restored && error.is_none() => app.open(root::join(&name, &home), cx),
                    None => {}
                }
                if error.is_some() {
                    app.error = error;
                } else {
                    app.refresh_clients(&name, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}
