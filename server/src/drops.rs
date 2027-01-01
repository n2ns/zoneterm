//! Files dropped on a terminal of this host. ZoneTerm uploads them, because the terminal cannot
//! read the computer that they come from.
use n2n_protocol::app_id;
use n2n_protocol::frames::{DATA, NOT_FILE, UNAVAILABLE};
use std::ffi::OsStr;
use std::fs::{DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// AI sessions can refer to a dropped file when they resume.
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);

fn root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
    Some(Path::new(&home).join(concat!(".cache/", app_id!(), "/drops")))
}

fn split(payload: &[u8]) -> Option<(&Path, &[u8])> {
    let end = payload.iter().position(|&byte| byte == 0)?;
    let path = Path::new(OsStr::from_bytes(&payload[..end]));
    Some((path, &payload[end + 1..]))
}

/// The payload is the name of a file and its first bytes. Replies with the path of the new file.
pub fn start(payload: &[u8]) -> (u8, Vec<u8>) {
    let (Some(root), Some((name, data))) = (root(), split(payload)) else {
        return (UNAVAILABLE, Vec::new());
    };
    // Only a plain name, which cannot leave its folder.
    if name.file_name() != Some(name.as_os_str()) {
        return (NOT_FILE, Vec::new());
    }
    remove_old(&root);
    match create(&root, name, data) {
        Ok(path) => (DATA, path.into_os_string().into_encoded_bytes()),
        Err(_) => (UNAVAILABLE, Vec::new()),
    }
}

/// The payload is a path that `start` returned and the next bytes of the file.
pub fn append(payload: &[u8]) -> u8 {
    let Some((path, data)) = split(payload) else {
        return UNAVAILABLE;
    };
    let folder = path.parent().and_then(Path::parent);
    if folder.is_none() || folder != root().as_deref() {
        return UNAVAILABLE;
    }
    let written = OpenOptions::new()
        .append(true)
        .open(path)
        .and_then(|mut file| file.write_all(data));
    match written {
        Ok(()) => DATA,
        Err(_) => {
            // Part of a file is of no use, and the disk may be full.
            remove(path);
            UNAVAILABLE
        }
    }
}

/// Each file gets a folder of its own, so it keeps its name and never replaces another file.
fn create(root: &Path, name: &Path, data: &[u8]) -> io::Result<PathBuf> {
    let mut folders = DirBuilder::new();
    folders.mode(0o700);
    folders.recursive(true).create(root)?;
    folders.recursive(false);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let mut id = now.unwrap_or_default().as_millis();
    let folder = loop {
        let folder = root.join(format!("{id:x}"));
        match folders.create(&folder) {
            Ok(()) => break folder,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => id += 1,
            Err(error) => return Err(error),
        }
    };
    let path = folder.join(name);
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut file| file.write_all(data));
    if let Err(error) = written {
        remove(&path);
        return Err(error);
    }
    Ok(path)
}

fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
    if let Some(folder) = path.parent() {
        let _ = std::fs::remove_dir(folder);
    }
}

fn remove_old(root: &Path) {
    for folder in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let old = folder
            .metadata()
            .and_then(|info| info.modified())
            .is_ok_and(|time| time.elapsed().is_ok_and(|age| age > KEEP));
        if old {
            let _ = std::fs::remove_dir_all(folder.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn files_keep_their_names_in_private_folders() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("a/drops");
        let name = Path::new("图 1.png");
        let first = create(&root, name, b"1").unwrap();
        let second = create(&root, name, b"2").unwrap();
        assert_ne!(first, second);
        for (path, data) in [(&first, b"1"), (&second, b"2")] {
            assert_eq!(path.file_name(), Some(name.as_os_str()));
            assert_eq!(std::fs::read(path).unwrap(), data);
            let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(path), 0o600);
            assert_eq!(mode(path.parent().unwrap()), 0o700);
        }
        let old = std::fs::File::open(first.parent().unwrap()).unwrap();
        old.set_modified(SystemTime::now() - KEEP - Duration::from_secs(60))
            .unwrap();
        remove_old(&root);
        assert!(!first.exists() && second.exists());
    }

    #[test]
    fn names_and_paths_cannot_leave_the_folder() {
        for name in ["", ".", "..", "a/b", "/etc/x", "a/"] {
            assert_eq!(start(format!("{name}\0data").as_bytes()).0, NOT_FILE);
        }
        assert_eq!(start(b"no end").0, UNAVAILABLE);
        for path in ["/etc/hosts", "relative", ""] {
            assert_eq!(append(format!("{path}\0data").as_bytes()), UNAVAILABLE);
        }
    }
}
