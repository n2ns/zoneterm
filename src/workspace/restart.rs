//! Restart a finished client without typing a command into an interactive shell.
use super::*;
use crate::{
    SessionId, Status,
    session::{EndedAi, Launch, LaunchPolicy},
};
use std::sync::Arc;
use zoneterm_engine::{ai::recovery::check_session, host::Query};

pub(crate) struct Restart {
    pub agent: Agent,
    pub thread: Option<SessionId>,
    pub cwd: String,
    pub visible: bool,
    auto_approve: bool,
    starting: bool,
    /// The client ended because the connection to the SSH host was lost.
    lost: bool,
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
                && !self.disconnected
                && self.agent.is_none()
                && self.shell.is_none()
                && !self.idle.sleeping
                && self.pending_resume().is_none()
        })
    }

    /// Whether a new client ended a check that Resume still waits for.
    pub(crate) fn update_restart(&mut self, update: &crate::session::Update) -> bool {
        if update.agent.is_some() {
            return self.restart.take().is_some_and(|offer| offer.checking());
        } else if update.exited
            && self.disconnected
            && let Some((agent, thread)) = self.pending_resume()
        {
            // The client had not started or not reported its session yet.
            self.track_launch(None);
            self.note_lost(agent, thread);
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
            // The shell below the client can have more permissions.
            auto_approve: ended.managed && self.launch_policy.auto_approves(ended.agent),
            cwd: ended.cwd.clone().unwrap_or_else(|| self.cwd.clone()),
            visible: true,
            starting: false,
            lost: self.disconnected,
            checking: None,
        }));
    }

    /// The host could not be reached to resume this session.
    pub(super) fn lose(&mut self, agent: Agent, thread: SessionId) {
        self.track_launch(None);
        self.note_lost(agent, thread);
        self.cut_off();
    }

    /// The host could not be reached to start this terminal.
    pub(super) fn cut_off(&mut self) {
        self.idle.touch();
        self.idle.sleeping = false;
        self.idle.start = None;
        self.exited = true;
        self.disconnected = true;
    }

    /// A session that ZoneTerm was about to resume when the connection was lost.
    fn note_lost(&mut self, agent: Agent, thread: SessionId) {
        self.restart = Some(Box::new(Restart {
            agent,
            thread: Some(thread),
            auto_approve: self.launch_policy.auto_approves(agent),
            cwd: self.cwd.clone(),
            visible: true,
            starting: false,
            lost: true,
            checking: None,
        }));
    }

    /// The AI session that a lost connection ended, and whether it may auto-approve.
    pub(super) fn lost_ai(&self) -> Option<(Agent, SessionId, bool)> {
        let offer = self.restart.as_ref().filter(|offer| offer.lost)?;
        Some((offer.agent, offer.thread.clone()?, offer.auto_approve))
    }

    /// Where that session belongs. A shell below its client can be elsewhere.
    pub(super) fn lost_cwd(&self) -> Option<&str> {
        let offer = self.restart.as_ref().filter(|offer| offer.lost)?;
        Some(&offer.cwd)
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

    /// Replace a terminal that lost its connection.
    pub(super) fn reconnect(&mut self, session: Session, policy: LaunchPolicy, cwd: String) {
        self.replace_pty(session, policy, cwd);
        if let Some(offer) = &mut self.restart {
            // Only the first reconnect restores the session.
            offer.lost = false;
        }
    }

    /// Show the shell again after the client that ran over it.
    fn resume_shell(&mut self, shell: ParkedShell) {
        self.replace_pty(shell.session, shell.policy, shell.cwd);
        self.title = shell.title;
        self.view.previews = shell.previews;
        self.track_launch(None);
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
            offer.lost = false;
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
        if !self.hosts.current().agents.contains(&agent) {
            self.error = Some(self.missing_client(agent));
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
        let host = self.hosts.current().id.clone();
        let check = cx.background_spawn(async move {
            let valid = check_session(&host, &cwd, agent, &thread, &query, None).unwrap_or(false);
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
                if app.tabs.iter().any(|tab| app.is_open(tab, agent, &thread)) {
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
            offer.auto_approve && self.settings.auto_allow(offer.agent),
        );
        let size = self.initial_grid(tab.view.bounds.size);
        let cwd = offer.cwd.clone();
        let overlay = !tab.exited;
        let (session, rx) = match Session::launch_in_tab(
            &self.hosts.host_of(&tab.directory),
            &cwd,
            size,
            Some(launch.clone()),
            &policy,
            overlay,
        ) {
            Ok(result) => result,
            Err(e) => {
                self.error = Some(self.hosts.of(&tab.directory).start_error(e));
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
        tab.resume_shell(*shell);
        let id = tab.id;
        tab.session
            .set_visible(self.projects.panes().visible().contains(&id));
        tab.session.request_update();
        self.pty_changed(id);
        cx.notify();
    }

    pub(super) fn pty_changed(&mut self, id: usize) {
        if self.tabs.active == Some(id) {
            self.text.cancel_composition();
            self.pointer.pressed.clear();
            self.terminal_focus.reported = None;
            self.hosts
                .current_mut()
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
fn only_a_lost_connection_marks_the_session_to_restore() {
    use crate::session::Update;
    let thread = SessionId::parse(Agent::Pi, &uuid::Uuid::from_u128(42).to_string()).unwrap();
    let ended = || {
        Some(EndedAi {
            agent: Agent::Pi,
            thread: Some(thread.clone()),
            cwd: None,
            managed: false,
        })
    };
    let mut tab = Tab::new(1, 1, "/work".into(), Session::dormant(), Default::default());
    // The user ended this client. The connection is lost later.
    tab.update_restart(&Update {
        ended: ended(),
        ..Default::default()
    });
    assert!(tab.restart_offer().is_some());
    tab.disconnected = true;
    assert!(tab.lost_ai().is_none() && tab.restart_offer().is_none());

    tab.update_restart(&Update {
        ended: ended(),
        exited: true,
        ..Default::default()
    });
    assert_eq!(tab.lost_ai(), Some((Agent::Pi, thread.clone(), false)));
    tab.reconnect(Session::dormant(), Default::default(), "/work".into());
    assert!(tab.lost_ai().is_none() && tab.restart_offer().is_some());

    // The server could not be reached to resume the session, so the next login does.
    tab.idle.sleeping = true;
    tab.lose(Agent::Pi, thread.clone());
    assert!(tab.disconnected && tab.exited && !tab.idle.sleeping);
    assert_eq!(tab.lost_ai().unwrap().1, thread);
}

#[test]
fn repeated_resume_keeps_the_restriction_of_a_manual_launch() {
    let mut tab = Tab::new(1, 1, "/work".into(), Session::dormant(), Default::default());
    let agent = Agent::Codex;
    let mut ended = EndedAi {
        agent,
        thread: SessionId::parse(agent, &uuid::Uuid::from_u128(42).to_string()),
        cwd: None,
        managed: false,
    };
    tab.note_exit(&ended);
    let mut policy = tab.launch_policy;
    policy.restrict_approval(agent, tab.restart_offer().unwrap().auto_approve);
    assert!(!policy.auto_approves(agent));
    let shell = tab.replace_pty(Session::dormant(), policy, "/work".into());
    ended.managed = true;
    tab.note_exit(&ended);
    tab.resume_shell(shell);
    assert!(tab.launch_policy.auto_approves(agent));
    assert!(!tab.restart_offer().unwrap().auto_approve);
}

#[test]
fn a_connection_lost_during_a_resume_keeps_its_session() {
    use crate::session::Update;
    let agent = Agent::Pi;
    let thread = SessionId::parse(agent, &uuid::Uuid::from_u128(42).to_string()).unwrap();
    let auto = LaunchPolicy {
        auto_approve: Agent::ALL.map(|_| true),
        ..Default::default()
    };
    let mut asks = auto;
    asks.restrict_approval(agent, false);
    let update = |tab: &mut Tab, update: Update| {
        tab.apply_update(update);
    };
    let lost = |ended| Update {
        ended,
        exited: true,
        disconnected: true,
        ..Default::default()
    };
    let ended = |thread| {
        Some(EndedAi {
            agent,
            thread,
            cwd: None,
            managed: true,
        })
    };
    // The client has or has not told its session yet, or never started.
    for ended in [ended(Some(thread.clone())), ended(None), None] {
        let mut tab = Tab::new(1, 1, "/work".into(), Session::dormant(), auto);
        // The client runs over the shell, with fewer permissions.
        let shell = tab.replace_pty(Session::dormant(), asks, "/work".into());
        tab.track_launch(Some(Launch::Restore(agent, thread.clone())));
        if let Some(ended) = &ended {
            update(
                &mut tab,
                Update {
                    agent: Some(agent),
                    thread: ended.thread.clone(),
                    ..Default::default()
                },
            );
        }
        update(&mut tab, lost(ended));
        tab.resume_shell(ParkedShell {
            cwd: "/other".into(),
            ..shell
        });
        update(&mut tab, lost(None));
        let (lost_agent, id, managed) = tab.lost_ai().expect("a lost session");
        assert_eq!((lost_agent, id), (agent, thread.clone()));
        assert!(!managed || !tab.launch_policy.auto_approves(agent));
        // The user went to another folder before the client resumed in its own.
        assert_eq!(tab.lost_cwd(), Some("/work"));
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
