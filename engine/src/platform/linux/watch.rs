//! Wake on file replacements without polling the disk or blocking the UI thread.
use crate::app_name;
use rustix::{
    event::{EventfdFlags, PollFd, PollFlags, eventfd, poll},
    fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags},
    io::{Errno, retry_on_intr, write},
};
use std::{fs, io, mem::MaybeUninit, os::fd::OwnedFd, path::PathBuf, sync::Arc, thread};

/// The names that can change, files written in place and access that was restored.
const CHANGES: WatchFlags = WatchFlags::MOVED_TO
    .union(WatchFlags::CREATE)
    .union(WatchFlags::CLOSE_WRITE)
    .union(WatchFlags::ATTRIB);

/// After these the path no longer leads to the watched directory.
const GONE: ReadFlags = ReadFlags::DELETE_SELF
    .union(ReadFlags::MOVE_SELF)
    .union(ReadFlags::UNMOUNT)
    .union(ReadFlags::IGNORED);

pub struct Stop(Arc<OwnedFd>);

impl Drop for Stop {
    fn drop(&mut self) {
        let _ = write(&*self.0, &1u64.to_ne_bytes());
    }
}

/// The channel closes when the listener ends, also when the directory is removed or renamed.
pub fn start(dir: PathBuf) -> io::Result<(Stop, async_channel::Receiver<()>)> {
    let (tx, rx) = async_channel::bounded(1);
    // Shells must not inherit the descriptors.
    let events = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK)?;
    let stop = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
    let worker = stop.clone();
    thread::Builder::new()
        .name(concat!(app_name!(), " shared files").into())
        .spawn(move || {
            if let Err(e) = listen(dir, &events, &worker, &tx) {
                eprintln!("Cannot watch shared files: {e}");
            }
        })?;
    Ok((Stop(stop), rx))
}

fn listen(
    dir: PathBuf,
    events: &OwnedFd,
    stop: &OwnedFd,
    tx: &async_channel::Sender<()>,
) -> io::Result<()> {
    fs::create_dir_all(&dir)?;
    let own = WatchFlags::DELETE_SELF | WatchFlags::MOVE_SELF | WatchFlags::ONLYDIR;
    inotify::add_watch(events, &dir, CHANGES | own)?;
    // Catch updates between the initial startup reads and watch registration.
    let _ = tx.try_send(());
    let mut buffer = [MaybeUninit::uninit(); 4096];
    let mut reader = inotify::Reader::new(events, &mut buffer);
    loop {
        let mut ready = [
            PollFd::new(stop, PollFlags::IN),
            PollFd::new(events, PollFlags::IN),
        ];
        retry_on_intr(|| poll(&mut ready, None))?;
        if !ready[0].revents().is_empty() || tx.is_closed() {
            return Ok(());
        }
        // Read one batch, then look at `stop` again.
        loop {
            match reader.next() {
                Ok(event) if event.events().intersects(GONE) => {
                    return Err(io::Error::other(format!(
                        "{} was removed or renamed",
                        dir.display()
                    )));
                }
                Ok(_) => {}
                Err(Errno::INTR | Errno::AGAIN) => break,
                Err(e) => return Err(e.into()),
            }
            if reader.is_buffer_empty() {
                break;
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
        assert_eq!(next(&rx, QUIET), Err(TryRecvError::Empty));
        // Access that was restored makes a file readable without changing it.
        let access = fs::metadata(&file).unwrap().permissions();
        fs::set_permissions(&file, access).unwrap();
        assert_eq!(next(&rx, LONG), Ok(()));
    }

    #[test]
    fn a_burst_leaves_one_wake() {
        let root = tempfile::tempdir().unwrap();
        let (_stop, rx) = started(root.path().join("created"));
        // More than one buffer of events.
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
