//! The usage command of the Antigravity CLI, which starts no conversation and spends no quota.
use super::{now, ready, start, store};
use n2n_protocol::usage::{Report, Window};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fs::File;
use std::io::Read;
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const LIMIT: Duration = Duration::from_secs(45);

/// What a running agy last said in its status line.
#[derive(Serialize, Deserialize)]
pub(super) struct Status {
    pub at: u64,
    pub plan: String,
    /// The limits, encoded.
    report: String,
}

const STATUS: &str = "agy-status.json";
/// agy reports many times a minute.
const STATUS_INTERVAL: u64 = 60;
const PLAN_LIMIT: Duration = Duration::from_secs(20);

impl Status {
    pub(super) fn load(dir: &Path) -> Option<Self> {
        store::read(&dir.join(STATUS))
    }

    pub(super) fn asked(&self) -> Option<store::Asked> {
        Some(store::Asked {
            report: Report::decode(&self.report)?,
            plan: Some(self.plan.clone()),
        })
    }
}

/// Keep the plan and the limits that agy passes to its status line command, and nothing else.
pub fn record(data: &serde_json::Map<String, Value>) {
    let Some(plan) = data.get("plan_tier").and_then(Value::as_str) else {
        return;
    };
    let Some(dir) = std::env::var_os("HOME").and_then(|home| store::dir(home.as_ref())) else {
        return;
    };
    let at = now();
    if plan.is_empty() || Status::load(&dir).is_some_and(|s| at < s.at + STATUS_INTERVAL) {
        return;
    }
    let windows = data.get("quota").map(quota).unwrap_or_default();
    let report = ready(at, windows).encode();
    store::write(
        &dir.join(STATUS),
        &Status {
            at,
            plan: plan.into(),
            report,
        },
    );
}

/// The limits of the status line, such as `gemini-5h`.
fn quota(quota: &Value) -> Vec<Window> {
    let mut windows: Vec<_> = quota
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| {
            let (group, window) = key.rsplit_once('-')?;
            let scope = match group {
                "gemini" => "Gemini",
                "3p" => "Claude/GPT",
                _ => return None,
            };
            Some(Window {
                used: ((1. - value["remaining_fraction"].as_f64()?.clamp(0., 1.)) * 100.) as f32,
                minutes: Some(window_minutes(window)?),
                resets_at: value["reset_time"].as_str().and_then(super::time::parse),
                scope: scope.into(),
            })
        })
        .collect();
    windows.sort_by(|a, b| (&b.scope, a.minutes).cmp(&(&a.scope, b.minutes)));
    windows
}

