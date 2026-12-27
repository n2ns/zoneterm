//! Saving a file on the machine that runs this, for n2n-server and for ZoneTerm itself.
use crate::frames::{CHANGED, DATA, DENIED, NOT_FILE, UNAVAILABLE};
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, Write};
use std::path::Path;

/// The largest file to compare before a write. ZoneTerm reads none as large as this.
const LIMIT: u64 = 64 << 20;

pub fn digest(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// Replace the content of the regular file at `path` and return the status for the reply. With
/// `expected`, only replace the content with that digest. Without it, replace any content or
/// create the file.
///
/// The file is written in place, so it keeps its owner, permissions, access lists and links.
pub fn write(path: &Path, expected: Option<&[u8; 32]>, data: &[u8]) -> u8 {
    // Never open a device or FIFO on purpose.
    match std::fs::metadata(path) {
        Ok(info) if !info.is_file() => return NOT_FILE,
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if expected.is_some() {
                return CHANGED;
            }
        }
        Err(error) => return failure(&error),
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(expected.is_none())
        .truncate(false)
        .open(path);
    let mut file = match file {
        Ok(file) => file,
        Err(error) => return failure(&error),
    };
    let mut old = Vec::new();
    let complete = match file.metadata() {
        Ok(info) if !info.is_file() => return NOT_FILE,
        Ok(info) => info.len() <= LIMIT,
        Err(error) => return failure(&error),
    };
    if complete && let Err(error) = (&file).take(LIMIT).read_to_end(&mut old) {
        return failure(&error);
    }
    if complete && old == data {
        // An earlier write may have succeeded although its reply was lost.
        return DATA;
    }
    if expected.is_some_and(|expected| !complete || digest(&old) != *expected) {
        return CHANGED;
    }
    match replace(&mut file, data) {
        Ok(()) => DATA,
        Err(error) => {
            // The disk can be full. The old content still has its space there.
            if complete {
                let _ = replace(&mut file, &old);
            }
            failure(&error)
        }
    }
}

/// Write before cutting the file, so that a failure leaves its space to the old content.
fn replace(file: &mut File, data: &[u8]) -> io::Result<()> {
    file.rewind()?;
    file.write_all(data)?;
    file.set_len(data.len() as u64)?;
    // A network file system may report a full disk only now.
    file.sync_data()
}

fn failure(error: &io::Error) -> u8 {
    match error.kind() {
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => DENIED,
        _ => UNAVAILABLE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_the_expected_content() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("示例.txt");
        std::fs::write(&path, "a longer text\r\n").unwrap();
        let expected = digest(b"a longer text\r\n");
        assert_eq!(write(&path, Some(&expected), b"short\r\n"), DATA);
        assert_eq!(std::fs::read(&path).unwrap(), b"short\r\n");
        // The reply of that write may be lost.
        assert_eq!(write(&path, Some(&expected), b"short\r\n"), DATA);
        assert_eq!(write(&path, Some(&expected), b"other"), CHANGED);
        assert_eq!(std::fs::read(&path).unwrap(), b"short\r\n");
        assert_eq!(write(&path, None, b"other"), DATA);
        assert_eq!(std::fs::read(&path).unwrap(), b"other");
        assert_eq!(write(directory.path(), None, b"x"), NOT_FILE);
    }

    #[test]
    fn a_missing_file_has_changed_and_can_be_created() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("missing");
        assert_eq!(write(&path, Some(&digest(b"")), b"x"), CHANGED);
        assert!(!path.exists());
        assert_eq!(write(&path, None, b"x"), DATA);
        assert_eq!(std::fs::read(&path).unwrap(), b"x");
        assert_eq!(write(&path.join("child"), None, b"x"), UNAVAILABLE);
    }

    #[cfg(unix)]
    #[test]
    fn keeps_permissions_and_links() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("run.sh");
        std::fs::write(&file, "old").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o751)).unwrap();
        let (link, twin) = (directory.path().join("link"), directory.path().join("twin"));
        symlink(&file, &link).unwrap();
        std::fs::hard_link(&file, &twin).unwrap();
        let before = file.metadata().unwrap();
        assert_eq!(write(&link, Some(&digest(b"old")), b"new"), DATA);
        let after = file.metadata().unwrap();
        assert_eq!(after.mode(), before.mode());
        assert_eq!(after.ino(), before.ino());
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(std::fs::read(&twin).unwrap(), b"new");
    }
}
