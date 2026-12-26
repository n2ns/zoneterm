//! Parser replies share one FIFO. The UI resolves colors and a worker resolves
//! clipboard reads. The head stays queued during a read so nothing overtakes it.
use super::{Event, Proxy, Writer};
use crate::platform::clipboard;
use std::time::{Duration, Instant};
use std::{collections::VecDeque, sync::Arc};

pub(super) static CLIPBOARD_READER: std::sync::OnceLock<fn() -> String> =
    std::sync::OnceLock::new();

type Format = Arc<dyn Fn(&str) -> String + Sync + Send>;

enum Reply {
    Terminal(Event),
    Clipboard(Format, Option<Arc<str>>),
}

impl Reply {
    fn bytes(&self) -> usize {
        match self {
            Self::Terminal(Event::PtyWrite(text)) => text.len(),
            Self::Clipboard(_, Some(text)) => text.len(),
            _ => 0,
        }
    }
}

#[derive(Default)]
pub(super) struct Replies {
    queue: VecDeque<Reply>,
    bytes: usize,
    system_reads: usize,
    clipboard_budget: Option<(Instant, usize)>,
}

impl Replies {
    pub(super) const MAX_REQUESTS: usize = 4096;
    const MAX_BYTES: usize = 8 << 20;

    pub(super) fn reading_system(&self) -> bool {
        self.system_reads != 0
    }

    // Charge the encoded text before allocating it. A full budget returns
    // an empty OSC 52 response so a probing application can still proceed.
    fn allow_clipboard(&mut self, len: usize, now: Instant) -> bool {
        let (start, left) = self.clipboard_budget.get_or_insert((now, Self::MAX_BYTES));
        if now.duration_since(*start) >= Duration::from_secs(1) {
            *start = now;
            *left = Self::MAX_BYTES;
        }
        let encoded = len.div_ceil(3).saturating_mul(4);
        if encoded > *left {
            return false;
        }
        *left -= encoded;
        true
    }

    pub(super) fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.queue.len()
    }

    pub(super) fn ready(&self) -> bool {
        matches!(self.queue.front(), Some(Reply::Terminal(_)))
    }

    pub(super) fn push(&mut self, event: Event) -> bool {
        // Reserve space for a trailing device-attributes sentinel even during a color flood.
        if let Event::PtyWrite(text) = &event {
            if text.len() > Self::MAX_BYTES - self.bytes {
                return false;
            }
            if let Some(Reply::Terminal(Event::PtyWrite(last))) = self.queue.back_mut() {
                last.push_str(text);
                self.bytes += text.len();
                return true;
            }
        }
        self.enqueue(Reply::Terminal(event))
    }

    fn enqueue(&mut self, mut reply: Reply) -> bool {
        let extra = usize::from(matches!(reply, Reply::Terminal(Event::PtyWrite(_))));
        if self.queue.len() >= Self::MAX_REQUESTS + extra {
            return false;
        }
        if reply.bytes() > Self::MAX_BYTES - self.bytes {
            // Preserve the probe's position without retaining the oversized
            // snapshot or reading a newer value from the system clipboard.
            let Reply::Clipboard(_, copy) = &mut reply else {
                return false;
            };
            *copy = Some(Arc::from(""));
        }
        self.bytes += reply.bytes();
        self.system_reads += usize::from(matches!(reply, Reply::Clipboard(_, None)));
        self.queue.push_back(reply);
        true
    }

    fn pop(&mut self) -> Option<Reply> {
        let reply = self.queue.pop_front()?;
        self.bytes -= reply.bytes();
        self.system_reads -= usize::from(matches!(reply, Reply::Clipboard(_, None)));
        Some(reply)
    }

    pub(super) fn batch(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while events.len() < 256 && self.ready() {
            if let Some(Reply::Terminal(event)) = self.pop() {
                events.push(event);
            }
        }
        events
    }
}

impl Proxy {
    pub(super) fn read_clipboard(&self, format: Format) {
        let mut state = self.state.lock();
        let start = state.replies.is_empty();
        let copy = state.pending_copy.clone();
        if state.replies.enqueue(Reply::Clipboard(format, copy)) && start {
            drop(state);
            self.continue_replies();
        }
    }

    // Only the owner of the previous batch starts the next one.
    pub(super) fn continue_replies(&self) {
        let state = self.state.lock();
        if state.replies.is_empty() {
            return;
        }
        if state.replies.ready() {
            let _ = self.wake.try_send(());
            return;
        }
        drop(state);
        let proxy = self.clone();
        if std::thread::Builder::new()
            .name("OSC 52".into())
            .spawn(move || proxy.answer_clipboard())
            .is_err()
        {
            let mut state = self.state.lock();
            while !state.replies.ready() && state.replies.pop().is_some() {}
            let _ = self.wake.try_send(());
        }
    }

    fn answer_clipboard(&self) {
        loop {
            let (format, copy) = {
                let state = self.state.lock();
                let Some(Reply::Clipboard(format, copy)) = state.replies.queue.front() else {
                    let _ = self.wake.try_send(());
                    return;
                };
                (format.clone(), copy.clone())
            };
            if matches!(self.endpoint.lock().writer, Writer::Closed) {
                self.state.lock().replies = Replies::default();
                let _ = self.wake.try_send(());
                return;
            }
            let system;
            let text = match copy.as_deref() {
                Some(value) => value,
                None => {
                    system = CLIPBOARD_READER.get().copied().unwrap_or(clipboard::text)();
                    &system
                }
            };
            let allowed = self
                .state
                .lock()
                .replies
                .allow_clipboard(text.len(), Instant::now());
            let response = format(if allowed { text } else { "" });
            self.endpoint.lock().send(response.into_bytes());
            // Retire the worker atomically with removing the last read.
            let mut state = self.state.lock();
            state.replies.pop();
            if state.replies.is_empty() || state.replies.ready() {
                let _ = self.wake.try_send(());
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_snapshot_still_gets_an_empty_reply() {
        let mut replies = Replies {
            bytes: Replies::MAX_BYTES,
            ..Default::default()
        };
        assert!(replies.enqueue(Reply::Clipboard(Arc::new(str::to_owned), Some("x".into()))));
        assert!(!replies.reading_system());
        assert!(matches!(replies.pop(), Some(Reply::Clipboard(_, Some(text))) if text.is_empty()));
    }

    #[test]
    fn clipboard_budget_counts_encoded_bytes_across_batches() {
        let mut replies = Replies::default();
        let now = Instant::now();
        for _ in 0..2 {
            assert!(replies.allow_clipboard(3 << 20, now));
        }
        assert!(!replies.allow_clipboard(1, now));
        assert!(replies.allow_clipboard(1, now + Duration::from_secs(1)));
        assert!(!replies.allow_clipboard(8 << 20, now + Duration::from_secs(1)));
    }
}
