//! Wake on file replacements without polling the disk or blocking the UI thread.
use crate::app_name;
use rustix::{
    event::kqueue::{
        Event, EventFilter, EventFlags, UserDefinedFlags, UserFlags, VnodeEvents, kevent, kqueue,
    },
    io::retry_on_intr,
};
use std::{
    fs, io,
    os::fd::{AsRawFd, OwnedFd},
    path::PathBuf,
    ptr::null_mut,
    sync::Arc,
    thread,
};

/// After these the path no longer leads to the watched directory.
const GONE: VnodeEvents = VnodeEvents::DELETE
    .union(VnodeEvents::RENAME)
    .union(VnodeEvents::REVOKE);

fn stop_event(flags: UserFlags) -> Event {
    let filter = EventFilter::User {
        ident: 0,
        flags,
        user_flags: UserDefinedFlags::new(0),
    };
    Event::new(filter, EventFlags::ADD, null_mut())
}

pub struct Stop(Arc<OwnedFd>);

impl Drop for Stop {
    fn drop(&mut self) {
        let mut none: [Event; 0] = [];
        // SAFETY: the event names no descriptor.
        let _ = unsafe { kevent(&*self.0, &[stop_event(UserFlags::TRIGGER)], &mut none, None) };
    }
}

/// The channel closes when the listener ends, also when the directory is removed or renamed.
/// A file that is written in place does not wake it, because the directory stays the same.
pub fn start(dir: PathBuf) -> io::Result<(Stop, async_channel::Receiver<()>)> {
    let (tx, rx) = async_channel::bounded(1);
    let queue = Arc::new(kqueue()?);
    let worker = queue.clone();
    thread::Builder::new()
        .name(concat!(app_name!(), " shared files").into())
        .spawn(move || {
            if let Err(e) = listen(dir, &worker, &tx) {
                eprintln!("Cannot watch shared files: {e}");
            }
        })?;
    Ok((Stop(queue), rx))
}

fn listen(dir: PathBuf, queue: &OwnedFd, tx: &async_channel::Sender<()>) -> io::Result<()> {
    fs::create_dir_all(&dir)?;
    // The queue drops its events when the descriptor closes.
    let opened = fs::File::open(&dir)?;
    if !opened.metadata()?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let changes = Event::new(
        EventFilter::Vnode {
            vnode: opened.as_raw_fd(),
            flags: VnodeEvents::WRITE | GONE,
        },
        EventFlags::ADD | EventFlags::CLEAR,
        null_mut(),
    );
    let mut none: [Event; 0] = [];
    // SAFETY: `opened` outlives every wait below. A stop that was triggered before stays so.
    unsafe {
        kevent(
            queue,
            &[changes, stop_event(UserFlags::NOINPUT)],
            &mut none,
            None,
        )
    }?;
    // Catch updates between the initial startup reads and watch registration.
    let _ = tx.try_send(());
    let mut events = Vec::with_capacity(2);
    loop {
        events.clear();
        // SAFETY: as above.
        retry_on_intr(|| unsafe {
            kevent(
                queue,
                &[],
                rustix::buffer::spare_capacity(&mut events),
                None,
            )
        })?;
        if tx.is_closed() {
            return Ok(());
        }
        for event in &events {
            match event.filter() {
                EventFilter::User { .. } => return Ok(()),
                EventFilter::Vnode { flags, .. } if flags.intersects(GONE) => {
                    return Err(io::Error::other(format!(
                        "{} was removed or renamed",
                        dir.display()
                    )));
                }
                _ => {}
            }
        }
        // A wake that nobody received yet covers this batch too.
        let _ = tx.try_send(());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_channel::{Receiver, TryRecvError};
    use std::time::{Duration, Instant};

    /// The next wake, or `Closed` once the listener has ended.
    fn next(rx: &Receiver<()>, limit: Duration) -> Result<(), TryRecvError> {
        let start = Instant::now();
        loop {
            match rx.try_recv() {
                Err(TryRecvError::Empty) if start.elapsed() < limit => {
                    thread::sleep(Duration::from_millis(5));
                }
                result => return result,
            }
        }
    }

    const LONG: Duration = Duration::from_secs(10);
    const QUIET: Duration = Duration::from_millis(200);

    fn started(dir: PathBuf) -> (Stop, Receiver<()>) {
        let (stop, rx) = start(dir).unwrap();
        assert_eq!(next(&rx, LONG), Ok(()), "the first wake");
        assert_eq!(next(&rx, QUIET), Err(TryRecvError::Empty));
        (stop, rx)
    }

    #[test]
    fn a_replaced_file_wakes_and_reading_it_does_not() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("settings.json");
        let other = tempfile::tempdir().unwrap();
        fs::write(&file, "old").unwrap();
        let (_stop, rx) = started(root.path().into());
        assert_eq!(fs::read(&file).unwrap(), b"old");
        assert_eq!(next(&rx, QUIET), Err(TryRecvError::Empty));
        // Only the rename happens in the watched directory.
        let new = other.path().join("new");
        fs::write(&new, "new").unwrap();
        fs::rename(&new, &file).unwrap();
        assert_eq!(next(&rx, LONG), Ok(()));
        assert_eq!(fs::read(&file).unwrap(), b"new");
    }

    #[test]
    fn a_burst_leaves_at_most_one_wake() {
        let root = tempfile::tempdir().unwrap();
        let (_stop, rx) = started(root.path().join("created"));
        for index in 0..500 {
            fs::write(root.path().join(format!("created/{index}")), "x").unwrap();
        }
        thread::sleep(QUIET);
        assert_eq!(next(&rx, LONG), Ok(()));
        assert_eq!(next(&rx, QUIET), Err(TryRecvError::Empty));
    }

    #[test]
    fn dropping_the_guard_ends_the_listener() {
        let root = tempfile::tempdir().unwrap();
        let (stop, rx) = started(root.path().into());
        drop(stop);
        assert_eq!(next(&rx, LONG), Err(TryRecvError::Closed));
        // Also before the directory is watched. The first wake may still arrive.
        let (stop, rx) = start(root.path().into()).unwrap();
        drop(stop);
        while next(&rx, LONG).is_ok() {}
        assert_eq!(rx.try_recv(), Err(TryRecvError::Closed));
    }

    #[test]
    fn a_directory_that_goes_away_ends_the_listener() {
        let root = tempfile::tempdir().unwrap();
        let ended = |rx: Receiver<()>| {
            // Emptying the directory can wake once more.
            while next(&rx, LONG).is_ok() {}
            assert_eq!(rx.try_recv(), Err(TryRecvError::Closed));
        };
        let dir = root.path().join(crate::app_id!());
        let (_stop, rx) = started(dir.clone());
        fs::remove_dir(&dir).unwrap();
        ended(rx);
        let (_stop, rx) = started(dir.clone());
        fs::rename(&dir, root.path().join("moved")).unwrap();
        ended(rx);
        // A file is in the way.
        fs::write(&dir, "").unwrap();
        let (_stop, rx) = start(dir).unwrap();
        ended(rx);
    }
}
