//! n2n-server on each host: inside each WSL distribution, or on this Mac. N2N embeds the
//! binary for the host, installs it in `~/.n2n-server/<id>` on first use and runs one per host
//! while requests come. Launch shells run the installed copy for their helper commands, so
//! they need no tools from the host and keep working when N2N itself is moved. In WSL the
//! server also reads the distribution's files with Linux calls.
// N2N treats statuses it does not name, such as UNAVAILABLE, as unavailable, and only the
// server decodes requests.
#[allow(dead_code)]
#[path = "../../server/src/protocol.rs"]
mod protocol;

#[cfg(windows)]
use super::FileRead;
use super::Query;
use protocol::*;
use std::collections::HashMap;
use std::io::{self, Write};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

const BINARY: &[u8] = include_bytes!(env!("N2N_SERVER"));
const ID: &str = env!("N2N_SERVER_ID");

// Check and run the binary in one shell, so an install of another build cannot remove it in
// between. A running server keeps its file open.
const LAUNCH: &str = r#"server="$HOME/.n2n-server/$1/n2n-server"
[ -x "$server" ] || exit 3
exec "$server""#;
const NOT_INSTALLED: i32 = 3;

// Replace the binary atomically and remove the copies of other builds that no process runs:
// a running server belongs to an N2N that still offers it to its shells. The temporary name is
// per process, so two N2N windows installing at once cannot write the same file.
const INSTALL: &str = r#"
set -e
root="$HOME/.n2n-server"
dir="$root/$1"
mkdir -p "$dir"
cat > "$dir/n2n-server.$$"
chmod 755 "$dir/n2n-server.$$"
mv -f "$dir/n2n-server.$$" "$dir/n2n-server"
for old in "$root"/*; do
    [ "$old" = "$dir" ] && continue
    running "$old/n2n-server" && continue
    rm -rf "$old"
done
"#;

/// Whether a process runs the executable at `$1`.
#[cfg(windows)]
const RUNNING: &str = r#"
running() {
    for exe in /proc/[0-9]*/exe; do
        [ "$(readlink "$exe" 2>/dev/null)" = "$1" ] && return 0
    done
    return 1
}
"#;
/// Whether a process runs the executable at `$1`. Every caller starts it by its full path,
/// which `ps` shows.
#[cfg(target_os = "macos")]
const RUNNING: &str = r#"
running() {
    ps -axo comm= | grep -Fqx -- "$1"
}
"#;

type Reply = (u8, Vec<u8>);
/// Requests awaiting their reply. `None` once the server has exited.
type Pending = Arc<Mutex<Option<HashMap<u32, mpsc::Sender<Reply>>>>>;
/// The server of one distribution. Starting it locks only that distribution.
type Slot = Arc<Mutex<Option<Arc<Server>>>>;

static SERVERS: LazyLock<Mutex<HashMap<String, Slot>>> = LazyLock::new(Default::default);

/// A server with no request for this long stops, so it does not keep the distribution running.
/// Launch shells run the installed binary themselves.
const IDLE: Duration = Duration::from_secs(60);

struct Server {
    /// Closing the input stops the server.
    input: Mutex<Option<ChildStdin>>,
    pending: Pending,
    next: AtomicU32,
    child: Mutex<Child>,
    used: Mutex<Instant>,
}

impl Server {
    fn get(host: &str, query: &Query, deadline: Instant) -> io::Result<Arc<Self>> {
        let slot = slot_of(host);
        let mut slot = slot.lock().unwrap();
        if let Some(server) = slot.as_ref()
            && server.pending.lock().unwrap().is_some()
        {
            return Ok(server.clone());
        }
        *slot = None;
        let server = match Self::launch(host, query, deadline)? {
            Some(server) => server,
            None => {
                install(host, query, deadline)?;
                Self::launch(host, query, deadline)?
                    .ok_or_else(|| io::Error::other("n2n-server missing after install"))?
            }
        };
        let server = Arc::new(server);
        *slot = Some(server.clone());
        let (weak, slot) = (Arc::downgrade(&server), slot_of(host));
        std::thread::Builder::new()
            .name("n2n-server idle".into())
            .spawn(move || Self::stop_when_idle(&weak, &slot))?;
        Ok(server)
    }

