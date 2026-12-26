//! Narrow handles for asynchronous work and short-lived grid access.
use super::{Agent, Proxy, Session, State};
use crate::{SessionId, Status};
use alacritty_terminal::{Term, sync::FairMutex, term::TermMode};
use std::ops::DerefMut;
use std::sync::{Arc, Weak};

/// A replaced PTY must not receive a wake or an operation queued for its predecessor.
pub struct SessionIdentity(
    pub(super) Weak<FairMutex<Term<Proxy>>>,
    pub(super) Arc<std::sync::atomic::AtomicU64>,
    pub(super) Arc<std::sync::atomic::AtomicU64>,
);

impl SessionIdentity {
    pub fn matches(&self, session: &Session) -> bool {
        self.0.as_ptr() == Arc::as_ptr(&session.term)
    }

    /// Release the grid between batches. Activation and output drop the owner.
    pub fn compact_history(&self, token: Weak<()>) {
        const BATCH: usize = 32;
        let mut offset = 0;
        while token.strong_count() != 0 {
            let Some(term) = self.0.upgrade() else { break };
            let Some(mut grid) = term.try_lock_unfair() else {
                break;
            };
            if grid.compact_history(offset, BATCH).0 < BATCH {
                break;
            }
            offset += BATCH;
        }
    }
}

/// Unlike a session wake, an asynchronous paste belongs to one foreground client.
pub struct InputTarget {
    session: SessionIdentity,
    generation: u64,
}

impl InputTarget {
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn matches(&self, session: &Session) -> bool {
        if !self.session.matches(session) {
            return false;
        }
        let state = session.proxy.state.lock();
        !state.update.exited && state.input_generation == self.generation
    }

    pub fn deliver(&self, session: &Session, encode: impl FnOnce(TermMode) -> Vec<u8>) -> bool {
        session.input_checked(Some(self), |mode| Some(encode(mode)))
    }

    /// Recheck the foreground and paste mode under the grid lock before queueing the draft.
    pub fn deliver_handoff(&self, session: &Session, bytes: Vec<u8>) -> bool {
        session.input_checked(Some(self), |mode| {
            let state = session.proxy.state.lock();
            (mode.contains(TermMode::BRACKETED_PASTE)
                && state.activity.agent().is_some()
                && !state.activity.session_ended()
                && !state.binding.has_pending_source()
                && matches!(state.activity.current(), Status::Idle | Status::Done))
            .then_some(bytes)
        })
    }
}

impl State {
    pub(super) fn thread(&self) -> Option<SessionId> {
        self.activity.thread().cloned()
    }
}

impl Session {
    /// A foreground change may still be queued for UI delivery after verification.
    pub fn can_restart(&self) -> bool {
        let state = self.proxy.state.lock();
        state.activity.agent().is_none()
            && !state.binding.has_pending_source()
            && !state.update.exited
            && state.update.ended.is_none()
    }

    /// Read the parser's current owner on close, even if its UI wake is still queued.
    /// Only direct launchers have a known approval policy. A shell command may
    /// have supplied its own permission flags, which must never be replayed.
    pub fn resume_target(
        &self,
        pending: Option<(Agent, SessionId)>,
    ) -> Option<(Agent, SessionId, bool)> {
        let state = self.proxy.state.lock();
        if state.update.exited || state.binding.has_pending_source() {
            return None;
        }
        let agent = state.activity.agent();
        if let Some((agent, id)) = agent.zip(state.activity.signed_id()) {
            return Some((agent, id.clone(), state.launcher.is_some()));
        }
        let (expected, id) = pending?;
        (!state.update.command_exited
            && state.activity.session_id().is_none()
            && !state.activity.unverified()
            && id.valid_for(expected)
            && agent.is_none_or(|a| a == expected))
        .then_some((expected, id, true))
    }

    pub fn identity(&self) -> SessionIdentity {
        SessionIdentity(
            Arc::downgrade(&self.term),
            self.proxy.revision.clone(),
            self.proxy.layout.clone(),
        )
    }

    pub fn input_target(
        &self,
        agent: Option<Agent>,
        thread: Option<SessionId>,
    ) -> Option<InputTarget> {
        let state = self.proxy.state.lock();
        if state.update.exited
            || state.activity.session_ended()
            || (agent.is_some() && state.binding.has_pending_source())
            || state.activity.agent() != agent
            || state.activity.thread() != thread.as_ref()
        {
            return None;
        }
        Some(InputTarget {
            session: self.identity(),
            generation: state.input_generation,
        })
    }

    pub fn mode(&self) -> TermMode {
        *self.term.lock().mode()
    }

    pub fn try_mode(&self) -> Option<TermMode> {
        self.term.try_lock_unfair().map(|term| *term.mode())
    }

    pub fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string()
    }

    /// Pointer hit testing and selection updates require a single consistent grid.
    pub fn grid_lock(&self) -> impl DerefMut<Target = Term<Proxy>> + '_ {
        self.term.lock()
    }

    /// Queue fairly when the caller cannot defer painting for another frame.
    pub fn paint_grid(&self, wait: bool) -> Option<impl DerefMut<Target = Term<Proxy>> + '_> {
        if wait {
            Some(self.term.lock())
        } else {
            self.term.try_lock_unfair()
        }
    }
}
