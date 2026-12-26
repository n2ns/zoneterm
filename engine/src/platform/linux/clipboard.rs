//! OSC 52 clipboard reads on the session's reply worker.
//!
//! X11 and Wayland give the clipboard to a connection, and the window's belongs to the GPUI
//! thread. The application installs a queue, and that thread answers the reads.
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

/// One read. Send the clipboard text to it, or drop it when there is none.
pub type Request = mpsc::SyncSender<String>;

static READS: OnceLock<async_channel::Sender<Request>> = OnceLock::new();

/// The reads to answer. Call once.
pub fn requests() -> async_channel::Receiver<Request> {
    let (sender, receiver) = async_channel::unbounded();
    let _ = READS.set(sender);
    receiver
}

/// The clipboard text, or an empty string when there is none.
pub(crate) fn text() -> String {
    let Some(reads) = READS.get() else {
        return String::new();
    };
    let (reply, text) = mpsc::sync_channel(1);
    if reads.try_send(reply).is_err() {
        return String::new();
    }
    // The program that owns the clipboard may not answer.
    text.recv_timeout(Duration::from_secs(5))
        .unwrap_or_default()
}
