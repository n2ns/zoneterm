//! SSH hosts. A host named `ssh:<alias>` is a `Host` entry of the user's OpenSSH configuration.
//! N2N connects to it itself, and every terminal is one channel of a shared connection.
use alacritty_terminal::event::WindowSize;
use russh::{ChannelMsg, Pty, client};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, watch};

mod config;
mod known_hosts;
mod login;
mod question;
#[cfg(test)]
pub(crate) mod test_server;
#[cfg(test)]
pub(crate) mod tests;

pub use config::hosts;
pub use question::{Kind, Question, questions};

const PREFIX: &str = "ssh:";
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

/// One server and what is needed to connect to it again.
#[derive(Default)]
struct Remote {
    /// A server limits the terminals per connection, 10 by default, so there can be several.
    connections: Vec<Connection>,
    secrets: login::Secrets,
}

/// The lock of a server is held while logging in, so its questions come one at a time.
static REMOTES: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<Remote>>>>> =
    LazyLock::new(Mutex::default);

/// The host name for an entry of the user's SSH configuration.
pub fn host_name(alias: &str) -> String {
    format!("{PREFIX}{alias}")
}

/// The configuration entry that `host` names, or `None` when it is not an SSH host.
pub fn alias(host: &str) -> Option<&str> {
    host.strip_prefix(PREFIX)
}

/// Whether `alias` can be passed to `ssh` as a destination.
fn valid_alias(alias: &str) -> bool {
    !alias.is_empty()
        && !alias.starts_with('-')
        && !alias.contains(|c: char| c.is_control() || c.is_whitespace())
}

impl Remote {
    async fn login(&mut self, alias: &str) -> Result<(), String> {
        let connection = login::connect(alias, &mut self.secrets).await?;
        self.connections.push(connection);
        Ok(())
    }

    fn drop_closed(&mut self) {
        self.connections
            .retain(|connection| !connection.is_closed());
    }

    /// Open a channel on a connection that has room for one, or on a new connection.
    async fn channel(&mut self, alias: &str) -> Result<Channel, String> {
        self.drop_closed();
        for connection in &self.connections {
            match reply(connection.channel_open_session()).await? {
                Ok(channel) => return Ok(channel),
                // This connection is full or has just closed.
                Err(russh::Error::ChannelOpenFailure(_) | russh::Error::SendError) => {}
                Err(error) => return Err(login::message(&error)),
            }
        }
        self.login(alias).await?;
        let connection = self.connections.last().expect("a new connection");
        reply(connection.channel_open_session())
            .await?
            .map_err(|error| login::message(&error))
    }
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

/// Log in to `host` unless a connection to it is still open.
pub fn connect(host: &str) -> Result<(), String> {
    let alias = checked_alias(host)?;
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

fn checked_alias(host: &str) -> Result<&str, String> {
    alias(host)
        .filter(|alias| valid_alias(alias))
        .ok_or_else(|| tr!("SSH 主机名称无效", "Invalid SSH host name").to_owned())
}

/// Start a channel and ask it to run `script` with `/bin/sh`.
async fn start(alias: &str, size: Option<WindowSize>, script: &str) -> Result<Channel, String> {
    let remote = remote(alias);
    let mut channel = remote.lock().await.channel(alias).await?;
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
        channel.exec(true, sh(script)).await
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
    Ok(channel)
}

fn dimensions(size: WindowSize) -> (u32, u32, u32, u32) {
    let (cols, rows) = (u32::from(size.num_cols), u32::from(size.num_lines));
    let (width, height) = (u32::from(size.cell_width), u32::from(size.cell_height));
    (cols, rows, cols * width, rows * height)
}

/// Quote `script` for whatever login shell receives it. The script must not contain a single
/// quote or a double backslash, which shells treat differently.
fn sh(script: &str) -> String {
    debug_assert!(!script.contains('\'') && !script.contains("\\\\"));
    format!("exec /bin/sh -c '{script}'")
}

/// Commands that enter `directory`, or stay in the home directory when that fails.
fn enter(directory: &str) -> String {
    use std::fmt::Write;
    let mut path = String::new();
    for byte in directory.bytes() {
        if byte.is_ascii_alphanumeric() || b"/._-".contains(&byte) {
            path.push(byte.into());
        } else {
            let _ = write!(path, "\\{byte:03o}");
        }
    }
    format!("cd -- \"$(printf \"{path}\")\" 2>/dev/null")
}

/// The absolute path to start in: `remembered` if that directory still exists, else the
/// user's home.
pub(super) fn start_directory(host: &str, remembered: Option<&str>) -> Option<String> {
    let alias = checked_alias(host).ok()?;
    let script = format!("{}; pwd", remembered.map_or("cd".into(), enter));
    let output = RUNTIME.block_on(async {
        let mut channel = start(alias, None, &script).await.ok()?;
        let mut output = Vec::new();
        tokio::time::timeout(COMMAND_TIMEOUT, async {
            while let Some(message) = channel.wait().await {
                if let ChannelMsg::Data { data } = message {
                    output.extend_from_slice(&data);
                }
            }
        })
        .await
        .ok()?;
        Some(output)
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

/// Start the user's login shell in `directory`.
pub(crate) fn open(
    host: &str,
    directory: &str,
    size: WindowSize,
) -> Result<(Input, Reader), String> {
    let alias = checked_alias(host)?;
    let script = format!("{}; exec \"$SHELL\" -l", enter(directory));
    let channel = RUNTIME.block_on(start(alias, Some(size), &script))?;
    let (data, input) = mpsc::unbounded_channel();
    let (size, sizes) = watch::channel(size);
    let (output, reader) = mpsc::channel(OUTPUT_QUEUE);
    RUNTIME.spawn(run(channel, input, sizes, output));
    Ok((Input { data, size }, Reader(reader)))
}

/// Move the bytes of one terminal. Reading never waits for writing: one channel that is not
/// read stops every other terminal on the connection.
async fn run(
    channel: Channel,
    mut input: mpsc::UnboundedReceiver<Vec<u8>>,
    mut sizes: watch::Receiver<WindowSize>,
    output: mpsc::Sender<Output>,
) {
    let (mut read, write) = channel.split();
    let reading = async {
        let mut exited = false;
        while let Some(message) = read.wait().await {
            match message {
                ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. } => {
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
        if exited {
            let _ = output.send(Output::Exited).await;
        }
    };
    let writing = async {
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
    let _ = write.close().await;
}
