//! Commands that ZoneTerm needs from a shell's system tools and macOS lacks: a GNU `timeout` and a
//! `find -printf` listing.
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::time::Duration;

/// Like GNU timeout: run `command` in a new process group and kill the whole group after
/// `seconds`, so a descendant cannot hold the output pipe open. Keep the exit status.
pub fn time_limit(seconds: &str, command: &[String]) -> i32 {
    let (Ok(seconds), [program, args @ ..]) = (seconds.parse(), command) else {
        return 125;
    };
    // The group is this process and everything it starts.
    unsafe { libc::setpgid(0, 0) };
    let Ok(mut child) = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .spawn()
    else {
        return 127;
    };
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(seconds));
        unsafe { libc::kill(-libc::getpid(), libc::SIGKILL) };
    });
    // Keep the deadline alive until the last writer closes stdout, even if the
    // login shell exits first. Drain before waiting so large output cannot block it.
    let mut pipe = child.stdout.take().expect("piped stdout");
    let mut out = std::io::stdout().lock();
    let copied = std::io::copy(&mut pipe, &mut out).and_then(|_| out.flush());
    drop(pipe);
    match child.wait() {
        Ok(_) if copied.is_err() => 125,
        Ok(status) => status
            .code()
            .unwrap_or_else(|| 128 + status.signal().unwrap_or(0)),
        Err(_) => 125,
    }
}

/// List `directory`, which ends in a slash, as NUL-terminated records: `d` and the name for a
/// folder or a link to one, and `f` and the name for anything else when `files`. An empty record
/// follows, then `./` and the name for each entry that Git ignores, and `.` if it ignores the
/// folder itself.
pub fn list_directory(directory: &str, files: bool, out: &mut impl Write) -> i32 {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return 1;
    };
    let mut names = b".\0".to_vec();
    for entry in entries.flatten() {
        let name = entry.file_name();
        // Follow a link, like -xtype d in GNU find.
        let folder = entry.path().is_dir();
        if folder || files {
            let tag: &[u8] = if folder { b"d" } else { b"f" };
            if out
                .write_all(&[tag, name.as_bytes(), b"\0"].concat())
                .is_err()
            {
                return 1;
            }
            names.extend([b"./", name.as_bytes(), b"\0"].concat());
        }
    }
    // Without the developer tools, the git of a Mac offers to install them.
    let git = !cfg!(target_os = "macos")
        || Command::new("/usr/bin/xcode-select")
            .arg("-p")
            .output()
            .is_ok_and(|found| found.status.success());
    let ignored = if git {
        n2n_protocol::ignored::ignored(Command::new("git").current_dir(directory), names, |_| {})
    } else {
        Vec::new()
    };
    let written = out.write_all(b"\0").and_then(|()| out.write_all(&ignored));
    i32::from(written.and_then(|()| out.flush()).is_err())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn limits_time_like_gnu_timeout() {
        // The command moves its own process into a new group and kills that group, so run it
        // in a child process: this harness, with the arguments in the environment.
        if let Some(args) = std::env::var_os("N2N_TIME_LIMIT") {
            let args: Vec<_> = args
                .to_str()
                .unwrap()
                .split('\n')
                .map(String::from)
                .collect();
            std::process::exit(time_limit(&args[0], &args[1..]));
        }
        let run = |args: &[&str]| {
            let start = Instant::now();
            let output = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "tools::tests::limits_time_like_gnu_timeout"])
                .env("N2N_TIME_LIMIT", args.join("\n"))
                .output()
                .unwrap();
            (output, start.elapsed())
        };
        let status = |args: &[&str]| run(args).0.status.code();
        assert_eq!(status(&["5", "/bin/sh", "-c", "exit 3"]), Some(3));
        assert_eq!(
            status(&["5", "/bin/sh", "-c", "kill -TERM $$"]),
            Some(128 + libc::SIGTERM)
        );
        assert_eq!(status(&["5", "/nonexistent"]), Some(127));
        assert_eq!(status(&["x", "/bin/sh", "-c", "true"]), Some(125));
        assert_eq!(status(&["5"]), Some(125));
        let (output, elapsed) = run(&["1", "/bin/sh", "-c", "sleep 30 & sleep 30; echo late"]);
        // The pipe closes only once the background sleep is gone too.
        assert!(elapsed < Duration::from_secs(10));
        assert_eq!(output.status.signal(), Some(libc::SIGKILL));
        assert!(!String::from_utf8_lossy(&output.stdout).contains("late"));
        // A login script can finish while a descendant still holds stdout.
        let (output, elapsed) = run(&["1", "/bin/sh", "-c", "sleep 4 & exit 0"]);
        assert!(elapsed < Duration::from_secs(3), "{elapsed:?}");
        assert_eq!(output.status.signal(), Some(libc::SIGKILL));
    }

    #[test]
    fn lists_folders_links_and_files() {
        let temporary = tempfile::tempdir().unwrap();
        let dir = temporary.path();
        std::fs::create_dir(dir.join("sub dir")).unwrap();
        std::fs::write(dir.join("it's 图\n.txt"), "").unwrap();
        std::os::unix::fs::symlink(dir.join("sub dir"), dir.join("link")).unwrap();
        std::os::unix::fs::symlink(dir.join("missing"), dir.join("broken")).unwrap();
        let path = format!("{}/", dir.display());
        let list = |files| {
            let mut out = Vec::new();
            let status = list_directory(&path, files, &mut out);
            let mut records: Vec<_> = out.split(|&b| b == 0).map(<[u8]>::to_vec).collect();
            records.sort();
            (status, records)
        };
        let all = list(true);
        let folders = list(false);
        let missing = list_directory(&format!("{path}none/"), true, &mut Vec::new());
        let records = |names: &[&str]| names.iter().map(|n| n.as_bytes().to_vec()).collect();
        assert_eq!(
            all,
            (
                0,
                records(&["", "", "dlink", "dsub dir", "fbroken", "fit's 图\n.txt"])
            )
        );
        assert_eq!(folders, (0, records(&["", "", "dlink", "dsub dir"])));
        assert_eq!(missing, 1);
    }
}
