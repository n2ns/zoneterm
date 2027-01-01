//! SSH hosts. A host named `ssh:<alias>` is a `Host` entry of the user's OpenSSH configuration.
//! ZoneTerm connects to it itself, and every terminal is one channel of a shared connection.
use crate::app_id;
use alacritty_terminal::event::WindowSize;
use russh::{ChannelMsg, Pty, client};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};

mod config;
mod known_hosts;
mod login;
mod process;
mod proxy;
mod question;
#[cfg(test)]
pub(crate) mod test_server;
#[cfg(test)]
pub(crate) mod tests;

pub use config::hosts;
pub(super) use process::Process;
pub use question::{Kind, Question, questions};

pub(super) const PREFIX: &str = "ssh:";
/// How long an established connection may take to answer a request.
const REPLY_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a short command may run.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// Output packets of one terminal that wait for its parser. More of them hold up the
/// connection, which slows down the program that writes them.
const OUTPUT_QUEUE: usize = 64;

static RUNTIME: LazyLock<tokio::runtime::Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("SSH")
        .enable_all()
        .build()
        .expect("start the SSH runtime")
});

type Connection = client::Handle<login::Client>;
type Channel = russh::Channel<client::Msg>;
type Opened = Result<Channel, russh::Error>;

/// One server and what is needed to connect to it again.
#[derive(Default)]
struct Remote {
    /// A server limits the terminals per connection, 10 by default, so there can be several.
    connections: Vec<Arc<Connection>>,
    secrets: login::Secrets,
}

/// The lock of a server is held while logging in, so its questions come one at a time.
static REMOTES: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<Remote>>>>> =
    LazyLock::new(Mutex::default);

/// Whether `alias` can be passed to `ssh` as a destination.
fn valid_alias(alias: &str) -> bool {
    !alias.is_empty()
        && !alias.starts_with('-')
        && !alias.contains(|c: char| c.is_control() || c.is_whitespace())
}

impl Remote {
    async fn login(&mut self, alias: &str) -> Result<(), String> {
        let connection = login::connect(alias, &mut self.secrets).await?;
        self.connections.push(connection.into());
        Ok(())
    }

    fn drop_closed(&mut self) {
        self.connections
            .retain(|connection| !connection.is_closed());
    }

    /// Open a channel on a connection that has room for one, or with `login` on a new one.
    async fn channel(&mut self, alias: &str, login: bool) -> Result<Channel, String> {
        self.drop_closed();
        if self.connections.is_empty() && !login {
            return Err(login::message(&russh::Error::Disconnect));
        }
        for connection in &self.connections {
            match open_channel(connection).await? {
                Ok(channel) => return Ok(channel),
                // This connection is full or has just closed.
                Err(russh::Error::ChannelOpenFailure(_) | russh::Error::SendError) => {}
                Err(error) => return Err(login::message(&error)),
            }
        }
        if !login {
            return Err(tr!(
                "SSH 服务器的会话数已满",
                "The SSH server allows no more sessions."
            )
            .into());
        }
        self.login(alias).await?;
        let connection = self.connections.last().expect("a new connection");
        open_channel(connection)
            .await?
            .map_err(|error| login::message(&error))
    }
}

/// Closes a channel that opens only after the wait for it has ended.
async fn opened(opening: impl Future<Output = Opened> + Send + 'static) -> Opened {
    let (sender, opened) = oneshot::channel();
    RUNTIME.spawn(async move {
        if let Err(Ok(channel)) = sender.send(opening.await) {
            let _ = channel.close().await;
        }
    });
    opened.await.expect("the task sends its result")
}

async fn open_channel(connection: &Arc<Connection>) -> Result<Opened, String> {
    let connection = connection.clone();
    reply(opened(
        async move { connection.channel_open_session().await },
    ))
    .await
}

/// A connection to `host` that the jump host at the start of `route` opens. It logs in to that
/// one first unless it is connected.
async fn tunnel(
    route: &[Arc<config::Config>],
    host: &str,
    port: u16,
    limit: Duration,
) -> Result<russh::ChannelStream<client::Msg>, String> {
    let jump = &route[0].target;
    let failed = |reason: String| {
        tr_fmt!(
            "跳板机 {} · {reason}",
            "Jump host {} · {reason}",
            jump.alias
        )
    };
    let remote = remote(&jump.key());
    let connection = {
        let mut remote = remote.lock().await;
        remote.drop_closed();
        if remote.connections.is_empty() {
            let login = login::connect_along(route, &mut remote.secrets).await;
            remote.connections.push(login.map_err(failed)?.into());
        }
        remote.connections.last().expect("a connection").clone()
    };
    let to = host.to_owned();
    let opening = opened(async move {
        connection
            .channel_open_direct_tcpip(to, port.into(), "127.0.0.1", 0)
            .await
    });
    let reason = match tokio::time::timeout(limit, opening).await {
        Ok(Ok(channel)) => return Ok(channel.into_stream()),
        Ok(Err(russh::Error::ChannelOpenFailure(reason))) => {
            if reason == russh::ChannelOpenFailure::AdministrativelyProhibited {
                tr!("不允许 TCP 转发", "TCP forwarding is not allowed").into()
            } else {
                tr_fmt!(
                    "无法连接 {host}:{port}",
                    "Could not connect to {host}:{port}"
                )
            }
        }
        Ok(Err(error)) => login::message(&error),
        Err(_) => tr_fmt!(
            "连接 {host}:{port} 超时",
            "Connecting to {host}:{port} timed out."
        ),
    };
    Err(failed(reason))
}

