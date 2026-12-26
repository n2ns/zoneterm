//! Optimistic per-host folder edits and reconciliation with the serial writer.
use super::super::HostContext;
use crate::settings::{DirectoryEdit, Storage};
use std::io;
use zoneterm_engine::host::Host;

pub(super) struct DirectoryWrite {
    host: Host,
    path: String,
    previous: Vec<String>,
    edit: DirectoryEdit,
    revision: u64,
}

pub(super) struct SavedFolders {
    pub host: Host,
    edit: DirectoryEdit,
    revision: u64,
    result: io::Result<Vec<String>>,
}

impl HostContext {
    fn directories(&mut self, edit: DirectoryEdit) -> &mut Vec<String> {
        match edit {
            DirectoryEdit::Visit | DirectoryEdit::Forget => &mut self.recent,
            DirectoryEdit::Pin(_) => &mut self.pinned,
        }
    }

    pub(super) fn edit_directory(
        &mut self,
        edit: DirectoryEdit,
        path: &str,
    ) -> Option<DirectoryWrite> {
        let host = self.id.clone();
        let dirs = self.directories(edit);
        let previous = dirs.clone();
        edit.apply(&host, dirs, path);
        // The file can hold a folder to drop that this window does not know.
        let drop = matches!(edit, DirectoryEdit::Forget | DirectoryEdit::Pin(false));
        if *dirs == previous && !drop {
            return None;
        }
        self.directory_revision = self.directory_revision.wrapping_add(1);
        self.directory_pending += 1;
        Some(DirectoryWrite {
            host,
            path: path.to_owned(),
            previous,
            edit,
            revision: self.directory_revision,
        })
    }

    pub(super) fn folders_saved(&mut self, saved: SavedFolders) -> io::Result<bool> {
        // The host may have been removed and returned without this edit.
        let Some(pending) = self.directory_pending.checked_sub(1) else {
            return Ok(false);
        };
        self.directory_pending = pending;
        let dirs = saved.result?;
        if self.directory_revision != saved.revision {
            return Ok(false);
        }
        let local = self.directories(saved.edit);
        if *local == dirs {
            return Ok(false);
        }
        *local = dirs;
        Ok(true)
    }
}

impl DirectoryWrite {
    /// Submit synchronously so edits reach the worker in the order of user actions.
    pub(super) fn submit(self, storage: &Storage) -> impl Future<Output = SavedFolders> + use<> {
        let Self {
            host,
            path,
            previous,
            edit,
            revision,
        } = self;
        let (tx, rx) = async_channel::bounded(1);
        let name = host.clone();
        storage.submit(move || {
            let _ = tx.try_send(edit.save(name, path, previous));
        });
        async move {
            let result = rx.recv().await.map_err(io::Error::other).and_then(|r| r);
            SavedFolders {
                host,
                edit,
                revision,
                result,
            }
        }
    }
}

#[test]
fn newer_folder_edits_survive_earlier_replies() {
    let mut host = HostContext::default();
    let first = host.edit_directory(DirectoryEdit::Visit, "/one").unwrap();
    assert!(host.edit_directory(DirectoryEdit::Visit, "/one").is_none());
    let second = host.edit_directory(DirectoryEdit::Visit, "/two").unwrap();
    let saved = |write: DirectoryWrite, dirs: &[&str]| SavedFolders {
        host: write.host,
        edit: write.edit,
        revision: write.revision,
        result: Ok(dirs.iter().map(|s| s.to_string()).collect()),
    };
    assert!(!host.folders_saved(saved(first, &["/one"])).unwrap());
    assert_eq!(host.recent, ["/two", "/one"]);
    assert!(
        host.folders_saved(saved(second, &["/two", "/other", "/one"]))
            .unwrap()
    );
    assert_eq!(host.recent, ["/two", "/other", "/one"]);
    assert_eq!(host.directory_pending, 0);
}
