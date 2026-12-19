//! Pair one process's window placement with its saved terminal layouts.
use std::{
    fs::{self, File, TryLockError},
    io,
    path::Path,
    sync::LazyLock,
};

pub(crate) struct Slot {
    pub(super) window: String,
    pub(crate) layouts: String,
    _lease: File,
}

pub(crate) fn slot() -> Option<&'static Slot> {
    // Keep the lease for the process lifetime. Even a crash releases the OS
    // lock. If reservation fails, never read or overwrite another instance.
    static ACTIVE: LazyLock<Option<Slot>> = LazyLock::new(|| {
        let dir = crate::settings::config_dir()?;
        Slot::claim(&dir)
            .inspect_err(|e| eprintln!("Could not reserve a window slot: {e}"))
            .ok()
    });
    ACTIVE.as_ref()
}

impl Slot {
    fn claim(dir: &Path) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        for index in 1usize.. {
            // Lock a stable file separate from the JSON files replaced on save.
            let lease = File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(dir.join(format!("instance-{index}.lock")))?;
            match lease.try_lock() {
                Ok(()) => {}
                Err(TryLockError::WouldBlock) => continue,
                Err(TryLockError::Error(e)) => return Err(e),
            }
            // The first instance keeps the original files without migration.
            let suffix = if index == 1 {
                String::new()
            } else {
                format!("-{index}")
            };
            return Ok(Self {
                window: format!("window{suffix}.json"),
                layouts: format!("layouts{suffix}.json"),
                _lease: lease,
            });
        }
        unreachable!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_are_exclusive_and_reuse_the_lowest_free_pair() {
        let dir = std::env::temp_dir().join(format!("n2n-slots-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        {
            let first = Slot::claim(&dir).unwrap();
            let second = Slot::claim(&dir).unwrap();
            assert_eq!(first.window, "window.json");
            assert_eq!(first.layouts, "layouts.json");
            assert_eq!(second.window, "window-2.json");
            assert_eq!(second.layouts, "layouts-2.json");
            drop(first);
            let reopened = Slot::claim(&dir).unwrap();
            assert_eq!(reopened.window, "window.json");
            assert_eq!(reopened.layouts, "layouts.json");
            drop(second);
            let next = Slot::claim(&dir).unwrap();
            assert_eq!(next.window, "window-2.json");
            assert_eq!(next.layouts, "layouts-2.json");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
