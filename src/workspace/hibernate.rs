use crate::{Agent, Session, SessionId, Status, Tab, Workspace, session::Launch};
use gpui::{AppContext, Context};
use n2n_terminal::{ai::recovery::check_session, wsl::Query};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

const DELAY: Duration = Duration::from_secs(30 * 60);
const CACHE_DELAY: Duration = Duration::from_secs(60);

#[cfg(windows)]
fn release_startup_allocations() {
    use windows_sys::Win32::System::{
        Memory::{GetProcessHeap, HeapOptimizeResources, HeapSetInformation},
        SystemServices::{
            HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION, HEAP_OPTIMIZE_RESOURCES_INFORMATION,
        },
    };
    let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION {
        Version: HEAP_OPTIMIZE_RESOURCES_CURRENT_VERSION,
        Flags: 0,
    };
    // SAFETY: Only the process heap's unused caches are eligible for release.
    // The structure and its size remain valid throughout the synchronous call.
    unsafe {
        HeapSetInformation(
            GetProcessHeap(),
            HeapOptimizeResources,
            (&raw const info).cast(),
            std::mem::size_of_val(&info),
        );
    }
}

pub(crate) struct Idle {
    since: Instant,
    visible: bool,
    hidden_since: Option<Instant>,
    compacting: Option<Arc<()>>,
    checking: Option<Arc<()>>,
    pub sleeping: bool,
    pub(super) manual_resume: bool,
}

impl Default for Idle {
    fn default() -> Self {
        Self {
            since: Instant::now(),
            visible: false,
            hidden_since: Some(Instant::now()),
            compacting: None,
            checking: None,
            sleeping: false,
            manual_resume: false,
        }
    }
}

impl Idle {
    pub(super) fn begin_restore(&mut self) -> Option<(Weak<()>, Query)> {
        if !self.sleeping || !self.visible || self.checking.is_some() {
            return None;
        }
        let (owner, query) = Query::cancellable();
        Some((Arc::downgrade(self.checking.insert(owner)), query))
    }

    pub fn set_visible(&mut self, visible: bool) -> bool {
        if visible != self.visible {
            self.visible = visible;
            self.hidden_since = (!visible).then(Instant::now);
            self.touch();
            return true;
        }
        false
    }

    pub fn touch(&mut self) {
        self.since = Instant::now();
        self.compacting = None;
        self.checking = None;
    }

    fn release_frame(&mut self) -> bool {
        if self
            .hidden_since
            .is_some_and(|since| since.elapsed() >= CACHE_DELAY)
        {
            self.hidden_since = None;
            return true;
        }
        false
    }

    fn begin_compaction(&mut self, status: Status) -> Option<Weak<()>> {
        if self.visible
            || self.sleeping
            || self.compacting.is_some()
            || self.since.elapsed() < CACHE_DELAY
            || matches!(status, Status::Running | Status::Waiting)
        {
            return None;
        }
        Some(Arc::downgrade(self.compacting.insert(Arc::new(()))))
    }
}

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
    pub(crate) fn check(&self, distro: &str, query: &Query) -> bool {
        check_session(
            distro,
            &self.cwd,
            self.agent,
            &self.thread,
            query,
            Some(self.launcher),
        )
    }
}

impl Workspace {
    #[cfg(test)]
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
            || self.tabs.active == Some(tab.id)
            || tab.idle.visible
            || self.panes.visible().contains(&tab.id)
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
        let visible = self.panes.visible();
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
                release_startup_allocations();
            })
            .detach();
        }
        let distro = self.wsl.distro.clone();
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
                            work.push((candidate, query));
                        }
                    }
                    work
                }) else {
                    return;
                };
                for (candidate, query) in candidates {
                    let distro = distro.clone();
                    let checked = cx
                        .background_spawn(async move {
                            candidate.check(&distro, &query).then_some(candidate)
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
        if let Some((agent, thread)) = tab.pending_resume() {
            self.verify_resume(index, agent, thread, cx);
        } else if let Some((agent, thread)) = tab.agent.zip(tab.thread.clone()) {
            if agent.requires_verified_resume() {
                self.tabs[index].idle.manual_resume = true;
                self.verify_resume(index, agent, thread, cx);
            } else {
                self.start_sleeping_tab(index, Some(Launch::Resume(agent, thread)), cx);
            }
        }
    }

    pub(super) fn start_sleeping_tab(
        &mut self,
        index: usize,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) {
        #[cfg(test)]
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
            &self.wsl.distro,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_checks_run_once_and_cancel_when_hidden() {
        let mut idle = Idle {
            sleeping: true,
            ..Default::default()
        };
        assert!(idle.begin_restore().is_none());
        idle.set_visible(true);
        let (token, _) = idle.begin_restore().unwrap();
        assert!(idle.begin_restore().is_none());
        idle.set_visible(false);
        idle.set_visible(true);
        assert!(idle.begin_restore().is_some());
        assert_eq!(token.strong_count(), 0);
    }

    #[test]
    fn only_idle_hidden_terminals_are_compacted_and_work_is_cancellable() {
        let mut idle = Idle::default();
        assert!(!idle.release_frame());
        assert!(idle.begin_compaction(Status::Idle).is_none());
        idle.since -= CACHE_DELAY;
        idle.hidden_since = Some(idle.since);
        assert!(idle.release_frame());
        assert!(!idle.release_frame());
        for status in [Status::Running, Status::Waiting] {
            assert!(idle.begin_compaction(status).is_none());
        }
        let first = idle.begin_compaction(Status::Done).unwrap();
        assert!(idle.begin_compaction(Status::Done).is_none());
        idle.touch();
        assert_eq!(first.strong_count(), 0);
        idle.since -= CACHE_DELAY;
        let second = idle.begin_compaction(Status::Idle).unwrap();
        idle.set_visible(true);
        assert_eq!(second.strong_count(), 0);
        idle.since -= CACHE_DELAY;
        assert!(idle.begin_compaction(Status::Idle).is_none());
        assert!(!idle.release_frame());
    }
}
