//! n2n-server on each host: inside each WSL distribution, on this machine, or on an SSH server that
//! runs x86-64 Linux or macOS. ZoneTerm on an ARM64 Linux desktop also supports SSH servers that run ARM64 Linux.
//! ZoneTerm embeds the binary for each kind of host, installs it in `~/.n2n-server/<id>` on first use and runs one per host
//! while requests come. Launch shells run the installed copy for their helper commands, so
//! they need no tools from the host and keep working when ZoneTerm itself is moved. In WSL the
//! server also reads the distribution's files with Linux calls.
use super::{FileRead, FileWritten, Host, Query, ssh};
use n2n_protocol::frames::*;
use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex, Weak, mpsc};
use std::time::{Duration, Instant};

struct Build {
    /// Compressed with gzip.
    binary: &'static [u8],
    id: &'static str,
    /// What `uname -sm` prints where it runs.
    system: &'static str,
    /// Defines `running`, which tells whether a process runs the executable at `$1`.
    running: &'static str,
}

const RUNNING_ON_LINUX: &str = r#"
running() {
    file=$(readlink -f "$1")
    for exe in /proc/[0-9]*/exe; do
        [ "$(readlink "$exe" 2>/dev/null)" = "$file" ] && return 0
    done
    return 1
}
"#;

static LINUX: Build = Build {
    binary: include_bytes!(env!("N2N_LINUX_SERVER")),
    id: env!("N2N_LINUX_SERVER_ID"),
    system: "Linux x86_64",
    running: RUNNING_ON_LINUX,
};
/// Only an ARM64 desktop needs it, and offers it to SSH hosts too.
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
static LINUX_ARM: Build = Build {
    binary: include_bytes!(env!("N2N_LINUX_ARM_SERVER")),
    id: env!("N2N_LINUX_ARM_SERVER_ID"),
    system: "Linux aarch64",
    running: RUNNING_ON_LINUX,
};
static MAC: Build = Build {
    binary: include_bytes!(env!("N2N_MAC_SERVER")),
    id: env!("N2N_MAC_SERVER_ID"),
    // Built on a Mac, it is the one for that Mac.
    system: if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "Darwin x86_64"
    } else {
        "Darwin arm64"
    },
    // Every caller starts it by its full path, which `ps` shows.
    running: r#"
running() {
    ps -axo comm= | grep -Fqx -- "$1"
}
"#,
};
/// For WSL or this Linux system, or for this Mac.
#[cfg(not(any(target_os = "macos", all(target_os = "linux", target_arch = "aarch64"))))]
use LINUX as LOCAL;
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
use LINUX_ARM as LOCAL;
#[cfg(target_os = "macos")]
use MAC as LOCAL;

/// The build that each SSH host runs, from what it told of its system at the last start.
static SSH_BUILDS: LazyLock<Mutex<HashMap<String, &'static Build>>> =
    LazyLock::new(Default::default);

fn ssh_build(alias: &str) -> Option<&'static Build> {
    SSH_BUILDS.lock().unwrap().get(alias).copied()
}

/// The build for a host whose system is known.
fn known_build(host: &Host) -> Option<&'static Build> {
    match host {
        Host::Ssh(alias) => ssh_build(alias),
        _ => Some(&LOCAL),
    }
}

/// Ask an SSH host which system it is. Its alias can lead to another machine than before.
fn detect(alias: &str, query: &Query, deadline: Instant) -> io::Result<()> {
    let (process, _input, mut output) = ssh::Process::spawn(query, deadline, alias, "uname -sm")?;
    let (sender, system) = mpsc::channel();
    std::thread::Builder::new().spawn(move || {
        let mut text = String::new();
        let _ = sender.send(output.read_to_string(&mut text).map(|_| text));
    })?;
    let system = wait(query, deadline, &system)?.ok_or(io::ErrorKind::BrokenPipe)??;
    // Without an exit status, the connection may be lost.
    if system.is_empty() && process.try_wait().is_none_or(|code| code.is_none()) {
        return Err(io::ErrorKind::BrokenPipe.into());
    }
    let build = [&LINUX, &MAC, &LOCAL]
        .into_iter()
        .find(|build| build.system == system.trim())
        .ok_or(io::ErrorKind::Unsupported)?;
    SSH_BUILDS.lock().unwrap().insert(alias.to_owned(), build);
    Ok(())
}

