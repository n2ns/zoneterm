//! The subscription limits of an AI client, asked of the client itself. ZoneTerm never reads
//! its credentials, and no output of a client is logged or returned.
mod agy;
mod claude;
mod codex;
mod history;
mod model;
mod plans;
mod store;
mod time;

pub use agy::record as agy_status;

use history::History;
use n2n_protocol::{
    CLIENT_PATH,
    usage::{Answer, Client, CostReport, Report, Window},
};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use store::Record;

const MARKER: &[u8] = b"\0n2n-usage\0";
/// Larger output is not a usage report.
const MAX_OUTPUT: u64 = 1 << 20;
const SHELL_LIMIT: Duration = Duration::from_secs(10);
/// How long one call reads session records. The first reading takes several calls.
const READ_LIMIT: Duration = Duration::from_secs(15);
/// How often the figures of the session records are written, in seconds.
const SAVE_INTERVAL: u64 = 30 * 60;
const DAY: u64 = 24 * 60 * 60;

/// The limits of the client, for every window on this host: one of them asks, and the others
/// wait for its answer. The client is asked only when nothing younger than `max_age` seconds is
/// known, and not before the wait after a failure is over.
pub fn query(client: Client, max_age: u64) -> Option<Answer> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let dir = store::dir(&home)?;
    let _lock = store::lock(&dir, client.name())?;
    let history = match client {
        Client::Agy => History::default(),
        _ => added_history(&home, &dir)?,
    };
    let mut record = Record::load(&dir, client);
    match client {
        Client::Claude => {}
        Client::Codex => {
            if let Some(recorded) = codex::recorded(&history) {
                record.recorded(recorded);
            }
        }
        Client::Agy => {
            if let Some(recorded) = agy::Status::load(&dir).and_then(|s| s.asked()) {
                record.recorded(recorded);
            }
        }
    }
    if !record.settled(max_age, now()) {
        let asked = match client {
            Client::Claude => claude::query(max_age),
            Client::Codex => codex::query(),
            Client::Agy => agy::query().into(),
        };
        let signed_in = matches!(asked.report, Report::Ready { .. });
        record.receive(asked, now());
        if client == Client::Agy && signed_in && now() >= record.plan_at + DAY {
            let known = agy::Status::load(&dir).is_some_and(|s| now() < s.at + DAY);
            if !known {
                let _ = agy::ask_plan(&home, &dir);
            }
            // Without an answer the next try is tomorrow too.
            record.plan_at = now();
            if let Some(status) = agy::Status::load(&dir) {
                record.plan = status.plan;
            }
        }
    }
    record.save(&dir, client)?;
    Some(record.answer(client, &history, claude::one_account(&home)))
}

/// Let the current thread wait for the user's work.
fn yield_to_others() {
    // On macOS this would also slow down the clients that the process starts later.
    // SAFETY: no pointers.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::nice(19);
    }
}

/// The figures of the session records for a query, with what was added to them. The first reading
/// and the daily test are left to `usage-costs`, and the query does not wait for them.
fn added_history(home: &Path, dir: &Path) -> Option<History> {
    let history = History::load(dir);
    if !history.complete {
        return Some(history);
    }
    std::thread::scope(|scope| {
        let reading = scope.spawn(|| {
            yield_to_others();
            read_history(home, dir, false, READ_LIMIT)
        });
        reading.join().ok()?
    })
}

/// The figures of the session records, with what was added to them since they were saved. They
/// are large and the window stays open for days, so they are saved only now and then. What was
/// not saved is read again.
fn read_history(home: &Path, dir: &Path, test: bool, limit: Duration) -> Option<History> {
    let _lock = store::lock(dir, "history")?;
    let mut history = History::load(dir);
    if now() >= history.read_at + 60 {
        let first = !history.complete;
        let claude = history::roots(home, ".claude", &["projects"]);
        let codex = history::roots(home, ".codex", &["sessions", "archived_sessions"]);
        let saved_at = history.read_at;
        let added = history.update(&claude, &codex, now(), limit);
        let due = history.complete && history.trust.is_none_or(|t| now() >= t.tested_at + DAY);
        if test && due {
            history.trust = Some(model::test(&history, now()));
        }
        if first || (test && due) || (added && now() >= saved_at + SAVE_INTERVAL) {
            history.save(dir)?;
        }
    }
    Some(history)
}

fn history(limit: Duration) -> Option<History> {
    // Reading must not slow down the user's work.
    // SAFETY: no pointers.
    unsafe { libc::nice(19) };
    let home = PathBuf::from(std::env::var_os("HOME")?);
    read_history(&home, &store::dir(&home)?, true, limit)
}

/// What tasks in `directory` are likely to cost.
pub fn costs(directory: &str) -> Option<CostReport> {
    let history = history(READ_LIMIT)?;
    if !history.complete {
        return Some(CostReport::Reading);
    }
    let costs = model::costs(&history, history::directory_id(directory));
    Some(costs.map_or(CostReport::TooFew, CostReport::Ready))
}

/// Test the prediction of costs on the records of this computer.
pub fn backtest() -> Option<String> {
    Some(model::report(&history(Duration::from_secs(600))?))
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