fn remote(alias: &str) -> Arc<tokio::sync::Mutex<Remote>> {
    REMOTES
        .lock()
        .unwrap()
        .entry(alias.to_owned())
        .or_default()
        .clone()
}

async fn reply<T>(request: impl Future<Output = T>) -> Result<T, String> {
    tokio::time::timeout(REPLY_TIMEOUT, request)
        .await
        .map_err(|_| tr!("SSH 服务器没有响应", "The SSH server does not respond.").to_owned())
}

/// Log in to `alias` unless a connection to it is still open.
pub fn connect(alias: &str) -> Result<(), String> {
    check_alias(alias)?;
    RUNTIME.block_on(async {
        let remote = remote(alias);
        let mut remote = remote.lock().await;
        remote.drop_closed();
        if remote.connections.is_empty() {
            remote.login(alias).await?;
        }
        Ok(())
    })
}

/// Whether a connection to `alias` is open, without waiting for a login or the server.
pub fn connected(alias: &str) -> bool {
    if !valid_alias(alias) {
        return false;
    }
    match remote(alias).try_lock() {
        Ok(remote) => {
            let mut connections = remote.connections.iter();
            connections.any(|connection| !connection.is_closed())
        }
        // An open connection is starting a channel, or a login is under way.
        Err(_) => true,
    }
}

fn check_alias(alias: &str) -> Result<(), String> {
    valid_alias(alias)
        .then_some(())
        .ok_or_else(|| tr!("SSH 主机名称无效", "Invalid SSH host name").to_owned())
}

/// Start a channel and run a command prepared with `sh`. Without `login`, this uses only
/// the connections that are open.
async fn start(
    alias: &str,
    size: Option<WindowSize>,
    command: String,
    login: bool,
) -> Result<Channel, String> {
    let remote = remote(alias);
    let mut channel = remote.lock().await.channel(alias, login).await?;
    let requested = request(&mut channel, size, command).await;
    if let Err(message) = requested {
        // The server may still answer later.
        RUNTIME.spawn(async move { channel.close().await });
        return Err(message);
    }
    Ok(channel)
}

async fn request(
    channel: &mut Channel,
    size: Option<WindowSize>,
    command: String,
) -> Result<(), String> {
    let requests = async {
        if let Some(size) = size {
            let (cols, rows, width, height) = dimensions(size);
            // Erase whole UTF-8 characters when the terminal edits a line itself.
            channel
                .request_pty(
                    true,
                    "xterm-256color",
                    cols,
                    rows,
                    width,
                    height,
                    &[(Pty::IUTF8, 1)],
                )
                .await?;
        }
        channel.exec(true, command).await
    };
    reply(requests)
        .await?
        .map_err(|error| login::message(&error))?;
    for _ in 0..1 + usize::from(size.is_some()) {
        loop {
            match reply(channel.wait()).await? {
                Some(ChannelMsg::Success) => break,
                Some(ChannelMsg::WindowAdjusted { .. }) => {}
                _ => {
                    return Err(tr!(
                        "SSH 服务器拒绝启动终端",
                        "The SSH server refused to start a terminal."
                    )
                    .into());
                }
            }
        }
    }
    Ok(())
}

fn dimensions(size: WindowSize) -> (u32, u32, u32, u32) {
    let (cols, rows) = (u32::from(size.num_cols), u32::from(size.num_lines));
    let (width, height) = (u32::from(size.cell_width), u32::from(size.cell_height));
    (cols, rows, cols * width, rows * height)
}

/// A command that runs `script` with `/bin/sh`, whatever login shell receives it.
fn sh(script: &str) -> String {
    format!(
        "exec /bin/sh -c 'eval \"$(printf \"{}\")\"'",
        escape(script)
    )
}