    /// Remove the server from its slot once it has exited or been idle for `IDLE`. Dropping
    /// the last reference closes its input.
    fn stop_when_idle(server: &Weak<Self>, slot: &Slot) {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let Some(server) = server.upgrade() else {
                return;
            };
            let mut slot = slot.lock().unwrap();
            if !slot.as_ref().is_some_and(|s| Arc::ptr_eq(s, &server)) {
                return;
            }
            let done = server
                .pending
                .lock()
                .unwrap()
                .as_ref()
                .is_none_or(|pending| {
                    pending.is_empty() && server.used.lock().unwrap().elapsed() >= IDLE
                });
            if done {
                *slot = None;
                return;
            }
        }
    }

    /// The running server, or `None` if this build is not installed.
    fn launch(host: &str, query: &Query, deadline: Instant) -> io::Result<Option<Self>> {
        query.check(deadline)?;
        let mut child = super::command(host, "/")
            .ok_or(io::ErrorKind::InvalidInput)?
            .args(["/bin/sh", "-c", LAUNCH, "sh", ID])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().expect("piped stdin");
        let mut output = child.stdout.take().expect("piped stdout");
        let pending: Pending = Arc::new(Mutex::new(Some(HashMap::new())));
        let replies = pending.clone();
        let (started, ready) = mpsc::channel();
        let started = std::thread::Builder::new()
            .name("n2n-server".into())
            .spawn(move || {
                if !matches!(read_frame(&mut output), Ok(Some((0, DATA, _)))) {
                    return;
                }
                let _ = started.send(());
                while let Ok(Some((id, status, data))) = read_frame(&mut output) {
                    let waiter = replies.lock().unwrap().as_mut().and_then(|p| p.remove(&id));
                    if let Some(waiter) = waiter {
                        let _ = waiter.send((status, data));
                    }
                }
                // Dropping the waiters fails their requests. The next request restarts it.
                replies.lock().unwrap().take();
            })
            .and_then(|_| wait(query, deadline, &ready));
        match started {
            Ok(Some(())) => Ok(Some(Self {
                input: Mutex::new(Some(input)),
                pending,
                next: AtomicU32::new(1),
                child: Mutex::new(child),
                used: Mutex::new(Instant::now()),
            })),
            Ok(None) => match child.wait()?.code() {
                Some(NOT_INSTALLED) => Ok(None),
                _ => Err(io::Error::other("n2n-server failed to start")),
            },
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }

    fn call(
        &self,
        query: &Query,
        deadline: Instant,
        operation: u8,
        payload: &[u8],
    ) -> io::Result<Reply> {
        *self.used.lock().unwrap() = Instant::now();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        self.pending
            .lock()
            .unwrap()
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .insert(id, sender);
        let result = self
            .input
            .lock()
            .unwrap()
            .as_mut()
            .ok_or_else(|| io::ErrorKind::BrokenPipe.into())
            .and_then(|input| write_frame(input, id, operation, payload))
            .and_then(|()| wait(query, deadline, &receiver))
            .and_then(|reply| reply.ok_or_else(|| io::ErrorKind::BrokenPipe.into()));
        match &result {
            // A server that misses the deadline is stuck. The next request starts another.
            Err(error) if error.kind() == io::ErrorKind::TimedOut => self.stop(),
            Err(_) => {
                if let Some(pending) = self.pending.lock().unwrap().as_mut() {
                    pending.remove(&id);
                }
            }
            Ok(_) => {}
        }
        *self.used.lock().unwrap() = Instant::now();
        result
    }

    fn stop(&self) {
        self.pending.lock().unwrap().take();
        let _ = self.child.lock().unwrap().kill();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // A server that is still running exits at the end of its input, and its wsl.exe
        // with it.
        self.input.get_mut().unwrap().take();
        let child = self.child.get_mut().unwrap();
        let _ = child.wait();
    }
}

/// The slot of the server of one distribution.
fn slot_of(host: &str) -> Slot {
    SERVERS
        .lock()
        .unwrap()
        .entry(host.to_owned())
        .or_default()
        .clone()
}

/// The next value, or `None` once the sender is gone. Fails when the query is cancelled or
/// misses the deadline.
fn wait<T>(
    query: &Query,
    deadline: Instant,
    receiver: &mpsc::Receiver<T>,
) -> io::Result<Option<T>> {
    loop {
        query.check(deadline)?;
        match receiver.recv_timeout(Duration::from_millis(10)) {
            Ok(value) => return Ok(Some(value)),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(None),
        }
    }
}

