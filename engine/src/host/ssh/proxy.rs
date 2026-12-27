//! Reaching a server through a jump host or a command.
use super::config::Target;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, ReadBuf};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

/// How long a command may take to end by itself after its connection.
const EXIT_TIMEOUT: Duration = Duration::from_secs(2);
/// How much of what a command complains about is kept, from the end.
const COMPLAINT: usize = 2048;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Proxy {
    /// A server that opens the connection. It may have a proxy of its own.
    Jump(Target),
    /// A command whose input and output are the connection, ready to run.
    Command(String),
}

/// Replace the `%` tokens of a `ProxyJump` or `ProxyCommand` value.
pub(super) fn expand(
    template: &str,
    token: impl Fn(char) -> Option<String>,
) -> Result<String, String> {
    let mut expanded = String::new();
    let mut rest = template.chars();
    while let Some(c) = rest.next() {
        if c != '%' {
            expanded.push(c);
            continue;
        }
        let name = rest.next();
        let value = name
            .filter(|name| "%hknpr".contains(*name))
            .and_then(&token)
            .ok_or_else(|| {
                let name = name.map_or(String::new(), String::from);
                tr_fmt!(
                    "SSH 配置有误 · 代理设置不支持 %{name}",
                    "Invalid SSH configuration · %{name} is not supported in a proxy setting"
                )
            })?;
        // The command line goes to a shell, and a host name can come from outside the
        // configuration. OpenSSH refuses the same characters.
        if value.contains(|c: char| c.is_control() || " '`\"$;&<>|(){}".contains(c)) {
            return Err(tr_fmt!(
                "代理设置中的 {value} 含有不允许的字符",
                "{value} has characters that are not allowed in a proxy setting."
            ));
        }
        expanded.push_str(&value);
    }
    Ok(expanded)
}

/// As OpenSSH does, the user's shell replaces itself with the command.
#[cfg(unix)]
fn command(line: &str) -> Command {
    let shell = std::env::var_os("SHELL").filter(|shell| !shell.is_empty());
    let mut command = Command::new(shell.unwrap_or_else(|| "/bin/sh".into()));
    command.arg("-c").arg(format!("exec {line}"));
    command
}

/// As OpenSSH does on Windows, the command starts without a shell.
#[cfg(windows)]
fn command(line: &str) -> Command {
    let (program, arguments) = match line.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"').unwrap_or((quoted, "")),
        None => line.split_once(' ').unwrap_or((line, "")),
    };
    let mut command = Command::new(program);
    command.raw_arg(arguments.trim_start());
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command
}

/// The connection that a command provides. Dropping it ends the command.
pub(super) struct Tunnel {
    input: ChildStdin,
    output: ChildStdout,
    _open: oneshot::Sender<()>,
}

/// What a command prints to its standard error.
pub(super) struct Complaint {
    text: Arc<Mutex<Vec<u8>>>,
    reading: JoinHandle<()>,
}

impl Complaint {
    /// All of it once the command has ended.
    pub async fn text(self) -> String {
        let _ = tokio::time::timeout(EXIT_TIMEOUT, self.reading).await;
        String::from_utf8_lossy(&self.text.lock().unwrap()).into_owned()
    }
}

pub(super) fn run(line: &str) -> std::io::Result<(Tunnel, Complaint)> {
    let mut child = command(line.trim_start())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let input = child.stdin.take().expect("a pipe");
    let output = child.stdout.take().expect("a pipe");
    let mut errors = child.stderr.take().expect("a pipe");
    let text = Arc::new(Mutex::new(Vec::new()));
    let kept = text.clone();
    // Read on after the login, or a full pipe would stop the command.
    let reading = tokio::spawn(async move {
        let mut buffer = [0; 1024];
        while let Ok(length @ 1..) = errors.read(&mut buffer).await {
            let mut kept = kept.lock().unwrap();
            kept.extend_from_slice(&buffer[..length]);
            let surplus = kept.len().saturating_sub(COMPLAINT);
            kept.drain(..surplus);
        }
    });
    let (open, closed) = oneshot::channel();
    tokio::spawn(supervise(child, closed));
    let tunnel = Tunnel {
        input,
        output,
        _open: open,
    };
    Ok((tunnel, Complaint { text, reading }))
}

async fn supervise(mut child: Child, closed: oneshot::Receiver<()>) {
    tokio::select! {
        _ = child.wait() => return,
        _ = closed => {}
    }
    // Its input has ended, so it can clean up before it is killed.
    if tokio::time::timeout(EXIT_TIMEOUT, child.wait())
        .await
        .is_err()
    {
        let _ = child.kill().await;
    }
}

impl AsyncRead for Tunnel {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.output).poll_read(cx, buffer)
    }
}

impl AsyncWrite for Tunnel {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.input).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.input).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.input).poll_shutdown(cx)
    }
}
