//! Where shells run. On Windows a local shell runs in a WSL distribution or on Windows itself.
//! On macOS and Linux it runs on this machine. On each, a window can also have terminals on SSH servers.
use n2n_protocol::frames;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Weak, mpsc};
use std::time::{Duration, Instant};

mod files;
#[cfg(not(windows))]
mod local;
mod name;
mod server;
pub mod usage;
#[cfg(all(test, windows))]
pub(crate) fn remember_mac(alias: &str) {
    server::tests::remember_mac(alias);
}
pub mod ssh;
pub mod windows;
#[cfg(windows)]
mod wsl;

pub use files::{dropped_files, file_reference};
#[cfg(not(windows))]
pub(crate) use local::check_command_size;
#[cfg(not(windows))]
pub use local::default_host;
#[cfg(not(windows))]
use local::{list_directory, time_limit};
pub use name::{Host, LOCAL};
#[cfg(all(test, windows))]
pub(crate) use server::run_helper;
pub use server::start_helper;
pub(crate) use server::{helper_path, ssh_helper_path};
#[cfg(windows)]
pub(crate) use wsl::check_command_size;
#[cfg(windows)]
pub use wsl::default_host;
#[cfg(windows)]
use wsl::{list_directory, time_limit};

/// One regular file read from the host, at most the given number of bytes.
pub enum FileRead {
    Data(Vec<u8>),
    /// A directory, device, FIFO or other file that is not regular.
    NotFile,
    TooLarge,
    Unavailable,
}

/// How a write of one file ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileWritten {
    Done,
    /// The file has other content than expected, or is gone. Nothing was written.
    Changed,
    /// The user may not write the file.
    Denied,
    /// The host did not answer, or could not write the file.
    Failed,
}

impl FileWritten {
    fn from_status(status: u8) -> Self {
        match status {
            frames::DATA => Self::Done,
            frames::CHANGED => Self::Changed,
            frames::DENIED => Self::Denied,
            _ => Self::Failed,
        }
    }
}

/// The host that tests run their shells on.
#[cfg(test)]
pub(crate) fn test_host() -> Host {
    if cfg!(windows) {
        Host::Wsl("Ubuntu_26".into())
    } else {
        Host::Local
    }
}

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
pub fn command(host: &Host, directory: &str) -> Option<Command> {
    match host {
        #[cfg(windows)]
        Host::Wsl(distro) => wsl::command(distro, directory),
        #[cfg(not(windows))]
        Host::Local => local::command(directory),
        _ => None,
    }
}

/// The shell of a WSL distribution, or of this Mac or Linux system. The other hosts start theirs
/// in their own ways.
pub(crate) fn shell(host: &Host, directory: &str) -> io::Result<Shell> {
    match host {
        #[cfg(windows)]
        Host::Wsl(distro) => Ok(wsl::shell(distro, directory)),
        #[cfg(not(windows))]
        Host::Local => Ok(local::shell(directory)),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// List `directory`, which ends in a slash, as NUL-terminated records: `d` and the name for
/// a folder or a link to one, and `f` and the name for anything else when `include_files`. An
/// empty record follows, then `./` and the name for each entry that Git ignores, and `.` if it
/// ignores the folder itself. `None` when the folder cannot be read.
pub(crate) fn directory_records(
    query: &Query,
    host: &Host,
    directory: &str,
    include_files: bool,
) -> io::Result<Option<Vec<u8>>> {
    match host {
        Host::Ssh(_) => {
            let files = if include_files { "1" } else { "" };
            let args = ["list-directory", directory, files];
            server::run_helper(query, host, &args, Duration::from_secs(30))
        }
        #[cfg(windows)]
        Host::Windows => windows::list_directory(directory, include_files).map(Some),
        _ => {
            let mut command = command(host, "/").ok_or(io::ErrorKind::InvalidInput)?;
            let output = query.run(list_directory(&mut command, directory, include_files))?;
            Ok(output.status.success().then_some(output.stdout))
        }
    }
}

/// How long a command may run on the host.
pub(crate) struct Limit<'a> {
    /// The seconds until the host stops it.
    pub seconds: &'a str,
    /// The seconds after that until the host kills it.
    pub grace: &'a str,
    /// How long to wait for its output.
    pub wait: Duration,
}

/// The output of `args` in the user's home, or `None` when they fail. With `detached`, a vendor
/// script must not find a terminal to ask in.
pub(crate) fn run_limited(
    host: &Host,
    limit: &Limit,
    detached: bool,
    args: &[&str],
) -> Option<Vec<u8>> {
    let query = Query::default();
    if host.is_ssh() {
        let args = [&["time-limit", limit.seconds], args].concat();
        return server::run_helper(&query, host, &args, limit.wait).ok()?;
    }
    let mut command = command(host, "~")?;
    if cfg!(windows) && detached {
        command.args(["/usr/bin/setsid", "--wait"]);
    }
    time_limit(&mut command, &["-k", limit.grace, limit.seconds]).args(args);
    let output = query.run_for(&mut command, limit.wait).ok()?;
    output.status.success().then_some(output.stdout)
}

/// Read the regular file at `path` if it has at most `limit` bytes.
pub fn read_file(query: &Query, host: &Host, path: &str, limit: usize) -> FileRead {
    match host {
        Host::Windows => windows::read_file(path, limit),
        #[cfg(not(windows))]
        Host::Local => local::read_file(path, limit),
        _ => server::read_file(query, host, path, limit),
    }
}

/// Replace the content of the regular file at `path` in place. With `expected`, only if the file
/// still has that content. Without it, whatever the file has, and also if it is gone.
pub fn write_file(
    query: &Query,
    host: &Host,
    path: &str,
    expected: Option<&[u8]>,
    data: &[u8],
) -> FileWritten {
    let expected = expected.map(n2n_protocol::files::digest);
    let here = |path: &Path| {
        FileWritten::from_status(n2n_protocol::files::write(path, expected.as_ref(), data))
    };
    match host {
        Host::Windows => windows::file(path).map_or(FileWritten::Failed, |path| here(&path)),
        #[cfg(not(windows))]
        Host::Local => here(Path::new(path)),
        _ => server::write_file(query, host, path, expected, data),
    }
}

/// The absolute path to start in: `remembered` if that directory still exists,
/// else the user's home. `None` when the host cannot run a shell.
pub fn start_directory(host: &Host, remembered: Option<&str>) -> Option<String> {
    match host {
        Host::Ssh(alias) => return ssh::start_directory(alias, remembered),
        Host::Windows => return windows::start_directory(remembered),
        _ => {}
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

/// Whether `client` can resume session `id` in `cwd` on the host. See `server::check_session` for
/// a `launcher` and for errors.
pub fn check_session(
    query: &Query,
    host: &Host,
    client: &str,
    id: &str,
    cwd: &str,
    store_env: &[&str],
    launcher: Option<u32>,
) -> io::Result<bool> {
    #[cfg(windows)]
    if *host == Host::Windows {
        // Nothing tells there whether a client is alone in its terminal.
        return if launcher.is_some() {
            Ok(false)
        } else {
            windows::clients::check_session(query, client, id, cwd, store_env)
        };
    }
    server::check_session(query, host, client, id, cwd, store_env, launcher)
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
