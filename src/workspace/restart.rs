//! Restart a finished client without typing a command into an interactive shell.
use super::*;
use crate::session::Launch;
use std::sync::Arc;
use zoneterm_engine::{ai::recovery::check_session, host::Query};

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
                if app.active() != Some(id)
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
        if self.active() == Some(id) {
            self.text.cancel_composition();
            self.pointer.pressed.clear();
            self.terminal_focus.reported = None;
            self.projects.set_directory(&self.tabs.get(id).unwrap().cwd);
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
