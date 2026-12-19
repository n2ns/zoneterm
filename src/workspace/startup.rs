//! Resolve WSL before creating tabs, without blocking the first frame.
use super::{Workspace, WslContext, settings};
use crate::{Session, history::History};
use gpui::{AppContext, Context};
use n2n_terminal::wsl;

impl Workspace {
    pub(super) fn start_wsl(
        &mut self,
        distro: Option<String>,
        directory: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let restore = directory.is_none();
        let startup = cx.background_spawn(async move {
            Session::prepare_processes().map_err(|e| e.to_string())?;
            let distro = distro
                .filter(|d| !d.is_empty())
                .or_else(wsl::default_distro)
                .ok_or_else(|| {
                    tr!(
                        "无法获取 WSL 默认发行版",
                        "Could not find the default WSL distribution."
                    )
                    .to_owned()
                })?;
            let recent = settings::recent_dirs(&distro);
            let directory = match directory.as_deref() {
                Some("~") => wsl::start_directory(&distro, None),
                Some(_) => directory,
                None => wsl::start_directory(&distro, recent.first().map(String::as_str)),
            }
            .ok_or_else(|| {
                tr!(
                    "无法获取 WSL 启动目录",
                    "Could not resolve the WSL startup directory."
                )
                .to_owned()
            })?;
            let history = History::load(&distro);
            let pinned = settings::pinned_dirs(&distro);
            let layout = if restore {
                super::restore::Snapshot::load(&distro)
            } else {
                None
            };
            Ok::<_, String>((
                WslContext {
                    distro,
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
                    Ok((wsl, history, layout)) => {
                        app.wsl = wsl;
                        app.history = history;
                        #[cfg(windows)]
                        app.start_shared_sync(cx);
                        app.start_idle_timer(cx);
                        if !app.restore_layout(layout, cx) {
                            app.open(app.wsl.directory.clone(), cx);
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
