//! What Git ignores in a folder.
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// Longer than Git takes for a large repository, and short enough to wait for a listing.
const LIMIT: Duration = Duration::from_secs(5);

/// The entries that Git ignores among `names`, which are NUL-terminated and relative to the
/// folder that `git` runs in. A name returns as it was given. Without Git, or outside of a
/// working tree, there are none. Files that Git tracks do not count, even if a pattern names them.
/// `started` gets the process.
pub fn ignored(git: &mut Command, names: Vec<u8>, started: impl FnOnce(&Child)) -> Vec<u8> {
    let child = git
        // A repository may name programs: one that watches its files, and one that connects to
        // where a partial clone gets a missing file from. Older versions of Git know only the
        // second variable.
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("GIT_ALLOW_PROTOCOL", "none")
        .args([
            "-c",
            "core.fsmonitor=false",
            "check-ignore",
            "-z",
            "--stdin",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return Vec::new();
    };
    started(&child);
    let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Vec::new();
    };
    std::thread::spawn(move || {
        let _ = stdin.write_all(&names);
    });
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut found = Vec::new();
        let _ = stdout.read_to_end(&mut found);
        let _ = tx.send(found);
    });
    let found = rx.recv_timeout(LIMIT);
    if found.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    found.unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_repository_cannot_run_a_program() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let git = |args: &[&str]| {
            let output = Command::new("git").current_dir(root).args(args).output();
            let output = output.unwrap();
            assert!(output.status.success(), "{args:?} {output:?}");
            String::from_utf8(output.stdout).unwrap().trim().to_owned()
        };
        // Git downloads a missing `.gitignore` of a partial clone when it needs it.
        git(&["init", "--quiet"]);
        std::fs::write(root.join(".gitignore"), "target\n").unwrap();
        git(&["add", ".gitignore"]);
        git(&["update-index", "--skip-worktree", ".gitignore"]);
        let blob = git(&["rev-parse", ":.gitignore"]);
        let (folder, name) = blob.split_at(2);
        let object = root.join(".git/objects").join(folder).join(name);
        // Git writes objects read-only, which Windows does not delete.
        std::fs::rename(object, root.join("moved")).unwrap();
        std::fs::remove_file(root.join(".gitignore")).unwrap();
        for (key, value) in [
            ("core.repositoryformatversion", "1"),
            ("extensions.partialclone", "origin"),
            ("remote.origin.url", "ssh://host.invalid/a"),
            ("remote.origin.promisor", "true"),
            ("core.sshCommand", "echo ran > ran; false"),
        ] {
            git(&["config", key, value]);
        }
        let names = b"./target\0".to_vec();
        ignored(Command::new("git").current_dir(root), names, |_| {});
        let ran = [root, Path::new(".git")]
            .iter()
            .any(|p| root.join(p).join("ran").exists());
        assert!(!ran);
    }
}