/// A `printf` format that prints `script`. It holds only characters that mean the same inside
/// the quotes of every shell and that a terminal passes on unchanged.
fn escape(script: &str) -> String {
    use std::fmt::Write;
    let mut format = String::with_capacity(script.len() * 3 / 2);
    for byte in script.bytes() {
        match byte {
            b'%' => format.push_str("%%"),
            b'\'' | b'"' | b'\\' | b'$' | b'`' | b'!' => {
                let _ = write!(format, "\\{byte:03o}");
            }
            b' '..=b'~' => format.push(byte.into()),
            _ => {
                let _ = write!(format, "\\{byte:03o}");
            }
        }
    }
    format
}

/// `text` as one word of a POSIX shell script.
pub(crate) fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Commands that enter `directory`, or stay in the home directory when that fails.
fn enter(directory: &str) -> String {
    format!("cd -- {} 2>/dev/null", quote(directory))
}

/// Receives the script of a terminal through the terminal itself. A server can refuse a long
/// command, and every user of the server can read one in the process list. `READY` tells ZoneTerm
/// that the terminal no longer repeats what it is sent. Ctrl+C typed meanwhile must not end
/// the script.
const RECEIVE: &str = r#"stty -echo -isig
printf "\033]7506;ready\007"
n2n_script=
while IFS= read -r n2n_line; do
    if [ "$n2n_line" = end ]; then
        stty echo isig
        eval "$(printf "$n2n_script")"
        exit
    fi
    n2n_script=$n2n_script$n2n_line
done"#;
const READY: &[u8] = b"\x1b]7506;ready\x07";

/// The shell may print a banner before the ready marker. Bound both the total wait
/// and retained bytes, including when the server never stops sending packets.
const MAX_BANNER: usize = 64 * 1024;

struct Startup {
    deadline: Option<tokio::time::Instant>,
    banner: Vec<u8>,
}

impl Startup {
    fn new() -> Self {
        Self {
            deadline: Some(tokio::time::Instant::now() + REPLY_TIMEOUT),
            banner: Vec::new(),
        }
    }

    async fn wait(&self, message: impl Future<Output = Option<ChannelMsg>>) -> Option<ChannelMsg> {
        match self.deadline {
            None => message.await,
            Some(end) if tokio::time::Instant::now() >= end => None,
            Some(end) => tokio::time::timeout_at(end, message).await.ok().flatten(),
        }
    }

    /// Return the offset of the marker, preserving both sides for the caller.
    fn push(&mut self, data: &[u8]) -> Result<Option<usize>, ()> {
        let from = self.banner.len().saturating_sub(READY.len() - 1);
        let take = data.len().min(MAX_BANNER + READY.len() - self.banner.len());
        self.banner.extend_from_slice(&data[..take]);
        if let Some(at) = self.banner[from..]
            .windows(READY.len())
            .position(|w| w == READY)
        {
            self.deadline = None;
            self.banner.extend_from_slice(&data[take..]);
            return Ok(Some(from + at));
        }
        if self.banner.len() == MAX_BANNER + READY.len() {
            return Err(());
        }
        Ok(None)
    }
}

/// `script` as `RECEIVE` reads it, in lines that fit the input buffer of a terminal.
fn lines(script: &str) -> Vec<u8> {
    let mut lines = Vec::new();
    for line in escape(script).as_bytes().chunks(1000) {
        lines.extend_from_slice(line);
        lines.push(b'\n');
    }
    lines.extend_from_slice(b"end\n");
    lines
}

/// The absolute path to start in: `remembered` if that directory still exists, else the
/// user's home.
pub(super) fn start_directory(alias: &str, remembered: Option<&str>) -> Option<String> {
    check_alias(alias).ok()?;
    let script = format!("{}; pwd", remembered.map_or("cd".into(), enter));
    let output = RUNTIME.block_on(async {
        let mut channel = start(alias, None, sh(&script), true).await.ok()?;
        let mut output = Vec::new();
        let read = tokio::time::timeout(COMMAND_TIMEOUT, async {
            while let Some(message) = channel.wait().await {
                if let ChannelMsg::Data { data } = message {
                    output.extend_from_slice(&data);
                }
            }
        })
        .await;
        RUNTIME.spawn(async move { channel.close().await });
        read.ok().map(|()| output)
    })?;
    // The user's shell configuration may print something first.
    let output = String::from_utf8(output).ok()?;
    let path = output.lines().last()?;
    path.starts_with('/').then(|| path.to_owned())
}

/// What a remote terminal reports to its parser. The queue closes without `Exited` when the
/// connection is lost.
pub(crate) enum Output {
    Data(bytes::Bytes),
    Exited,
}

/// The writing side of a remote terminal. Dropping it closes the terminal.
pub(crate) struct Input {
    data: mpsc::UnboundedSender<Vec<u8>>,
    size: watch::Sender<WindowSize>,
}