// Check and run the binary in one shell, so an install of another build cannot remove it in
// between. A running server keeps its file open.
const LAUNCH: &str = r#"server="$HOME/.n2n-server/$1/n2n-server"
[ -x "$server" ] || exit 3
exec "$server""#;
const NOT_INSTALLED: i32 = 3;

// Replace the binary atomically and remove the copies of other builds that no process runs:
// a running server belongs to a ZoneTerm that still offers it to its shells. Another ZoneTerm may be
// about to start a copy that it has just installed. The temporary name is
// per process, so two ZoneTerm windows installing at once cannot write the same file.
const INSTALL: &str = r#"
set -e
root="$HOME/.n2n-server"
dir="$root/$1"
mkdir -p "$dir"
gzip -dc > "$dir/n2n-server.$$"
chmod 755 "$dir/n2n-server.$$"
mv -f "$dir/n2n-server.$$" "$dir/n2n-server"
for old in "$root"/*; do
    [ "$old" = "$dir" ] && continue
    running "$old/n2n-server" && continue
    [ -n "$(find "$old" -prune -mmin -10)" ] && continue
    rm -rf "$old"
done
"#;

type Reply = (u8, Vec<u8>);
/// Requests awaiting their reply. `None` once the server has exited.
type Pending = Arc<Mutex<Option<HashMap<u32, mpsc::Sender<Reply>>>>>;
/// The server of one distribution. Starting it locks only that distribution.
type Slot = Arc<Mutex<Option<Arc<Server>>>>;

static SERVERS: LazyLock<Mutex<HashMap<Host, Slot>>> = LazyLock::new(Default::default);

/// A server with no request for this long stops, so it does not keep the distribution running.
/// Launch shells run the installed binary themselves.
const IDLE: Duration = Duration::from_secs(60);

type Input = Box<dyn Write + Send>;
type Output = Box<dyn Read + Send>;

/// The process that runs n2n-server or installs it.
enum Peer {
    Local(Child),
    Remote(ssh::Process),
}

impl Peer {
    /// Run `script` on `host` with the ID of its build as the first argument.
    fn spawn(
        host: &Host,
        query: &Query,
        deadline: Instant,
        script: &str,
    ) -> io::Result<(Self, Input, Output)> {
        let id = known_build(host).ok_or(io::ErrorKind::Unsupported)?.id;
        if let Host::Ssh(alias) = host {
            let script = format!("set -- {id}\n{script}");
            let (process, input, output) = ssh::Process::spawn(query, deadline, alias, &script)?;
            return Ok((Self::Remote(process), Box::new(input), Box::new(output)));
        }
        query.check(deadline)?;
        let mut child = server_command(host)?
            .args(["/bin/sh", "-c", script, "sh", id])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        Ok((Self::Local(child), Box::new(input), Box::new(output)))
    }

    /// The exit status once the process has ended, -1 when it has none.
    fn try_wait(&mut self) -> io::Result<Option<i32>> {
        let status = match self {
            Self::Local(child) => child.try_wait()?.map(|status| status.code()),
            Self::Remote(process) => process.try_wait(),
        };
        Ok(status.map(|code| code.unwrap_or(-1)))
    }

    /// Wait for the process to end, but not after the query is cancelled or at its deadline.
    fn wait(&mut self, query: &Query, deadline: Instant) -> io::Result<i32> {
        loop {
            query.check(deadline)?;
            if let Some(code) = self.try_wait()? {
                return Ok(code);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn kill(&mut self) {
        match self {
            Self::Local(child) => drop(child.kill()),
            Self::Remote(process) => process.kill(),
        }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        // Only release the process here. A server ends at the end of its input, and its
        // wsl.exe with it.
        if let Self::Local(child) = self {
            let _ = child.wait();
        }
    }
}

struct Frame {
    id: u32,
    operation: u8,
    payload: Vec<u8>,
    done: mpsc::Sender<io::Result<()>>,
}

// Only this thread owns the pipe, so a peer that stops reading cannot
// block the caller beyond its deadline.
fn writer(mut input: Input) -> io::Result<mpsc::Sender<Frame>> {
    let (send, frames) = mpsc::channel::<Frame>();
    std::thread::Builder::new()
        .name("n2n-server writer".into())
        .spawn(move || {
            for frame in frames {
                let result = write_frame(&mut input, frame.id, frame.operation, &frame.payload);
                let failed = result.is_err();
                if frame.done.send(result).is_err() || failed {
                    break;
                }
            }
        })?;
    Ok(send)
}

struct Server {
    /// Closing the input stops the server.
    input: Mutex<Option<mpsc::Sender<Frame>>>,
    pending: Pending,
    next: AtomicU32,
    peer: Mutex<Peer>,
    used: Mutex<Instant>,
}

impl Server {
    fn get(host: &Host, query: &Query, deadline: Instant) -> io::Result<Arc<Self>> {
        let slot = slot_of(host);
        let mut slot = lock_before(&slot, query, deadline)?;
        if let Some(server) = slot.as_ref()
            && server.pending.lock().unwrap().is_some()
        {
            return Ok(server.clone());
        }
        *slot = None;
        if let Host::Ssh(alias) = host {
            detect(alias, query, deadline)?;
        }
        let server = match Self::launch(host, query, deadline)? {
            Some(server) => server,
            None => {
                install(host, query, deadline)?;
                Self::launch(host, query, deadline)?
                    .ok_or_else(|| unusable(NOT_INSTALLED, "n2n-server missing after install"))?
            }
        };
        let server = Arc::new(server);
        *slot = Some(server.clone());
        // Over SSH, the terminals keep the connection open anyway.
        if host.is_ssh() {
            return Ok(server);
        }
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
    fn launch(host: &Host, query: &Query, deadline: Instant) -> io::Result<Option<Self>> {
        let (mut peer, input, mut output) = Peer::spawn(host, query, deadline, LAUNCH)?;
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
            Ok(Some(())) => {
                let input = match writer(input) {
                    Ok(input) => input,
                    Err(error) => {
                        peer.kill();
                        return Err(error);
                    }
                };
                Ok(Some(Self {
                    input: Mutex::new(Some(input)),
                    pending,
                    next: AtomicU32::new(1),
                    peer: Mutex::new(peer),
                    used: Mutex::new(Instant::now()),
                }))
            }
            Ok(None) => {
                // A malformed greeting can leave the peer waiting for input.
                drop(input);
                match peer.wait(query, deadline) {
                    Ok(NOT_INSTALLED) => Ok(None),
                    Ok(code) => Err(unusable(code, "n2n-server failed to start")),
                    Err(error) => {
                        peer.kill();
                        Err(error)
                    }
                }
            }
            Err(error) => {
                peer.kill();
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
        // Serialize only the frame. A queued request can expire or be cancelled
        // without sending anything or retiring a healthy server.
        let input = lock_before(&self.input, query, deadline)?;
        let writer = input.as_ref().ok_or(io::ErrorKind::BrokenPipe)?;
        *self.used.lock().unwrap() = Instant::now();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel();
        self.pending
            .lock()
            .unwrap()
            .as_mut()
            .ok_or(io::ErrorKind::BrokenPipe)?
            .insert(id, sender);
        // Keep at most one write outstanding. Once a write starts it must
        // finish even on cancellation, or the next frame could be corrupted.
        let (done, written) = mpsc::channel();
        let write = writer
            .send(Frame {
                id,
                operation,
                payload: payload.to_vec(),
                done,
            })
            .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))
            .and_then(|()| wait(&Query::default(), deadline, &written))
            .and_then(|result| result.unwrap_or_else(|| Err(io::ErrorKind::BrokenPipe.into())));
        if let Err(error) = write {
            // A partial frame makes this stream unusable for all callers.
            self.pending.lock().unwrap().take();
            self.peer.lock().unwrap().kill();
            return Err(error);
        }
        drop(input);
        let result = wait(query, deadline, &receiver)
            .and_then(|reply| reply.ok_or_else(|| io::ErrorKind::BrokenPipe.into()));
        if let Err(error) = &result {
            let mut pending = self.pending.lock().unwrap();
            if let Some(waiters) = pending.as_mut() {
                waiters.remove(&id);
                // Never interrupt another in-flight request on a shorter timeout.
                if error.kind() == io::ErrorKind::TimedOut && waiters.is_empty() {
                    pending.take();
                    self.peer.lock().unwrap().kill();
                }
            }
        }
        *self.used.lock().unwrap() = Instant::now();
        result
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // A server that is still running exits at the end of its input. Then `peer` drops.
        self.input.get_mut().unwrap().take();
    }
}

fn server_command(host: &Host) -> io::Result<std::process::Command> {
    let command = super::command(host, "/").ok_or(io::ErrorKind::InvalidInput)?;
    #[cfg(test)]
    let command = tests::isolate(command);
    Ok(command)
}

fn lock_before<'a, T>(
    lock: &'a Mutex<T>,
    query: &Query,
    deadline: Instant,
) -> io::Result<std::sync::MutexGuard<'a, T>> {
    loop {
        query.check(deadline)?;
        match lock.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::WouldBlock) => {
                std::thread::sleep(Duration::from_millis(5))
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(io::Error::other("server lock poisoned"));
            }
        }
    }
}

/// The slot of the server of one distribution.
fn slot_of(host: &Host) -> Slot {
    #[cfg(test)]
    if let Some(slot) = tests::isolated_slot() {
        return slot;
    }
    SERVERS
        .lock()
        .unwrap()
        .entry(host.clone())
        .or_default()
        .clone()
}

/// The next value, or `None` once the sender is gone. Fails when the query is cancelled or
/// misses the deadline.
pub(super) fn wait<T>(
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

/// `NotFound` when the host answered with an exit code but cannot run n2n-server. Without a
/// code, the connection may be lost.
fn unusable(code: i32, message: &str) -> io::Error {
    let kind = match code {
        -1 => io::ErrorKind::BrokenPipe,
        _ => io::ErrorKind::NotFound,
    };
    io::Error::new(kind, message)
}

fn install(host: &Host, query: &Query, deadline: Instant) -> io::Result<()> {
    let Build {
        binary, running, ..
    } = known_build(host).ok_or(io::ErrorKind::Unsupported)?;
    // The script prints nothing.
    let (mut peer, mut input, _output) =
        Peer::spawn(host, query, deadline, &[running, INSTALL].concat())?;
    let (sender, written) = mpsc::channel();
    let result = std::thread::Builder::new()
        .spawn(move || {
            // Dropping the input afterwards ends the binary.
            let _ = sender.send(input.write_all(binary));
        })
        .and_then(|_| wait(query, deadline, &written))
        // A script that fails early leaves the rest unread. Its exit code tells that from a lost
        // connection.
        .and_then(|written| match peer.wait(query, deadline)? {
            0 => written.unwrap_or_else(|| Err(io::ErrorKind::BrokenPipe.into())),
            code => Err(unusable(code, "failed to install n2n-server")),
        });
    if result.is_err() {
        peer.kill();
    }
    result
}

/// n2n-server on a local host, quoted for a launch shell.
pub(crate) fn helper_path() -> String {
    installed_path(&LOCAL)
}

/// n2n-server on an SSH host, quoted for a launch shell. A host of an unknown system has none.
pub(crate) fn ssh_helper_path(alias: &str) -> String {
    installed_path(ssh_build(alias).unwrap_or(&LINUX))
}

fn installed_path(build: &Build) -> String {
    format!(r#""$HOME/.n2n-server/{}/n2n-server""#, build.id)
}

/// Install and start the server before a launch shell needs its helper commands. A failure
/// leaves those commands unavailable, as their callers allow.
pub fn start_helper(host: &Host) {
    // The first login copies n2n-server, which takes a while on a slow link.
    let limit = if host.is_ssh() { 120 } else { 30 };
    let deadline = Instant::now() + Duration::from_secs(limit);
    let _ = Server::get(host, &Query::default(), deadline);
}

/// Run a helper command of n2n-server on an SSH host. Returns its output, or `None` when it
/// fails.
pub(crate) fn run_helper(
    query: &Query,
    host: &Host,
    args: &[&str],
    timeout: Duration,
) -> io::Result<Option<Vec<u8>>> {
    let (status, output) = request(query, host, RUN_HELPER, args.join("\0").as_bytes(), timeout)?;
    Ok((status == DATA).then_some(output))
}

/// Send one request, starting the server if needed. The reply is due within `timeout`, which
/// includes the start unless it is longer than a start may take.
fn request(
    query: &Query,
    host: &Host,
    operation: u8,
    payload: &[u8],
    timeout: Duration,
) -> io::Result<Reply> {
    const START: Duration = Duration::from_secs(30);
    let begin = Instant::now();
    let server = Server::get(host, query, begin + START)?;
    let deadline = (begin + START.max(timeout)).min(Instant::now() + timeout);
    server.call(query, deadline, operation, payload)
}

/// Read the regular file at `path` on the host if it has at most `limit` bytes.
pub fn read_file(query: &Query, host: &Host, path: &str, limit: usize) -> FileRead {
    let mut payload = (limit as u64).to_le_bytes().to_vec();
    payload.extend_from_slice(path.as_bytes());
    match request(query, host, READ_FILE, &payload, Duration::from_secs(30)) {
        Ok((DATA, data)) => FileRead::Data(data),
        Ok((NOT_FILE, _)) => FileRead::NotFile,
        Ok((TOO_LARGE, _)) => FileRead::TooLarge,
        _ => FileRead::Unavailable,
    }
}

/// See [`super::write_file`].
pub(super) fn write_file(
    query: &Query,
    host: &Host,
    path: &str,
    expected: Option<[u8; 32]>,
    data: &[u8],
) -> FileWritten {
    let write = FileWrite {
        path: path.as_bytes(),
        expected,
        data,
    };
    let Some(payload) = write.encode() else {
        return FileWritten::Failed;
    };
    // An SSH link may take a while to upload the data.
    match request(query, host, WRITE_FILE, &payload, Duration::from_secs(120)) {
        Ok((status, _)) => FileWritten::from_status(status),
        Err(_) => FileWritten::Failed,
    }
}

/// Copy `file`, called `name`, to the host as a file dropped there. Returns its path on the host.
pub(super) fn upload(
    query: &Query,
    host: &Host,
    name: &str,
    file: &mut impl Read,
) -> io::Result<String> {
    // Other requests get their turn between the parts. A slow link has time for one.
    const PART: u64 = 1 << 20;
    let mut path: Option<String> = None;
    loop {
        let (operation, target) = match &path {
            None => (START_DROP, name),
            Some(path) => (APPEND_DROP, path.as_str()),
        };
        let mut payload = [target.as_bytes(), b"\0"].concat();
        if file.take(PART).read_to_end(&mut payload)? == 0
            && let Some(path) = path
        {
            return Ok(path);
        }
        let (status, reply) = request(query, host, operation, &payload, Duration::from_secs(120))?;
        if status != DATA {
            return Err(io::Error::other("the host could not store the file"));
        }
        if path.is_none() {
            path = Some(String::from_utf8(reply).map_err(io::Error::other)?);
        }
    }
}

/// Whether `client` can resume session `id` in `cwd` on the host, and with a
/// `launcher`, whether that launcher's foreground process is the idle client. An error means that
/// the host did not answer or could not read the records now, or with `NotFound` or `Unsupported`
/// that it cannot run n2n-server.
pub fn check_session(
    query: &Query,
    host: &Host,
    client: &str,
    id: &str,
    cwd: &str,
    store_env: &[&str],
    launcher: Option<u32>,
) -> io::Result<bool> {
    let store_env = store_env.join(" ");
    let check = SessionCheck {
        client,
        id,
        cwd,
        store_env: &store_env,
        launcher,
    };
    let Some(payload) = check.encode() else {
        return Ok(false);
    };
    let reply = request(query, host, CHECK_SESSION, &payload, Duration::from_secs(6))?;
    match reply {
        (DATA, valid) => Ok(valid == [1]),
        _ => Err(io::Error::other("the session records could not be read")),
    }
}

#[cfg(test)]
pub(in crate::host) mod tests;
