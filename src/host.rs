//! Where shells run. On Windows a local shell runs in a WSL distribution or on Windows itself.
//! On macOS it runs on this machine. On both, a window can also have terminals on SSH servers.
use std::io::{self, Read};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Weak, mpsc};
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
mod local;
mod server;
#[cfg(all(test, windows))]
pub(crate) fn remember_mac(host: &str) {
    server::tests::remember_mac(host);
}
pub mod ssh;
pub mod windows;
#[cfg(windows)]
mod wsl;

#[cfg(target_os = "macos")]
pub use local::{LOCAL, default_host, shell};
#[cfg(target_os = "macos")]
pub(crate) use local::{check_command_size, list_directory, time_limit};
pub use server::check_session;
pub use server::start_helper;
pub(crate) use server::{helper_path, run_helper, ssh_helper_path};
#[cfg(windows)]
pub(crate) use wsl::{check_command_size, list_directory, time_limit};
#[cfg(windows)]
pub use wsl::{default_host, shell};

/// One regular file read from the host, at most the given number of bytes.
pub enum FileRead {
    Data(Vec<u8>),
    /// A directory, device, FIFO or other file that is not regular.
    NotFile,
    TooLarge,
    Unavailable,
}

/// The host that tests run their shells on.
#[cfg(all(test, windows))]
pub(crate) const TEST_HOST: &str = "Ubuntu_26";
#[cfg(all(test, target_os = "macos"))]
pub(crate) const TEST_HOST: &str = LOCAL;

/// How to start an interactive shell. Append the command to run to `args`.
pub struct Shell {
    pub program: &'static str,
    pub args: Vec<String>,
    /// The working directory, when `args` does not choose one.
    pub directory: Option<PathBuf>,
    pub env: Vec<(String, String)>,
}

/// A background command on the host. `None` when the host cannot run one. Over SSH there is no
/// local process to run one, so `run_helper` takes its place. Windows has none of the tools
/// that these commands use.
pub fn command(host: &str, directory: &str) -> Option<Command> {
    if ssh::alias(host).is_some() || host == windows::NAME {
        return None;
    }
    #[cfg(windows)]
    return wsl::command(host, directory);
    #[cfg(target_os = "macos")]
    return local::command(host, directory);
}

/// Read the regular file at `path` if it has at most `limit` bytes.
pub fn read_file(query: &Query, host: &str, path: &str, limit: usize) -> FileRead {
    if host == windows::NAME {
        return windows::read_file(path, limit);
    }
    #[cfg(target_os = "macos")]
    if ssh::alias(host).is_none() {
        return local::read_file(path, limit);
    }
    server::read_file(query, host, path, limit)
}

/// The absolute path to start in: `remembered` if that directory still exists,
/// else the user's home. `None` when the host cannot run a shell.
pub fn start_directory(host: &str, remembered: Option<&str>) -> Option<String> {
    if ssh::alias(host).is_some() {
        return ssh::start_directory(host, remembered);
    }
    if host == windows::NAME {
        return windows::start_directory(remembered);
    }
    let output = query(
        command(host, "~")?
            .args(["sh", "-c", "cd -- \"$1\" 2>/dev/null; pwd", "sh"])
            .arg(remembered.unwrap_or(".")),
    )?;
    let path = String::from_utf8(output).ok()?;
    let path = path.trim_end_matches('\n');
    path.starts_with('/').then(|| path.to_owned())
}

/// A non-interactive query on the host. Only the child created here is stopped on
/// timeout or when the requesting UI task drops its owner.
#[derive(Default)]
pub struct Query {
    owner: Option<Weak<()>>,
}

impl Query {
    pub fn cancellable() -> (Arc<()>, Self) {
        let owner = Arc::new(());
        let query = Self {
            owner: Some(Arc::downgrade(&owner)),
        };
        (owner, query)
    }

    fn check(&self, deadline: Instant) -> io::Result<()> {
        if self.owner.as_ref().is_some_and(|o| o.strong_count() == 0) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }

    pub fn run(&self, cmd: &mut Command) -> io::Result<Output> {
        self.run_for(cmd, Duration::from_secs(30))
    }

    pub(crate) fn run_for(&self, cmd: &mut Command, timeout: Duration) -> io::Result<Output> {
        let deadline = Instant::now() + timeout;
        self.check(deadline)?;
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // Drain concurrently, including large listings. A descendant might
        // inherit the pipe, so waiting for EOF must obey the same deadline.
        let mut stdout = child.stdout.take().expect("piped stdout");
        let (tx, rx) = mpsc::channel();
        let result = (|| {
            std::thread::Builder::new().spawn(move || {
                let mut bytes = Vec::new();
                let _ = tx.send(stdout.read_to_end(&mut bytes).map(|_| bytes));
            })?;
            let stdout = loop {
                self.check(deadline)?;
                let wait = deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(10));
                match rx.recv_timeout(wait) {
                    Ok(output) => break output?,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(error) => return Err(io::Error::other(error)),
                }
            };
            loop {
                self.check(deadline)?;
                if let Some(status) = child.try_wait()? {
                    return Ok(Output {
                        status,
                        stdout,
                        stderr: Vec::new(),
                    });
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
}

pub(crate) fn query(cmd: &mut Command) -> Option<Vec<u8>> {
    let output = Query::default().run(cmd).ok()?;
    output.status.success().then_some(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::{Query, command, default_host, start_directory};

    #[test]
    fn cancelled_query_does_not_spawn() {
        let (owner, query) = Query::cancellable();
        drop(owner);
        let result = query.run(&mut std::process::Command::new("invalid-n2n-query"));
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
    }

    #[test]
    #[ignore = "requires the shell host"]
    fn query_cancellation_and_nonzero_status_are_distinct() {
        let host = default_host().unwrap();
        let mut command_line = command(&host, "~").unwrap();
        let output = Query::default()
            .run(command_line.args(["/bin/sh", "-c", "printf ok; exit 17"]))
            .unwrap();
        assert_eq!(output.status.code(), Some(17));
        assert_eq!(output.stdout, b"ok");

        let (owner, query) = Query::cancellable();
        let mut command_line = command(&host, "~").unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(owner);
        });
        let result = query.run(command_line.args(["/bin/sleep", "3"]));
        release.join().unwrap();
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
        assert!(start_directory(&host, None).is_some());
    }

    #[test]
    #[ignore = "requires the shell host"]
    fn query_times_out_without_stopping_the_host() {
        use std::time::{Duration, Instant};
        let host = default_host().unwrap();
        let mut command_line = command(&host, "~").unwrap();
        let start = Instant::now();
        let output = Query::default().run_for(
            command_line.args(["/bin/sleep", "3"]),
            Duration::from_millis(250),
        );
        assert_eq!(output.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!((Duration::from_millis(250)..Duration::from_secs(2)).contains(&start.elapsed()));
        assert!(start_directory(&host, None).is_some());
    }

    #[test]
    #[ignore = "requires the shell host"]
    fn start_directory_falls_back_to_home() {
        let host = default_host().expect("the host can run a shell");
        let home = start_directory(&host, None).expect("home resolves");
        assert!(home.starts_with('/') && home != "/");
        assert_eq!(
            start_directory(&host, Some("/tmp")).as_deref(),
            Some("/tmp")
        );
        assert_eq!(
            start_directory(&host, Some("/nonexistent-n2n-dir")).as_deref(),
            Some(home.as_str())
        );
    }
}
