//! Signed reports to ZoneTerm on the PTY, and the foreground monitor of one launch shell.
use crate::proc;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use regex::bytes::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// `body:` and the SHA-256 of `body:key`, which ZoneTerm checks against the PTY's key.
pub fn sign(body: &str, key: &str) -> String {
    let digest = Sha256::digest(format!("{body}:{key}").as_bytes());
    let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
    format!("{body}:{hex}")
}

/// Print a report signed with the PTY key. Without a key, ZoneTerm would not trust it.
pub fn report(osc: u32, body: &str, key: &str) {
    if key.is_empty() {
        return;
    }
    let mut out = std::io::stdout().lock();
    let _ = write!(out, "\x1b]{osc};{}\x07", sign(body, key));
    let _ = out.flush();
}

/// The private directory of one PTY, created by the launch script.
pub fn private_dir(dir: &str) -> bool {
    dir.strip_prefix("/tmp/n2n-ai.")
        .is_some_and(|name| name.len() == 10 && name.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// What the monitor watches: the launch shell, its private directory and mode, the files and
/// directories to remove from that directory, and each client's process name pattern.
pub struct Monitor {
    pub shell: i64,
    pub dir: String,
    pub mode: String,
    pub files: Vec<String>,
    pub dirs: Vec<String>,
    pub clients: Vec<(String, Regex)>,
}

static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

impl Monitor {
    /// Parse `SHELL DIR MODE FILES DIRS CLIENT=PATTERN...`, where FILES and DIRS are
    /// space-separated.
    pub fn parse(args: &[String]) -> Option<Self> {
        let [shell, dir, mode, files, dirs, clients @ ..] = args else {
            return None;
        };
        let words = |list: &str| list.split_whitespace().map(str::to_owned).collect();
        let clients = clients
            .iter()
            .map(|client| {
                let (name, pattern) = client.split_once('=')?;
                // Like Perl's `$`, also before a final newline.
                let pattern = Regex::new(&format!(r"(?-u)(?:^|/)(?:{pattern})\n?\z")).ok()?;
                Some((name.to_owned(), pattern))
            })
            .collect::<Option<_>>()?;
        Some(Self {
            shell: shell.parse().ok()?,
            dir: dir.clone(),
            mode: mode.clone(),
            files: words(files),
            dirs: words(dirs),
            clients,
        })
    }

    fn foreground(&self, pid: i64) -> String {
        if pid <= 0 {
            return String::new();
        }
        let args = proc::args(pid).unwrap_or_default();
        let mut name = args.first().cloned().unwrap_or_default();
        static NODE: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r"(?-u)(?:^|/)node(?:js)?\n?\z").unwrap());
        if NODE.is_match(&name) {
            name = args.get(1).cloned().unwrap_or_default();
        }
        self.clients
            .iter()
            .find(|(_, pattern)| pattern.is_match(&name))
            .map(|(client, _)| client.clone())
            .unwrap_or_default()
    }

    /// Report the foreground client and the shell directory until the shell exits, then
    /// remove the private directory.
    pub fn run(&self) {
        // SAFETY: the handlers only store to an atomic.
        unsafe {
            libc::signal(libc::SIGHUP, stop as *const () as libc::sighandler_t);
            libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
            libc::signal(libc::SIGINT, libc::SIG_IGN);
            libc::signal(libc::SIGQUIT, libc::SIG_IGN);
        }
        let key = std::env::var("N2N_PTY_TOKEN").unwrap_or_default();
        let foreground_group = || {
            // SAFETY: no pointers.
            i64::from(unsafe { libc::tcgetpgrp(1) })
        };
        if self.mode == "--agent" {
            report(7504, &format!("launcher={}", self.shell), &key);
        }
        let mut codex = Codex {
            reported: "0:".into(),
        };
        let (mut last, mut cwd, mut last_pid, mut next_check) = (String::new(), Vec::new(), 0, 0);
        // SAFETY: no pointers.
        while !STOP.load(Ordering::Relaxed) && i64::from(unsafe { libc::getppid() }) == self.shell {
            let pid = foreground_group();
            // PID changes are checked every tick. Avoid repeatedly opening the same command
            // line while an AI program owns the terminal.
            let mut agent = last.clone();
            let check = pid != last_pid || {
                next_check -= 1;
                next_check < 0
            };
            if check {
                agent = if pid == self.shell {
                    String::new()
                } else {
                    self.foreground(pid)
                };
                if foreground_group() != pid {
                    continue;
                }
                next_check = if agent.is_empty() { 0 } else { 4 };
            }
            // A command chain may replace an AI with the same executable without the monitor
            // ever sampling the shell in between.
            if agent != last || (!agent.is_empty() && pid != last_pid) {
                let body = if agent.is_empty() {
                    // Ctrl+Z returns to the shell without ending the client.
                    let stopped = proc::stat(last_pid).is_some_and(|stat| stat.stopped);
                    if stopped { "stopped:" } else { "fg:" }.to_owned()
                } else {
                    format!("fg:{agent}:{pid}")
                };
                report(7506, &body, &key);
                last = agent.clone();
            } else if let Some(path) = proc::cwd(self.shell)
                // Report the shell directory, never a temporary directory of a subprocess.
                && path != cwd
                && !path.iter().any(|b| *b < 0x20 || *b == 0x7f)
            {
                report(7506, &format!("cwd:{}", STANDARD.encode(&path)), &key);
                cwd = path;
            }
            last_pid = pid;
            if check {
                codex.poll(if agent == "codex" { pid } else { 0 }, self, &key);
            }
            std::thread::sleep(Duration::from_millis(350));
        }
        self.clean_up();
    }

    fn clean_up(&self) {
        if !private_dir(&self.dir) {
            return;
        }
        let dir = std::path::Path::new(&self.dir);
        for file in ["event", "token"]
            .iter()
            .copied()
            .chain(self.files.iter().map(String::as_str))
        {
            let _ = std::fs::remove_file(dir.join(file));
        }
        for sub in &self.dirs {
            let _ = std::fs::remove_dir(dir.join(sub));
        }
        let _ = std::fs::remove_dir(dir);
    }
}