fn install(host: &str, query: &Query, deadline: Instant) -> io::Result<()> {
    query.check(deadline)?;
    let mut child = super::command(host, "/")
        .ok_or(io::ErrorKind::InvalidInput)?
        .args(["/bin/sh", "-c", &[RUNNING, INSTALL].concat(), "sh", ID])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().expect("piped stdin");
    let (sender, written) = mpsc::channel();
    let result = std::thread::Builder::new()
        .spawn(move || {
            // Dropping the input afterwards ends the binary.
            let _ = sender.send(input.write_all(BINARY));
        })
        .and_then(|_| wait(query, deadline, &written))
        .and_then(|written| written.unwrap_or_else(|| Err(io::ErrorKind::BrokenPipe.into())))
        .and_then(|()| {
            loop {
                query.check(deadline)?;
                if let Some(status) = child.try_wait()? {
                    return if status.success() {
                        Ok(())
                    } else {
                        Err(io::Error::other("failed to install n2n-server"))
                    };
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        });
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

/// n2n-server on the host, quoted for a launch shell.
pub(crate) fn helper_path() -> String {
    format!(r#""$HOME/.n2n-server/{ID}/n2n-server""#)
}

/// Install and start the server before a launch shell needs its helper commands. A failure
/// leaves those commands unavailable, as their callers allow.
pub(crate) fn start_helper(host: &str) {
    let _ = Server::get(
        host,
        &Query::default(),
        Instant::now() + Duration::from_secs(30),
    );
}

/// Send one request, starting the server if needed. The reply is due within `timeout`.
fn request(
    query: &Query,
    host: &str,
    operation: u8,
    payload: &[u8],
    timeout: Duration,
) -> io::Result<Reply> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let server = Server::get(host, query, deadline)?;
    server.call(
        query,
        deadline.min(Instant::now() + timeout),
        operation,
        payload,
    )
}

/// Read the regular file at `path` in the distribution if it has at most `limit` bytes.
#[cfg(windows)]
pub fn read_file(query: &Query, host: &str, path: &str, limit: usize) -> FileRead {
    let mut payload = (limit as u64).to_le_bytes().to_vec();
    payload.extend_from_slice(path.as_bytes());
    match request(query, host, READ_FILE, &payload, Duration::from_secs(30)) {
        Ok((DATA, data)) => FileRead::Data(data),
        Ok((NOT_FILE, _)) => FileRead::NotFile,
        Ok((TOO_LARGE, _)) => FileRead::TooLarge,
        _ => FileRead::Unavailable,
    }
}

/// Whether `client` can resume session `id` in `cwd` on the host, and with a
/// `launcher`, whether that launcher's foreground process is the idle client. macOS has no
/// `/proc` to find that process, so there a check with a launcher fails without asking the
/// server.
pub fn check_session(
    query: &Query,
    host: &str,
    client: &str,
    id: &str,
    cwd: &str,
    store_env: &[&str],
    launcher: Option<u32>,
) -> bool {
    if cfg!(target_os = "macos") && launcher.is_some() {
        return false;
    }
    let store_env = store_env.join(" ");
    let check = SessionCheck {
        client,
        id,
        cwd,
        store_env: &store_env,
        launcher,
    };
    let Some(payload) = check.encode() else {
        return false;
    };
    matches!(
        request(query, host, CHECK_SESSION, &payload, Duration::from_secs(6)),
        Ok((DATA, reply)) if reply == [1]
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    const HOST: &str = crate::host::TEST_HOST;

    fn shell(script: &str) -> Vec<u8> {
        let output = crate::host::command(HOST, "/")
            .unwrap()
            .args(["/bin/sh", "-c", script, "sh", ID])
            .stderr(Stdio::inherit())
            .output()
            .unwrap();
        assert!(output.status.success(), "{script}");
        output.stdout
    }

    fn read(path: &str) -> FileRead {
        read_file(&Query::default(), HOST, path, 8)
    }

    fn hostname() -> FileRead {
        read_file(&Query::default(), HOST, "/etc/hostname", 64)
    }

    #[test]
    #[ignore = "requires WSL and Ubuntu_26"]
    fn installs_the_server_and_reads_through_it() {
        SERVERS.lock().unwrap().remove(HOST);
        shell(
            r#"rm -rf "$HOME/.n2n-server" /tmp/n2n-server-test && mkdir /tmp/n2n-server-test &&
            cd /tmp/n2n-server-test && printf 'hello\n' > 示例.txt && mkfifo fifo &&
            head -c 9 /dev/zero > large"#,
        );
        assert!(
            matches!(read("/tmp/n2n-server-test/示例.txt"), FileRead::Data(d) if d == b"hello\n")
        );
        shell(r#"[ -x "$HOME/.n2n-server/$1/n2n-server" ]"#);
        assert!(matches!(read("/tmp/n2n-server-test"), FileRead::NotFile));
        assert!(matches!(
            read("/tmp/n2n-server-test/fifo"),
            FileRead::NotFile
        ));
        assert!(matches!(read("/dev/zero"), FileRead::NotFile));
        assert!(matches!(
            read("/tmp/n2n-server-test/large"),
            FileRead::TooLarge
        ));
        assert!(matches!(
            read("/tmp/n2n-server-test/missing"),
            FileRead::Unavailable
        ));
        // A server that exits is started again by the next request.
        shell(r#"kill $(pgrep -x -f "$HOME/.n2n-server/$1/n2n-server")"#);
        let start = Instant::now();
        while !matches!(read("/tmp/n2n-server-test/示例.txt"), FileRead::Data(_)) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "server not restarted"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        shell("rm -rf /tmp/n2n-server-test");
    }

    #[test]
    #[ignore = "requires WSL and Ubuntu_26"]
    fn an_install_keeps_the_running_server_of_another_build() {
        assert!(matches!(hostname(), FileRead::Data(_)));
        // Run a copy as another build's server, then install this build again. The server
        // stops with its wsl.exe, which this test holds.
        shell(
            r#"mkdir -p "$HOME/.n2n-server/other-build" &&
            cp "$HOME/.n2n-server/$1/n2n-server" "$HOME/.n2n-server/other-build/""#,
        );
        let mut other = crate::host::command(HOST, "/")
            .unwrap()
            .args([
                "/bin/sh",
                "-c",
                r#"exec "$HOME/.n2n-server/other-build/n2n-server""#,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = other.stdout.take().unwrap();
        assert!(matches!(read_frame(&mut output), Ok(Some((0, DATA, _)))));
        SERVERS.lock().unwrap().remove(HOST);
        shell(r#"rm -rf "$HOME/.n2n-server/$1""#);
        assert!(matches!(hostname(), FileRead::Data(_)));
        let kept = crate::host::command(HOST, "/")
            .unwrap()
            .args([
                "/bin/sh",
                "-c",
                r#"[ -x "$HOME/.n2n-server/other-build/n2n-server" ]"#,
            ])
            .status()
            .unwrap()
            .success();
        let _ = other.kill();
        let _ = other.wait();
        shell(r#"rm -rf "$HOME/.n2n-server/other-build""#);
        assert!(
            kept,
            "the install removed a running server of another build"
        );
    }

    #[test]
    #[ignore = "requires WSL and Ubuntu_26"]
    fn a_cancelled_request_starts_nothing() {
        SERVERS.lock().unwrap().remove(HOST);
        shell(r#"rm -rf "$HOME/.n2n-server""#);
        let (owner, query) = Query::cancellable();
        drop(owner);
        let start = Instant::now();
        let read = read_file(&query, HOST, "/etc/hostname", 64);
        assert!(matches!(read, FileRead::Unavailable));
        assert!(
            start.elapsed() < Duration::from_millis(100),
            "{:?}",
            start.elapsed()
        );
        shell(r#"[ ! -e "$HOME/.n2n-server" ]"#);
    }

    #[test]
    #[ignore = "requires WSL and Ubuntu_26; waits for the 30 s deadline"]
    fn a_stuck_server_is_replaced() {
        assert!(matches!(hostname(), FileRead::Data(_)));
        let pid = shell(r#"pgrep -x -f "$HOME/.n2n-server/$1/n2n-server""#);
        let pid = String::from_utf8(pid).unwrap().trim().to_owned();
        shell(&format!("kill -STOP {pid}"));
        assert!(matches!(hostname(), FileRead::Unavailable));
        let start = Instant::now();
        let read = hostname();
        shell(&format!("kill -KILL {pid} 2>/dev/null || true"));
        assert!(matches!(read, FileRead::Data(_)));
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            start.elapsed()
        );
    }

    #[test]
    #[ignore = "requires WSL and Ubuntu_26; waits for the server to go idle"]
    fn an_idle_server_stops() {
        assert!(matches!(hostname(), FileRead::Data(_)));
        let running = || {
            let pids = shell(r#"pgrep -x -f "$HOME/.n2n-server/$1/n2n-server" || true"#);
            !pids.is_empty()
        };
        assert!(running());
        std::thread::sleep(Duration::from_secs(60 + 10));
        assert!(!running(), "an idle server keeps running");
        assert!(matches!(hostname(), FileRead::Data(_)));
        assert!(running());
    }
}

#[cfg(all(test, target_os = "macos"))]
mod local_tests {
    use super::*;
    use crate::host::LOCAL;

    fn shell(script: &str) -> Vec<u8> {
        let output = crate::host::command(LOCAL, "/")
            .unwrap()
            .args(["/bin/sh", "-c", script, "sh", ID])
            .stderr(Stdio::inherit())
            .output()
            .unwrap();
        assert!(output.status.success(), "{script}");
        output.stdout
    }

    fn check() -> bool {
        check_session(
            &Query::default(),
            LOCAL,
            "claude",
            "00000000-0000-0000-0000-000000000000",
            "/tmp",
            &[],
            None,
        )
    }

    fn pid() -> String {
        let pid = shell(r#"pgrep -x -f "$HOME/.n2n-server/$1/n2n-server" || true"#);
        String::from_utf8(pid).unwrap().trim().to_owned()
    }

    #[test]
    #[ignore = "replaces ~/.n2n-server"]
    fn helper_commands_run_the_installed_server() {
        SERVERS.lock().unwrap().remove(LOCAL);
        shell(r#"rm -rf "$HOME/.n2n-server""#);
        let mut command = crate::host::command(LOCAL, "/").unwrap();
        let output = crate::host::time_limit(&mut command, &["5"])
            .args(["/bin/echo", "limited"])
            .output()
            .unwrap();
        assert_eq!(output.stdout, b"limited\n");
        shell(r#"[ -x "$HOME/.n2n-server/$1/n2n-server" ]"#);
        // A hook signs its report with the PTY's key.
        let report = shell(&format!(
            "N2N_PTY_TOKEN=key {} report 7506 x",
            helper_path()
        ));
        assert!(report.starts_with(b"\x1b]7506;"), "{report:?}");
    }

    #[test]
    #[ignore = "replaces ~/.n2n-server"]
    fn a_check_with_a_launcher_fails_without_the_server() {
        SERVERS.lock().unwrap().remove(LOCAL);
        shell(r#"rm -rf "$HOME/.n2n-server""#);
        assert!(!check_session(
            &Query::default(),
            LOCAL,
            "claude",
            "00000000-0000-0000-0000-000000000000",
            "/tmp",
            &[],
            Some(1),
        ));
        assert!(!SERVERS.lock().unwrap().contains_key(LOCAL));
        shell(r#"[ ! -e "$HOME/.n2n-server" ]"#);
    }

    #[test]
    #[ignore = "replaces ~/.n2n-server; waits for the 6 s limit"]
    fn a_stuck_check_returns_within_its_limit() {
        assert!(!check());
        let stuck = pid();
        assert!(!stuck.is_empty() && !stuck.contains('\n'), "{stuck:?}");
        shell(&format!("kill -STOP {stuck}"));
        let start = Instant::now();
        let checked = check();
        let elapsed = start.elapsed();
        shell(&format!("kill -KILL {stuck} 2>/dev/null || true"));
        assert!(!checked);
        assert!(
            elapsed >= Duration::from_secs(5) && elapsed < Duration::from_secs(8),
            "{elapsed:?}"
        );
        // The next check starts another server.
        let start = Instant::now();
        assert!(!check());
        assert!(start.elapsed() < Duration::from_secs(3));
        let next = pid();
        assert!(!next.is_empty() && next != stuck, "{next:?}");
    }

    #[test]
    #[ignore = "replaces ~/.n2n-server"]
    fn an_install_removes_only_the_copies_no_process_runs() {
        assert!(!check());
        shell(
            r#"for build in running idle; do
                mkdir -p "$HOME/.n2n-server/$build" &&
                cp "$HOME/.n2n-server/$1/n2n-server" "$HOME/.n2n-server/$build/"
            done"#,
        );
        let mut other = crate::host::command(LOCAL, "/")
            .unwrap()
            .args([
                "/bin/sh",
                "-c",
                r#"exec "$HOME/.n2n-server/running/n2n-server""#,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = other.stdout.take().unwrap();
        assert!(matches!(read_frame(&mut output), Ok(Some((0, DATA, _)))));
        SERVERS.lock().unwrap().remove(LOCAL);
        shell(r#"rm -rf "$HOME/.n2n-server/$1""#);
        assert!(!check());
        let left = shell(r#"ls "$HOME/.n2n-server""#);
        drop(other.stdin.take());
        let _ = other.wait();
        shell(r#"rm -rf "$HOME/.n2n-server/running""#);
        assert_eq!(String::from_utf8(left).unwrap(), format!("{ID}\nrunning\n"));
    }
}