/// Start agy in a terminal of its own until its first status line, which names the plan. No
/// prompt is sent, so no conversation starts. `agy usage` does not tell the plan.
pub(super) fn ask_plan(home: &Path, dir: &Path) -> Option<()> {
    let server = std::env::current_exe().ok()?;
    let server = server.to_str()?.replace('\'', r"'\''");
    let settings = json!({ "statusLine": {
        "type": "command",
        "command": format!("'{server}' event agy state >/dev/null 2>&1"),
    }});
    let size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let (mut ours, mut theirs) = (0, 0);
    // SAFETY: the pointers are valid, and null ones are allowed.
    let opened = unsafe {
        libc::openpty(
            &mut ours,
            &mut theirs,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            (&raw const size).cast_mut(),
        )
    };
    if opened != 0 {
        return None;
    }
    // SAFETY: openpty returned these descriptors, which nothing else owns. agy must not keep ours.
    let (mut ours, theirs) = unsafe {
        libc::fcntl(ours, libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(theirs, libc::F_SETFD, libc::FD_CLOEXEC);
        (File::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs))
    };
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
    let mut command = Command::new(shell);
    command
        .arg("-ilc")
        .arg(format!(
            r#"export PATH="{}"; exec agy --settings "$1""#,
            n2n_protocol::CLIENT_PATH
        ))
        .args(["n2n-usage", &settings.to_string()])
        .env("TERM", "xterm-256color")
        .current_dir(home)
        .stdin(Stdio::from(theirs.try_clone().ok()?))
        .stdout(Stdio::from(theirs.try_clone().ok()?))
        .stderr(Stdio::from(theirs));
    // SAFETY: both calls are async-signal-safe. They give the child the terminal.
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            libc::ioctl(0, libc::TIOCSCTTY as _, 0);
            Ok(())
        })
    };
    let asked_at = now();
    let mut child = command.spawn().ok()?;
    // The command holds the other side of the terminal, which would never end for the reader.
    drop(command);
    std::thread::spawn(move || {
        let mut screen = [0; 4096];
        while matches!(ours.read(&mut screen), Ok(1..)) {}
    });
    let end = Instant::now() + PLAN_LIMIT;
    let mut found = None;
    while found.is_none() && Instant::now() < end && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(Duration::from_millis(100));
        found = Status::load(dir).filter(|s| s.at >= asked_at).map(|_| ());
    }
    for (signal, wait) in [(libc::SIGTERM, 30), (libc::SIGKILL, 0)] {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        // SAFETY: the child leads its own session and has not been waited for, so the group ID
        // cannot belong to another process.
        unsafe { libc::kill(-(child.id() as i32), signal) };
        for _ in 0..wait {
            if !matches!(child.try_wait(), Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    let _ = child.wait();
    found
}

pub(super) fn query() -> Report {
    // The second form is for older versions.
    for args in [
        &["agy", "usage", "--json"][..],
        &["agy", "-p", "/usage", "--output-format", "json"],
    ] {
        let mut agy = match start(args, LIMIT) {
            Ok(started) => started.session,
            Err(failure) => return failure.into(),
        };
        let Ok(answer) = serde_json::from_slice::<Value>(&agy.output()) else {
            continue;
        };
        if let Some(windows) = parse(&answer) {
            return ready(now(), windows);
        }
        // Only the second form says why it failed.
        if signed_out(&answer) {
            return Report::SignedOut;
        }
    }
    Report::Failed
}

fn signed_out(answer: &Value) -> bool {
    answer["error"]
        .as_str()
        .is_some_and(|error| error.contains("authentication"))
}

/// The windows of every model group, the shorter one first.
fn parse(answer: &Value) -> Option<Vec<Window>> {
    let mut windows = Vec::new();
    for group in answer["command"]["data"]["groups"].as_array()? {
        let scope = group_name(group["name"].as_str().unwrap_or_default());
        let start = windows.len();
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let Some(remaining) = bucket["remaining_fraction"].as_f64() else {
                continue;
            };
            windows.push(Window {
                used: ((1. - remaining.clamp(0., 1.)) * 100.) as f32,
                minutes: bucket["window"].as_str().and_then(window_minutes),
                resets_at: bucket["reset_time"].as_str().and_then(super::time::parse),
                scope: scope.clone(),
            });
        }
        windows[start..].sort_by_key(|w| w.minutes.unwrap_or(u32::MAX));
    }
    Some(windows)
}

fn group_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("argon") {
        "Argon".into()
    } else if lower.contains("gemini") {
        "Gemini".into()
    } else if lower.contains("claude") || lower.contains("gpt") {
        "Claude/GPT".into()
    } else {
        name.trim_end_matches(" Models").into()
    }
}

fn window_minutes(window: &str) -> Option<u32> {
    match window {
        "weekly" => Some(7 * 1440),
        "daily" => Some(1440),
        _ => {
            let (count, unit) = window.split_at_checked(window.len().checked_sub(1)?)?;
            let unit = match unit {
                "m" => 1,
                "h" => 60,
                "d" => 1440,
                _ => return None,
            };
            count.parse::<u32>().ok()?.checked_mul(unit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_limits_of_the_status_line() {
        let windows = quota(&json!({
            "3p-weekly": { "remaining_fraction": 1 },
            "gemini-weekly": { "remaining_fraction": 0.5, "reset_time": "1970-01-01T01:00:00Z" },
            "gemini-5h": { "remaining_fraction": 0.25 },
        }));
        let order: Vec<_> = windows
            .iter()
            .map(|w| (w.scope.as_str(), w.minutes, w.used))
            .collect();
        assert_eq!(
            order,
            [
                ("Gemini", Some(300), 75.),
                ("Gemini", Some(10080), 50.),
                ("Claude/GPT", Some(10080), 0.),
            ]
        );
    }

    #[test]
    fn reads_the_windows_of_each_group() {
        let answer = json!({ "command": { "data": { "groups": [
            { "name": "Gemini Models", "buckets": [
                { "window": "weekly", "remaining_fraction": 0.5 },
                { "window": "5h", "remaining_fraction": 0.25, "reset_time": "1970-01-01T01:00:00Z" },
            ]},
            { "name": "Claude and GPT models", "buckets": [{ "remaining_fraction": 1 }] },
        ]}}});
        let windows = parse(&answer).unwrap();
        assert_eq!(windows.len(), 3);
        assert_eq!((windows[0].used, windows[0].minutes), (75., Some(300)));
        assert_eq!(windows[0].resets_at, Some(3600));
        assert_eq!(windows[2].scope, "Claude/GPT");
        let error = json!({ "status": "ERROR", "error": "authentication failed or timed out" });
        assert_eq!(parse(&error), None);
        assert!(signed_out(&error));
    }
}
