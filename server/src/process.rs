//! Whether an AI client is alone in its terminal.
use n2n_protocol::APP_ID;
use n2n_server::proc;

fn launcher(args: &[Vec<u8>], client: &str) -> bool {
    let mut args = args.iter().map(Vec::as_slice);
    if !args.any(|arg| arg == APP_ID.as_bytes()) {
        return false;
    }
    let mut mode = args.next();
    if mode == Some(b"--return-to-shell") {
        // An in-place restart also carries the directory of the parked shell.
        args.next();
        mode = args.next();
    }
    matches!(mode, Some(b"--agent" | b"--restore-agent")) && args.next() == Some(client.as_bytes())
}

/// Whether the process with this name runs `client`.
fn runs(pid: i64, name: &[u8], client: &str) -> bool {
    if name == client.as_bytes() {
        return true;
    }
    // macOS names a process after the file that a link leads to, such as the version of Claude
    // Code. The link itself is only in the arguments.
    cfg!(target_os = "macos")
        && proc::args(pid)
            .and_then(|args| args.into_iter().next())
            .is_some_and(|arg| arg.rsplit(|b| *b == b'/').next() == Some(client.as_bytes()))
}

/// Whether the ZoneTerm launcher `shell` of `client` has the client as its idle foreground
/// process. Fail closed even for tool servers: a live subprocess may own a task.
pub fn alone(shell: u32, client: &str) -> bool {
    let shell = i64::from(shell);
    (|| {
        // Only a ZoneTerm launcher can own a hibernation candidate.
        if !launcher(&proc::args(shell)?, client) {
            return Some(false);
        }
        let root = proc::stat(shell)?;
        let pid = root.active;
        // Without a terminal, Linux reports device 0 and macOS -1.
        if root.tty == 0 || root.tty == i64::from(u32::MAX) || pid <= 1 || shell == pid {
            return Some(false);
        }
        let foreground = proc::stat(pid)?;
        if (foreground.tty, foreground.active, foreground.group) != (root.tty, pid, pid)
            || !runs(pid, &foreground.name, client)
        {
            return Some(false);
        }
        let parent = foreground.parent;
        if parent != shell && proc::stat(parent)?.parent != shell {
            return Some(false);
        }
        if !proc::children(pid)?.is_empty() {
            return Some(false);
        }
        Some(proc::stat(shell)?.active == pid)
    })()
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;

    #[test]
    fn recognizes_direct_and_in_place_launchers_only_for_the_requested_client() {
        let args = |line: &str| -> Vec<Vec<u8>> {
            line.split(' ').map(|arg| arg.as_bytes().to_vec()).collect()
        };
        let direct = args(&format!("/bin/sh -c bridge {APP_ID} --agent codex"));
        let overlay = args(&format!(
            "/bin/sh -c bridge {APP_ID} --return-to-shell /a --restore-agent codex"
        ));
        for args in [direct, overlay] {
            assert!(launcher(&args, "codex"));
            assert!(!launcher(&args, "claude"));
        }
        assert!(!launcher(&args("/bin/sh -c bridge --agent codex"), "codex"));
        assert!(!launcher(
            &args(&format!("{APP_ID} --return-to-shell --agent codex")),
            "codex"
        ));
    }

    /// A launcher in a terminal of its own.
    struct Launcher {
        shell: Child,
    }

    impl Launcher {
        fn start(script: &str, client: &str, arguments: &[&str]) -> Self {
            let (mut master, mut slave) = (-1, -1);
            let none = std::ptr::null_mut();
            // SAFETY: both descriptors are written, and then owned once.
            let (master, slave) = unsafe {
                assert_eq!(
                    libc::openpty(&mut master, &mut slave, none, none.cast(), none.cast()),
                    0
                );
                (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave))
            };
            let mut command = Command::new("/bin/bash");
            command
                .args(["-c", script, APP_ID, "--agent", client])
                .args(arguments)
                .stdin(Stdio::from(slave.try_clone().unwrap()))
                .stdout(Stdio::from(slave.try_clone().unwrap()))
                .stderr(Stdio::from(slave));
            let fd = master.as_raw_fd();
            // SAFETY: only system calls that are safe after a fork.
            unsafe {
                command.pre_exec(move || {
                    libc::close(fd);
                    libc::setsid();
                    match libc::ioctl(0, libc::TIOCSCTTY as _, 0) {
                        0 => Ok(()),
                        _ => Err(std::io::Error::last_os_error()),
                    }
                });
            }
            let shell = command.spawn().unwrap();
            // The command holds the terminal too, and would keep the reader from ending.
            drop(command);
            // On macOS a process that ends waits until its terminal has been read.
            std::thread::spawn(move || {
                std::io::copy(&mut std::fs::File::from(master), &mut std::io::sink())
            });
            Self { shell }
        }

        fn foreground(&self) -> i64 {
            proc::stat(self.shell.id().into()).map_or(0, |stat| stat.active)
        }

        fn alone(&self, client: &str) -> bool {
            alone(self.shell.id(), client)
        }
    }

    impl Drop for Launcher {
        fn drop(&mut self) {
            let group = self.foreground();
            if group > 1 {
                // SAFETY: no pointers.
                unsafe { libc::kill(-group as i32, libc::SIGKILL) };
            }
            let _ = self.shell.kill();
            let _ = self.shell.wait();
        }
    }

    fn within_seconds(mut done: impl FnMut() -> bool) -> bool {
        (0..1000).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            done()
        })
    }

    #[test]
    fn a_client_is_alone_without_a_child_process() {
        let dir = tempfile::tempdir().unwrap();
        // As with Claude Code, the client is a link to a file with another name.
        let client = dir.path().join("codex");
        std::os::unix::fs::symlink("/bin/bash", &client).unwrap();
        let client = client.to_str().unwrap();
        // The client is a job of the launcher, or of a login shell that the launcher runs.
        for script in [
            r#"set -m; "$3" -c "$4"; :"#,
            r#"/bin/bash -c 'set -m; "$1" -c "$2"; :' login "$3" "$4"; :"#,
        ] {
            let launcher =
                Launcher::start(script, "codex", &[client, "/bin/sleep 60; read -r _; :"]);
            let shell = i64::from(launcher.shell.id());
            let mut tool = 0;
            assert!(within_seconds(|| {
                let pid = launcher.foreground();
                let children = proc::children(pid).unwrap_or_default();
                tool = children.first().copied().unwrap_or_default();
                pid > 1
                    && pid != shell
                    && proc::stat(tool).is_some_and(|stat| stat.name == b"sleep")
            }));
            assert!(!launcher.alone("codex"), "a tool runs");
            // SAFETY: no pointers.
            unsafe { libc::kill(tool as i32, libc::SIGKILL) };
            assert!(within_seconds(|| launcher.alone("codex")));
            assert!(!launcher.alone("claude"));
        }
        // Another program in the foreground.
        let launcher = Launcher::start(r#"set -m; "$3" 60; :"#, "codex", &["/bin/sleep"]);
        assert!(within_seconds(|| {
            proc::stat(launcher.foreground()).is_some_and(|stat| stat.name == b"sleep")
        }));
        assert!(!launcher.alone("codex"));
        // This test is no launcher.
        assert!(!alone(std::process::id(), "codex"));
    }
}
