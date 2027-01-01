//! The subscription limits of an AI client, asked of the client itself. ZoneTerm never reads
//! its credentials, and no output of a client is logged or returned.
mod agy;
mod claude;
mod codex;
mod time;

use n2n_protocol::{
    CLIENT_PATH,
    usage::{Client, Report, Window},
};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MARKER: &[u8] = b"\0n2n-usage\0";
/// Larger output is not a usage report.
const MAX_OUTPUT: u64 = 1 << 20;
const SHELL_LIMIT: Duration = Duration::from_secs(10);

/// `max_age` is how old, in seconds, values that the client has kept may be to need no query.
pub fn query(client: Client, max_age: u64) -> Report {
    match client {
        Client::Claude => claude::query(max_age),
        Client::Codex => codex::query(),
        Client::Agy => agy::query(),
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn ready(checked_at: u64, windows: Vec<Window>) -> Report {
    let now = now();
    let windows: Vec<_> = windows
        .into_iter()
        .filter(|w| w.resets_at.is_none_or(|at| at > now))
        .collect();
    if windows.is_empty() {
        Report::NoLimits
    } else {
        Report::Ready {
            checked_at,
            windows,
        }
    }
}

/// The directory that `variable` of the login shell names, else `default` in the home.
fn client_dir(variable: &str, default: &str) -> Option<PathBuf> {
    match variable {
        "" => Some(PathBuf::from(std::env::var_os("HOME")?).join(default)),
        path => Some(path.into()),
    }
}

/// A client started through the user's login shell, as in a terminal. It is stopped when
/// this is dropped.
struct Session {
    child: Child,
    lines: mpsc::Receiver<Vec<u8>>,
    deadline: Instant,
}

/// What the login shell printed before it ran the command, and the command itself.
struct Started {
    session: Session,
    claude_config_dir: String,
    codex_home: String,
}

enum Failure {
    Missing,
    Failed,
}

impl From<Failure> for Report {
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Missing => Self::Missing,
            Failure::Failed => Self::Failed,
        }
    }
}

/// Run `args` in the home. A command without arguments is only looked up, to learn whether it
/// is installed and the variables of the login shell.
fn start(args: &[&str], limit: Duration) -> Result<Started, Failure> {
    let script = format!(
        r#"export PATH="{CLIENT_PATH}"
printf '\000n2n-usage\000%s\000%s\000%s\000' "${{CLAUDE_CONFIG_DIR-}}" "${{CODEX_HOME-}}" "$(command -v "$1")"
[ "$#" -le 1 ] && exit 0
exec "$@""#
    );
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
    let mut child = Command::new(shell)
        .args(["-ilc", &script, "n2n-usage"])
        .args(args)
        .current_dir(std::env::var_os("HOME").ok_or(Failure::Failed)?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|_| Failure::Failed)?;
    let stdout = child.stdout.take().expect("piped stdout");
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout.take(MAX_OUTPUT));
        // What the shell startup files print comes before the marker.
        let mut head = Vec::new();
        while !head.windows(MARKER.len()).any(|part| part == MARKER) {
            if !matches!(reader.read_until(0, &mut head), Ok(1..)) {
                return;
            }
        }
        for _ in 0..3 {
            let mut field = Vec::new();
            if !matches!(reader.read_until(0, &mut field), Ok(1..)) {
                return;
            }
            field.pop();
            if send.send(field).is_err() {
                return;
            }
        }
        loop {
            let mut line = Vec::new();
            if !matches!(reader.read_until(b'\n', &mut line), Ok(1..)) || send.send(line).is_err() {
                return;
            }
        }
    });
    let mut session = Session {
        child,
        lines,
        deadline: Instant::now() + limit,
    };
    let mut field = || {
        session
            .line()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or(Failure::Failed)
    };
    let claude_config_dir = field()?;
    let codex_home = field()?;
    if field()?.is_empty() {
        return Err(Failure::Missing);
    }
    Ok(Started {
        session,
        claude_config_dir,
        codex_home,
    })
}

impl Session {
    /// The next line of output, or `None` at its end or at the deadline.
    fn line(&mut self) -> Option<Vec<u8>> {
        let wait = self.deadline.saturating_duration_since(Instant::now());
        self.lines.recv_timeout(wait).ok()
    }

    fn send(&mut self, message: &serde_json::Value) -> Option<()> {
        let input = self.child.stdin.as_mut()?;
        writeln!(input, "{message}")
            .and_then(|()| input.flush())
            .ok()
    }

    /// The first JSON line that `pick` accepts.
    fn answer<T>(&mut self, pick: impl Fn(&serde_json::Value) -> Option<T>) -> Option<T> {
        loop {
            let line = self.line()?;
            if let Some(found) = serde_json::from_slice(&line).ok().and_then(|v| pick(&v)) {
                return Some(found);
            }
        }
    }

    /// Everything the command prints until it ends.
    fn output(&mut self) -> Vec<u8> {
        drop(self.child.stdin.take());
        std::iter::from_fn(|| self.line()).flatten().collect()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The end of its input lets a client finish what it writes.
        drop(self.child.stdin.take());
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: the child leads its own process group and has not been waited for, so the
        // group ID cannot belong to another process.
        unsafe { libc::kill(-(self.child.id() as i32), libc::SIGKILL) };
        let _ = self.child.wait();
    }
}