/// The Codex thread of the foreground Codex, reported when it changes. Never enumerate other
/// terminals or look for the most recently written conversation.
struct Codex {
    reported: String,
}

impl Codex {
    fn poll(&mut self, pid: i64, monitor: &Monitor, key: &str) {
        if key.is_empty() || (pid == 0 && self.reported == "0:") {
            return;
        }
        let id = if pid != 0 {
            codex_thread(pid, &monitor.dir)
        } else {
            String::new()
        };
        let body = format!("{pid}:{id}");
        if self.reported == body {
            return;
        }
        // SAFETY: no pointers.
        if pid != 0 && i64::from(unsafe { libc::tcgetpgrp(1) }) != pid {
            return;
        }
        report(7503, &body, key);
        self.reported = body;
    }
}

/// Match the exact device and inode of the thread writer lock file to the foreground process.
/// See `proc::held_files` for what each system reports.
fn codex_thread(pid: i64, dir: &str) -> String {
    use std::os::unix::fs::MetadataExt;
    let owned: HashSet<_> = proc::held_files(pid).into_iter().collect();
    if owned.is_empty() {
        return String::new();
    }
    let home = match std::env::var("CODEX_HOME") {
        Ok(home) if !home.is_empty() && home != "0" => home,
        _ => format!("{}/.codex", std::env::var("HOME").unwrap_or_default()),
    };
    let home = std::path::Path::new(&home);
    let root = home.join("thread-writer-locks");
    let Ok(files) = std::fs::read_dir(&root) else {
        return String::new();
    };
    let mut ids = Vec::new();
    for file in files.flatten() {
        let name = file.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".lock")) else {
            continue;
        };
        if id.len() != 36
            || !id
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
        {
            continue;
        }
        if let Ok(info) = std::fs::symlink_metadata(file.path())
            && info.file_type().is_file()
            && owned.contains(&(info.dev(), info.ino()))
        {
            ids.push(id.to_owned());
        }
    }
    if ids.len() == 1 {
        return ids.remove(0);
    }
    // A trusted hook may disambiguate a side chat or a previous thread.
    if !dir.is_empty()
        && let Ok(record) = std::fs::read_to_string(std::path::Path::new(dir).join("codex.id"))
    {
        let record = record.split_inclusive('\n').next().unwrap_or("");
        if let Some(id) = ids.iter().find(|id| record == format!("{pid}:{id}")) {
            return id.clone();
        }
    }
    crate::session::codex_root(home, &ids).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_like_the_perl_monitor() {
        // printf 'fg:claude:42:key' | sha256sum
        assert_eq!(
            sign("fg:claude:42", "key"),
            "fg:claude:42:8fe9b69eb11924b731c4991ebc8ac391e19b3914fc342f42da9348bd7fe602ce"
        );
    }

    #[test]
    fn client_patterns_match_like_perl() {
        let args: Vec<String> = [
            "1",
            "/tmp/n2n-ai.abcdefghij",
            "--agent",
            "codex.id",
            "zsh",
            r"codex=codex(?:\.js|-[^/]*-linux-[^/]*)?",
            r"claude=(?:claude(?:\.js)?|claude-code/cli\.js|claude/versions/[\d.]+)",
        ]
        .map(str::to_owned)
        .into();
        let monitor = Monitor::parse(&args).unwrap();
        let find = |name: &[u8]| {
            monitor
                .clients
                .iter()
                .find(|(_, p)| p.is_match(name))
                .map(|(c, _)| c.as_str())
        };
        assert_eq!(find(b"/usr/bin/codex"), Some("codex"));
        assert_eq!(find(b"codex-x86_64-unknown-linux-musl"), Some("codex"));
        assert_eq!(
            find(b"/home/u/.local/share/claude/versions/2.1.3"),
            Some("claude")
        );
        assert_eq!(
            find(b"/lib/node_modules/@anthropic-ai/claude-code/cli.js"),
            Some("claude")
        );
        assert_eq!(find(b"claude\n"), Some("claude"));
        assert_eq!(find(b"notcodex"), None);
        assert_eq!(find(b"codex/other"), None);
        assert_eq!(monitor.files, ["codex.id"]);
        assert_eq!(monitor.dirs, ["zsh"]);
        assert!(private_dir("/tmp/n2n-ai.abcdefghij"));
        assert!(!private_dir("/tmp/n2n-ai.abc/efghij"));
    }
}
