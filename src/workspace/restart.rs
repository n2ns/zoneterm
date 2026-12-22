//! Restart a finished client without typing a command into an interactive shell.
use super::*;
use crate::{
    SessionId, Status,
    session::{EndedAi, Launch, LaunchPolicy},
};
use n2n_terminal::{ai::recovery::check_session, host::Query};
use std::sync::Arc;

pub(crate) struct Restart {
    pub agent: Agent,
    pub thread: Option<SessionId>,
    pub cwd: String,
    pub visible: bool,
    managed: bool,
    starting: bool,
    checking: Option<Arc<()>>,
}

impl Restart {
    pub fn checking(&self) -> bool {
        self.checking.is_some()
    }
}

/// Never nest shells. The temporary client ends at its command boundary.
pub(crate) struct ParkedShell {
    pub(super) session: Session,
    policy: LaunchPolicy,
    cwd: String,
    title: String,
    previews: crate::ui::drop_files::Previews,
}

impl Tab {
    pub(super) fn cancel_restart_check(&mut self) {
        if let Some(offer) = &mut self.restart {
            offer.checking = None;
        }
    }

    pub fn restart_offer(&self) -> Option<&Restart> {
        self.restart.as_deref().filter(|offer| {
            !offer.starting
                && self.agent.is_none()
                && self.shell.is_none()
                && !self.idle.sleeping
                && self.pending_resume().is_none()
        })
    }

    /// Whether a new client ended a check that Resume still waits for.
    pub(super) fn update_restart(&mut self, update: &crate::session::Update) -> bool {
        if update.agent.is_some() {
            return self.restart.take().is_some_and(|offer| offer.checking());
        } else if let Some(ended) = &update.ended {
            self.note_exit(ended);
        } else if (update.exited || update.command_exited)
            && let Some(offer) = &mut self.restart
        {
            offer.starting = false;
        }
        false
    }

    fn note_exit(&mut self, ended: &EndedAi) {
        self.restart = Some(Box::new(Restart {
            agent: ended.agent,
            thread: ended.thread.clone(),
            managed: ended.managed,
            cwd: ended.cwd.clone().unwrap_or_else(|| self.cwd.clone()),
            visible: true,
            starting: false,
            checking: None,
        }));
    }

    pub(super) fn replace_pty(
        &mut self,
        session: Session,
        policy: LaunchPolicy,
        cwd: String,
    ) -> ParkedShell {
        self.idle.touch();
        self.idle.sleeping = false;
        self.agent = None;
        self.thread = None;
        self.status = Status::Idle;
        self.status_since = std::time::Instant::now();
        self.conversation_title = None;
        self.reply_preview = None;
        self.exited = false;
        self.disconnected = false;
        let previews = std::mem::take(&mut self.view.previews);
        self.view = crate::tabs::TabView {
            bounds: self.view.bounds,
            ..Default::default()
        };
        ParkedShell {
            session: std::mem::replace(&mut self.session, session),
            policy: std::mem::replace(&mut self.launch_policy, policy),
            cwd: std::mem::replace(&mut self.cwd, cwd),
            title: std::mem::take(&mut self.title),
            previews,
        }
    }
}

pub(super) fn state_changed() -> String {
    tr!(
        "终端状态已变化，请重试",
        "The terminal state changed. Try again."
    )
    .into()
}

impl Workspace {
    pub(crate) fn dismiss_restart(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(offer) = self.tabs.get_mut(id).and_then(|t| t.restart.as_mut()) {
            offer.visible = false;
            offer.checking = None;
            cx.notify();
        }
    }

    pub(crate) fn restart_ai(
        &mut self,
        id: usize,
        resume: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(offer) = self.tabs.get(id).and_then(Tab::restart_offer) else {
            return;
        };
        if offer.checking() || (resume && offer.thread.is_none()) {
            return;
        }
        let agent = offer.agent;
        let cwd = offer.cwd.clone();
        let thread = offer.thread.clone().filter(|_| resume);
        self.activate(id, cx);
        self.close_find(cx);
        self.focus.focus(window, cx);
        if !self.host.agents.contains(&agent) {
            self.error = Some(if cfg!(windows) {
                tr_fmt!(
                    "当前 WSL 未检测到 {}",
                    "{} was not found in this WSL distribution.",
                    agent.label()
                )
            } else {
                tr_fmt!("未检测到 {}", "{} was not found.", agent.label())
            });
            return;
        }
        let Some(thread) = thread else {
            self.start_restart(id, Launch::New(agent), cx);
            return;
        };
        let (token, query) = Query::cancellable();
        let weak = Arc::downgrade(&token);
        let offer = self.tabs.get_mut(id).unwrap().restart.as_mut().unwrap();
        offer.visible = true;
        offer.checking = Some(token);
        let host = self.host.name.clone();
        let check = cx.background_spawn(async move {
            let valid = check_session(&host, &cwd, agent, &thread, &query, None);
            (cwd, thread, valid)
        });
        cx.spawn(async move |view, cx| {
            let (cwd, thread, valid) = check.await;
            let _ = view.update(cx, |app, cx| {
                if weak.strong_count() == 0 {
                    return;
                }
                let Some(offer) = app.tabs.get_mut(id).and_then(|t| t.restart.as_mut()) else {
                    return;
                };
                offer.checking = None;
                cx.notify();
                if app.tabs.active != Some(id)
                    || app.overlays.blocks_text()
                    || app.overlays.search.is_some()
                    || app.overlays.preferences.is_some()
                    || app.overlays.find.is_some()
                    || app.text.edit.is_some()
                    || !app.text.marked.is_empty()
                {
                    return;
                }
                if app
                    .tabs
                    .iter()
                    .any(|tab| tab.matches_history(agent, &thread))
                {
                    app.restore_history(cwd, agent, thread, cx);
                } else if valid {
                    app.start_restart(id, Launch::Restore(agent, thread), cx);
                } else {
                    app.error = Some(
                        tr!(
                            "无法验证原会话，已保留当前终端",
                            "Could not verify session. Terminal unchanged."
                        )
                        .into(),
                    );
                }
            });
        })
        .detach();
    }

