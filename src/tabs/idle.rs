//! How long a terminal has been hidden and idle, for freeing its frame and hibernating it.
use crate::{Agent, Status};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};
use zoneterm_engine::host::Query;

const CACHE_DELAY: Duration = Duration::from_secs(60);

pub(crate) struct Idle {
    pub(crate) since: Instant,
    pub(crate) visible: bool,
    hidden_since: Option<Instant>,
    compacting: Option<Arc<()>>,
    pub(crate) checking: Option<Arc<()>>,
    pub sleeping: bool,
    pub(crate) manual_resume: bool,
    /// The client to start in a new terminal that waits for a login.
    pub(crate) start: Option<Agent>,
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
            start: None,
        }
    }
}

impl Idle {
    pub(crate) fn begin_restore(&mut self) -> Option<(Weak<()>, Query)> {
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

    pub(crate) fn release_frame(&mut self) -> bool {
        if self
            .hidden_since
            .is_some_and(|since| since.elapsed() >= CACHE_DELAY)
        {
            self.hidden_since = None;
            return true;
        }
        false
    }

    pub(crate) fn begin_compaction(&mut self, status: Status) -> Option<Weak<()>> {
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