impl Input {
    pub fn send(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.data.send(bytes);
        }
    }

    pub fn resize(&self, size: WindowSize) {
        let _ = self.size.send(size);
    }
}

/// The reading side of a remote terminal.
pub(crate) struct Reader(mpsc::Receiver<Output>);

impl Reader {
    /// Wait for output, at most for `timeout`, whose end is the outer `None`.
    pub fn next(&mut self, timeout: Option<Duration>) -> Option<Option<Output>> {
        match timeout {
            None => Some(self.0.blocking_recv()),
            Some(timeout) => {
                RUNTIME.block_on(async { tokio::time::timeout(timeout, self.0.recv()).await.ok() })
            }
        }
    }
}

/// Only the launcher and compiled client name go in argv for Linux process checks.
/// The directory, session ID and bridge stay on the private terminal channel.
fn terminal(directory: &str, script: &str, agent: Option<crate::Agent>) -> (String, Vec<u8>) {
    let mut command = sh(RECEIVE);
    let cd = if let Some(agent) = agent {
        command.push_str(concat!(" ", app_id!(), " --agent "));
        command.push_str(agent.command());
        if directory == "~" {
            "cd || exit 1".to_owned()
        } else {
            format!("cd -- {} || exit 1", quote(directory))
        }
    } else {
        enter(directory)
    };
    (command, lines(&format!("{cd}\n{script}")))
}

/// Run `script` in a terminal that starts in `directory`.
pub(crate) fn open(
    alias: &str,
    directory: &str,
    script: &str,
    size: WindowSize,
    agent: Option<crate::Agent>,
) -> Result<(Input, Reader), String> {
    check_alias(alias)?;
    let (command, script) = terminal(directory, script, agent);
    let channel = RUNTIME.block_on(start(alias, Some(size), command, true))?;
    let (data, input) = mpsc::unbounded_channel();
    let (size, sizes) = watch::channel(size);
    let (output, reader) = mpsc::channel(OUTPUT_QUEUE);
    RUNTIME.spawn(run(channel, script, input, sizes, output));
    Ok((Input { data, size }, Reader(reader)))
}

/// Send `script` once the terminal is ready for it, then move the bytes of the terminal.
/// Reading never waits for writing: one channel that is not read stops every other terminal
/// on the connection.
async fn run(
    channel: Channel,
    script: Vec<u8>,
    mut input: mpsc::UnboundedReceiver<Vec<u8>>,
    mut sizes: watch::Receiver<WindowSize>,
    output: mpsc::Sender<Output>,
) {
    let (mut read, write) = channel.split();
    let (ready, sending) = oneshot::channel();
    let reading = async {
        let mut exited = false;
        // What came before `READY`, such as output of the user's shell configuration.
        let mut startup = Startup::new();
        let mut starting = Some(ready);
        while let Some(message) = startup.wait(read.wait()).await {
            match message {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
                    let data = match starting.take() {
                        None => data,
                        Some(ready) => {
                            let at = match startup.push(&data) {
                                Ok(Some(at)) => at,
                                Ok(None) => {
                                    starting = Some(ready);
                                    continue;
                                }
                                Err(()) => return,
                            };
                            let _ = ready.send(());
                            startup.banner.drain(at..at + READY.len());
                            std::mem::take(&mut startup.banner).into()
                        }
                    };
                    if output.send(Output::Data(data)).await.is_err() {
                        return;
                    }
                }
                ChannelMsg::ExitStatus { .. }
                | ChannelMsg::ExitSignal { .. }
                | ChannelMsg::Close => exited = true,
                _ => {}
            }
        }
        if starting.is_some() && !startup.banner.is_empty() {
            let _ = output.send(Output::Data(startup.banner.into())).await;
        }
        if exited {
            let _ = output.send(Output::Exited).await;
        }
    };
    let writing = async {
        if sending.await.is_err() || write.data_bytes(script).await.is_err() {
            return std::future::pending().await;
        }
        while let Some(bytes) = input.recv().await {
            if write.data_bytes(bytes).await.is_err() {
                break;
            }
        }
        // Reading or the closed terminal ends the channel.
        std::future::pending::<()>().await;
    };
    let resizing = async {
        while sizes.changed().await.is_ok() {
            let (cols, rows, width, height) = dimensions(*sizes.borrow_and_update());
            let _ = write.window_change(cols, rows, width, height).await;
        }
    };
    tokio::select! {
        () = reading => {}
        () = writing => {}
        () = resizing => {}
    }
    // Release the parser even if the connection cannot accept the close message.
    drop(output);
    let _ = write.close().await;
}
