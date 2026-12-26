use crate::{Agent, Session, SessionId, Status, Tab, Workspace, session::Launch};
use gpui::{AppContext, Context};
use std::time::{Duration, Instant};
use zoneterm_engine::host::Host;
use zoneterm_engine::{ai::recovery::check_session, host::Query};

const DELAY: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, PartialEq)]
pub(crate) struct Candidate {
    tab: usize,
    launcher: u32,
    agent: Agent,
    thread: SessionId,
    cwd: String,
    since: Instant,
}

impl Candidate {
    pub(crate) fn check(&self, host: &Host, query: &Query) -> bool {
        check_session(
            host,
            &self.cwd,
            self.agent,
            &self.thread,
            query,
            Some(self.launcher),
        )
        .unwrap_or(false)
    }
}

impl Workspace {
    #[cfg(any(test, feature = "window-test"))]
    pub(crate) fn test_idle(&mut self, id: usize) -> Option<Candidate> {
        let index = self.tabs.index_of(id)?;
        self.tabs[index].idle.touch();
        assert!(self.candidate(&self.tabs[index]).is_none());
        self.tabs[index].idle.since = Instant::now() - DELAY;
        self.candidate(&self.tabs[index])
    }
    fn candidate(&self, tab: &Tab) -> Option<Candidate> {
        if !self.settings.hibernate
            || tab.idle.sleeping
            || tab.exited
            || tab.status != Status::Done
            || self.active() == Some(tab.id)
            || tab.idle.visible
            || self.projects.panes().visible().contains(&tab.id)
            || tab.idle.since.elapsed() < DELAY
            || self.overlays.handoff.is_some()
            || self.overlays.pending_close.is_some()
        {
            return None;
        }
        let (agent, thread) = (tab.agent?, tab.thread.as_ref()?);
        Some(Candidate {
            tab: tab.id,
            launcher: tab.session.idle_launcher(agent, thread)?,
            agent,
            thread: thread.clone(),
            cwd: tab.cwd.clone(),
            since: tab.idle.since,
        })
    }

    fn trim_background_tabs(&mut self, cx: &mut Context<Self>) {
        let visible = self.projects.panes().visible();
        let mut work = Vec::new();
        for tab in &mut self.tabs {
            if visible.contains(&tab.id) {
                continue;
            }
            if tab.idle.release_frame() {
                *tab.view.frame = Default::default();
            }
            if let Some(token) = tab.idle.begin_compaction(tab.status) {
                work.push((tab.session.identity(), token));
            }
        }
        if work.is_empty() {
            return;
        }
        // Reuse the background pool. Output, activation or closure cancels the token
        // so compaction does not block input or painting.
        cx.background_spawn(async move {
            for (session, token) in work {
                session.compact_history(token);
            }
        })
        .detach();
    }

    pub(crate) fn start_idle_timer(&self, cx: &mut Context<Self>) {
        #[cfg(windows)]
        {
            let timer = cx.background_executor().timer(Duration::from_secs(4));
            cx.background_spawn(async move {
                timer.await;
                zoneterm_engine::platform::memory::release_startup_allocations();
            })
            .detach();
        }
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
                let Ok(candidates) = view.update(cx, |app, cx| {
                    app.trim_background_tabs(cx);
                    let mut work = Vec::new();
                    for index in 0..app.tabs.len() {
                        if let Some(candidate) = app.candidate(&app.tabs[index]) {
                            let (owner, query) = Query::cancellable();
                            app.tabs[index].idle.checking = Some(owner);
                            let host = app.hosts.host_of(&app.tabs[index].directory);
                            work.push((host.to_owned(), candidate, query));
                        }
                    }
                    work
                }) else {
                    return;
                };
                for (host, candidate, query) in candidates {
                    let checked = cx
                        .background_spawn(async move {
                            candidate.check(&host, &query).then_some(candidate)
                        })
                        .await;
                    if let Some(checked) = checked {
                        let _ = view.update(cx, |app, cx| app.hibernate(&checked, cx));
                    }
                }
            }
        })
        .detach();
    }

    pub(crate) fn hibernate(&mut self, checked: &Candidate, cx: &mut Context<Self>) {
        let Some(index) = self.tabs.index_of(checked.tab) else {
            return;
        };
        // The asynchronous check can finish after a switch, user input, or another turn.
        if self.candidate(&self.tabs[index]).as_ref() != Some(checked) {
            return;
        }
        let tab = &mut self.tabs[index];
        tab.idle.checking = None;
        tab.idle.sleeping = true;
        tab.session = Session::dormant();
        *tab.view.frame = Default::default();
        tab.view.previews = Default::default();
        cx.notify();
    }

    pub(crate) fn wake_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let tab = &self.tabs[index];
        if !tab.idle.sleeping {
            return;
        }
        let host = self.hosts.of(&tab.directory);
        if !host.ready() {
            let host = host.id.clone();
            self.connect_host(&host, cx);
        } else if let Some((agent, thread)) = tab.pending_resume() {
            self.verify_resume(index, agent, thread, cx);
        } else if let Some((agent, thread)) = tab.agent.zip(tab.thread.clone()) {
            // Waking an existing terminal is independent of the startup restore preference.
            self.tabs[index].idle.manual_resume = true;
            self.verify_resume(index, agent, thread, cx);
        } else {
            let launch = self.tabs[index].idle.start.take().map(Launch::New);
            self.start_sleeping_tab(index, launch, cx);
        }
    }

    pub(super) fn start_sleeping_tab(
        &mut self,
        index: usize,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) {
        #[cfg(any(test, feature = "window-test"))]
        assert!(launch.is_none() || crate::workspace::window_test::live_enabled());
        let size = self.initial_grid(self.tabs[index].view.bounds.size);
        let tab = &mut self.tabs[index];
        tab.idle.checking = None;
        tab.idle.manual_resume = false;
        if tab.shell.is_some() && launch.is_none() {
            self.return_to_shell(index, cx);
            return;
        }
        if let Some((agent, _)) = tab.pending_resume() {
            tab.launch_policy
                .restrict_approval(agent, self.settings.auto_allow(agent));
        }
        match Session::launch_in_tab(
            &self.hosts.host_of(&tab.directory),
            &tab.cwd,
            size,
            launch.clone(),
            &tab.launch_policy,
            tab.shell.is_some(),
        ) {
            Ok((session, rx)) => {
                tab.session = session;
                tab.track_launch(launch);
                *tab.view.frame = Default::default();
                tab.idle.sleeping = false;
                tab.status = Status::Idle;
                let id = tab.id;
                self.watch_session(id, rx, cx);
            }
            Err(e) => {
                self.error = Some(tr_fmt!(
                    "无法唤醒终端 · {e}",
                    "Could not resume terminal · {e}"
                ))
            }
        }
        cx.notify();
    }
}