    fn start_restart(&mut self, id: usize, launch: Launch, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(id) else { return };
        let Some(offer) = tab.restart_offer() else {
            return;
        };
        if !tab.exited && !tab.session.can_restart() {
            self.error = Some(state_changed());
            cx.notify();
            return;
        }
        #[cfg(any(test, feature = "window-test"))]
        assert!(super::window_test::live_enabled());
        let mut policy = tab.launch_policy;
        policy.restrict_approval(
            offer.agent,
            offer.managed && self.settings.auto_allow(offer.agent),
        );
        let size = self.initial_grid(tab.view.bounds.size);
        let cwd = offer.cwd.clone();
        let overlay = !tab.exited;
        let (session, rx) = match Session::launch_in_tab(
            &self.host.name,
            &cwd,
            size,
            Some(launch.clone()),
            &policy,
            overlay,
        ) {
            Ok(result) => result,
            Err(e) => {
                self.error = Some(if cfg!(windows) {
                    tr_fmt!("WSL 启动失败 · {e}", "Could not start WSL · {e}")
                } else {
                    tr_fmt!("shell 启动失败 · {e}", "Could not start the shell · {e}")
                });
                return;
            }
        };
        let tab = self.tabs.get_mut(id).unwrap();
        let shell = tab.replace_pty(session, policy, cwd);
        if overlay {
            shell.session.set_visible(false);
            tab.shell = Some(Box::new(shell));
        }
        // Keep a retry available until a new foreground client is confirmed.
        tab.restart.as_mut().unwrap().starting = true;
        tab.track_launch(Some(launch));
        self.pty_changed(id);
        self.watch_session(id, rx, cx);
        cx.notify();
    }

    pub(super) fn return_to_shell(&mut self, index: usize, cx: &mut Context<Self>) {
        let tab = &mut self.tabs[index];
        let Some(shell) = tab.shell.take() else {
            return;
        };
        tab.replace_pty(shell.session, shell.policy, shell.cwd);
        tab.title = shell.title;
        tab.view.previews = shell.previews;
        tab.track_launch(None);
        let id = tab.id;
        tab.session.set_visible(self.panes.visible().contains(&id));
        tab.session.request_update();
        self.pty_changed(id);
        cx.notify();
    }

    pub(super) fn pty_changed(&mut self, id: usize) {
        if self.tabs.active == Some(id) {
            self.text.cancel_composition();
            self.pointer.pressed.clear();
            self.focus_reported = None;
            self.host
                .directory
                .clone_from(&self.tabs.get(id).unwrap().cwd);
        }
        if self
            .overlays
            .find
            .as_ref()
            .is_some_and(|find| find.id == id)
        {
            self.overlays.find = None;
        }
        self.refresh_search_tab(id);
    }
}

#[test]
fn failed_async_start_keeps_the_verified_restart_target() {
    use crate::session::Update;
    let mut tab = Tab::new(1, 1, "/work".into(), Session::dormant(), Default::default());
    let thread = SessionId::parse(Agent::Pi, &uuid::Uuid::from_u128(42).to_string()).unwrap();
    tab.note_exit(&EndedAi {
        agent: Agent::Pi,
        thread: Some(thread.clone()),
        cwd: Some("/work".into()),
        managed: true,
    });
    tab.restart.as_mut().unwrap().starting = true;
    assert!(tab.restart_offer().is_none());
    tab.update_restart(&Update {
        exited: true,
        start_error: Some("test failure".into()),
        ..Default::default()
    });
    assert_eq!(tab.restart_offer().unwrap().thread.as_ref(), Some(&thread));
    tab.update_restart(&Update {
        agent: Some(Agent::Claude),
        ..Default::default()
    });
    assert!(tab.restart.is_none());
}
