//! What the user's turns with Claude Code and Codex have cost, read from the session records of
//! the clients. Only numbers and hashes are kept, never text or paths.
use super::{plans, store, time};
use serde::de::{IgnoredAny, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const DAY: u64 = 24 * 60 * 60;
/// Older turns are forgotten.
const KEPT: u64 = 30 * DAY;
const FILE: &str = "history.json";
/// A longer pause ends a task, and a turn that a client resumes by itself.
pub(super) const PAUSE: u64 = 60 * 60;
/// A later record may report a slightly moved reset time.
pub(super) const RESET_GRACE: u64 = 10 * 60;

/// One prompt and the work on it, or the work of a subagent.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub(super) struct Turn {
    pub codex: bool,
    pub session: u64,
    /// The repository or else the directory, 0 for temporary ones.
    pub directory: u64,
    pub start: u64,
    pub end: u64,
    pub usd: f64,
    pub subagent: bool,
    /// When the weekly limit that paid for it is reset, if the record tells.
    pub resets_at: u64,
}

/// How far a file has been read, and what its next lines continue.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Progress {
    offset: u64,
    seen: u64,
    directory: Option<u64>,
    session: u64,
    subagent: bool,
    /// The index of the current turn.
    turn: Option<usize>,
    /// The last messages of Claude Code, which repeats them with a later usage.
    recent: Vec<(u64, f64)>,
    /// The totals and the model of Codex.
    totals: Option<[u64; 3]>,
    model: String,
    resets_at: u64,
}

/// A weekly limit of Codex as its records show it.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub(super) struct Week {
    pub plan: String,
    pub resets_at: u64,
    pub minutes: u32,
    pub low: f64,
    pub high: f64,
    pub usd: f64,
    pub seen: u64,
    /// The limits of the last record: percentage used, minutes and reset.
    pub limits: Vec<(f64, u32, u64)>,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct History {
    pub turns: Vec<Turn>,
    pub weeks: Vec<Week>,
    /// By the hash of the name, which holds the ID of the session. Files move to an archive, and
    /// several accounts can hold copies.
    files: BTreeMap<u64, Progress>,
    /// The hashes of the messages of each day. A resumed session copies its messages.
    messages: BTreeMap<u64, HashSet<u64>>,
    /// Whether every record has been read once.
    pub complete: bool,
    pub read_at: u64,
    pub trust: Option<super::model::Trust>,
}

pub(super) fn hash(text: &str) -> u64 {
    u64::from_le_bytes(Sha256::digest(text)[..8].try_into().expect("8 bytes"))
}

/// The main working tree of the repository that holds `directory`, or the directory itself.
pub(super) fn repository(directory: &str) -> PathBuf {
    let directory = Path::new(directory);
    for root in directory.ancestors() {
        let git = root.join(".git");
        if git.is_file()
            && let Ok(link) = std::fs::read_to_string(&git)
            && let Some((main, _)) = link
                .trim()
                .trim_start_matches("gitdir:")
                .trim()
                .split_once("/.git/worktrees/")
        {
            return main.into();
        }
        if git.exists() {
            return root.into();
        }
    }
    directory.into()
}

pub(super) fn directory_id(directory: &str) -> u64 {
    let temporary = [
        "/tmp",
        "/private/tmp",
        "/var/folders",
        "/private/var/folders",
    ];
    if temporary
        .iter()
        .any(|t| Path::new(directory).starts_with(t))
    {
        0
    } else {
        hash(&repository(directory).to_string_lossy())
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Usage {
    input_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
    cache_creation: Option<CacheCreation>,
    output_tokens: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CacheCreation {
    ephemeral_1h_input_tokens: Option<u64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Message {
    id: Option<String>,
    model: Option<String>,
    usage: Option<Usage>,
    content: Prompt,
}

/// Whether the content of a message holds text, and not only the results of tools.
#[derive(Default)]
struct Prompt(bool);

impl<'de> Deserialize<'de> for Prompt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Content;
        impl<'de> Visitor<'de> for Content {
            type Value = Prompt;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("the content of a message")
            }
            fn visit_str<E>(self, _: &str) -> Result<Prompt, E> {
                Ok(Prompt(true))
            }
            fn visit_unit<E>(self) -> Result<Prompt, E> {
                Ok(Prompt(false))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<Prompt, A::Error> {
                #[derive(Deserialize)]
                struct Part {
                    #[serde(rename = "type", default)]
                    kind: String,
                }
                let mut text = false;
                while let Some(part) = parts.next_element::<Part>()? {
                    text |= part.kind == "text";
                }
                Ok(Prompt(text))
            }
        }
        deserializer.deserialize_any(Content)
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct ClaudeLine {
    #[serde(rename = "type")]
    kind: String,
    timestamp: Option<String>,
    cwd: Option<String>,
    session_id: Option<String>,
    is_meta: Option<bool>,
    is_sidechain: Option<bool>,
    message: Option<Message>,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
struct Totals {
    input_tokens: u64,
    cached_input_tokens: u64,
    output_tokens: u64,
}

#[derive(Deserialize)]
struct Info {
    total_token_usage: Option<Totals>,
    last_token_usage: Option<Totals>,
}

#[derive(Deserialize, Clone, Copy)]
struct Limit {
    used_percent: f64,
    window_minutes: Option<u32>,
    resets_at: Option<u64>,
}

#[derive(Deserialize)]
struct Limits {
    limit_id: Option<String>,
    primary: Option<Limit>,
    secondary: Option<Limit>,
    plan_type: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CodexPayload {
    #[serde(rename = "type")]
    kind: Option<String>,
    id: Option<String>,
    cwd: Option<String>,
    source: Option<Source>,
    model: Option<String>,
    info: Option<Info>,
    rate_limits: Option<Limits>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Source {
    Subagent { subagent: Subagent },
    Other(IgnoredAny),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Subagent {
    Spawned { thread_spawn: Spawn },
    Other(IgnoredAny),
}

#[derive(Deserialize)]
struct Spawn {
    parent_thread_id: Option<String>,
}

#[derive(Deserialize)]
struct CodexLine {
    #[serde(rename = "type", default)]
    kind: String,
    timestamp: Option<String>,
    #[serde(default)]
    payload: CodexPayload,
}

fn contains(line: &[u8], part: &str) -> bool {
    line.windows(part.len()).any(|w| w == part.as_bytes())
}

impl History {
    pub(super) fn load(dir: &Path) -> Self {
        store::read(&dir.join(FILE)).unwrap_or_default()
    }

    pub(super) fn save(&self, dir: &Path) -> Option<()> {
        store::write(&dir.join(FILE), self)
    }

    /// Forget old turns. Files that continue one of them start a new one.
    fn prune(&mut self, now: u64) {
        let oldest = now.saturating_sub(KEPT);
        let mut moved = Vec::with_capacity(self.turns.len());
        let mut kept = 0;
        for turn in &self.turns {
            moved.push((turn.end >= oldest).then_some(kept));
            kept += usize::from(turn.end >= oldest);
        }
        self.turns.retain(|t| t.end >= oldest);
        self.weeks.retain(|w| w.seen >= oldest);
        self.messages.retain(|day, _| *day >= oldest / DAY);
        self.files.retain(|_, file| file.seen >= oldest);
        for file in self.files.values_mut() {
            file.turn = file.turn.and_then(|at| moved[at]);
        }
    }

    /// Read what was added to the records, for at most `limit`. Returns whether there was anything.
    pub(super) fn update(
        &mut self,
        claude: &[PathBuf],
        codex: &[PathBuf],
        now: u64,
        limit: Duration,
    ) -> bool {
        let mut added = false;
        let end = Instant::now() + limit;
        self.prune(now);
        let mut files = Vec::new();
        for (roots, is_codex) in [(claude, false), (codex, true)] {
            let mut seen = HashSet::new();
            for root in roots {
                find(
                    root,
                    is_codex,
                    now.saturating_sub(KEPT),
                    &mut seen,
                    &mut files,
                );
            }
        }
        // The original of a copied message comes before the copy.
        files.sort();
        for (_, path, id, size, is_codex) in files {
            let mut progress = self.files.remove(&id).unwrap_or_default();
            progress.seen = now;
            if progress.offset < size {
                added = true;
                let finished = self.read(&path, &mut progress, is_codex, end);
                self.files.insert(id, progress);
                if finished.is_none() {
                    return added;
                }
            } else {
                self.files.insert(id, progress);
            }
        }
        self.complete = true;
        self.read_at = now;
        added
    }

    /// `None` when the time is up. A file that cannot be read is skipped.
    fn read(&mut self, path: &Path, file: &mut Progress, codex: bool, end: Instant) -> Option<()> {
        let Ok(mut source) = File::open(path) else {
            return Some(());
        };
        if source.seek(SeekFrom::Start(file.offset)).is_err() {
            return Some(());
        }
        if file.offset == 0 {
            file.subagent = !codex && path.components().any(|c| c.as_os_str() == "subagents");
        }
        let mut reader = BufReader::with_capacity(1 << 16, source);
        let mut line = Vec::new();
        let mut count = 0u32;
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line).unwrap_or(0);
            // The client is still writing a line without an end.
            if read == 0 || line.last() != Some(&b'\n') {
                return Some(());
            }
            file.offset += read as u64;
            if codex {
                self.codex_line(&line, file);
            } else {
                self.claude_line(&line, file);
            }
            count += 1;
            if count.is_multiple_of(64) && Instant::now() >= end {
                return None;
            }
        }
    }

    fn begin(&mut self, file: &mut Progress, codex: bool, at: u64) {
        file.turn = Some(self.turns.len());
        self.turns.push(Turn {
            codex,
            session: file.session,
            directory: file.directory.unwrap_or_default(),
            start: at,
            end: at,
            usd: 0.,
            subagent: file.subagent,
            resets_at: 0,
        });
    }

    fn spend(&mut self, file: &mut Progress, codex: bool, at: u64, usd: f64) {
        if file
            .turn
            .is_none_or(|turn| at > self.turns[turn].end + PAUSE)
        {
            self.begin(file, codex, at);
        }
        let turn = &mut self.turns[file.turn.expect("a turn was begun")];
        turn.usd += usd;
        turn.end = turn.end.max(at);
        if file.resets_at > 0 {
            turn.resets_at = file.resets_at;
        }
    }

    fn claude_line(&mut self, line: &[u8], file: &mut Progress) {
        if !contains(line, "\"usage\"") && !contains(line, "\"type\":\"user\"") {
            return;
        }
        let Ok(line) = serde_json::from_slice::<ClaudeLine>(line) else {
            return;
        };
        let Some(at) = line.timestamp.as_deref().and_then(time::parse) else {
            return;
        };
        if let (None, Some(cwd)) = (file.directory, &line.cwd) {
            file.directory = Some(directory_id(cwd));
            file.session = hash(line.session_id.as_deref().unwrap_or_default());
        }
        let message = line.message.unwrap_or_default();
        if line.kind == "user" {
            let prompt = message.content.0
                && line.is_meta != Some(true)
                && line.is_sidechain != Some(true)
                && !file.subagent;
            if prompt {
                self.begin(file, false, at);
            }
            return;
        }
        let (Some(id), Some(usage), "assistant") = (message.id, message.usage, line.kind.as_str())
        else {
            return;
        };
        let Some(price) = plans::price(message.model.as_deref().unwrap_or_default()) else {
            return;
        };
        let hour = usage
            .cache_creation
            .and_then(|c| c.ephemeral_1h_input_tokens)
            .unwrap_or(0);
        let tokens = [
            usage.input_tokens.unwrap_or(0),
            usage.cache_read_input_tokens.unwrap_or(0),
            usage
                .cache_creation_input_tokens
                .unwrap_or(0)
                .saturating_sub(hour),
            hour,
            usage.output_tokens.unwrap_or(0),
        ];
        let usd = cost(tokens, price);
        let id = hash(&id);
        if let Some(known) = file.recent.iter_mut().find(|(known, _)| *known == id) {
            let more = usd - known.1;
            known.1 = usd;
            self.spend(file, false, at, more);
            return;
        }
        if self.messages.values().any(|day| day.contains(&id)) {
            return;
        }
        self.messages.entry(at / DAY).or_default().insert(id);
        if file.recent.len() == 8 {
            file.recent.remove(0);
        }
        file.recent.push((id, usd));
        self.spend(file, false, at, usd);
    }

    fn codex_line(&mut self, line: &[u8], file: &mut Progress) {
        // These are near the start of a line. What follows can be long.
        let head = &line[..line.len().min(400)];
        if ![
            "session_meta",
            "turn_context",
            "token_count",
            "user_message",
        ]
        .iter()
        .any(|kind| contains(head, kind))
        {
            return;
        }
        let Ok(CodexLine {
            kind,
            timestamp,
            payload,
        }) = serde_json::from_slice(line)
        else {
            return;
        };
        let Some(at) = timestamp.as_deref().and_then(time::parse) else {
            return;
        };
        match (kind.as_str(), payload.kind.as_deref()) {
            ("session_meta", _) if file.directory.is_none() => {
                file.directory = Some(directory_id(payload.cwd.as_deref().unwrap_or("/tmp")));
                let mut session = payload.id.unwrap_or_default();
                if let Some(Source::Subagent { subagent }) = payload.source {
                    file.subagent = true;
                    if let Subagent::Spawned { thread_spawn } = subagent
                        && let Some(parent) = thread_spawn.parent_thread_id
                    {
                        session = parent;
                    }
                }
                file.session = hash(&session);
            }
            ("turn_context", _) => file.model = payload.model.unwrap_or_default(),
            (_, Some("user_message")) => self.begin(file, true, at),
            (_, Some("token_count")) => {
                let usd = payload.info.map_or(0., |info| file.codex_usd(&info));
                // A single model can have limits of its own.
                if let Some(limits) = payload.rate_limits
                    && limits.limit_id.as_deref().is_none_or(|id| id == "codex")
                {
                    let windows: Vec<_> = [limits.primary, limits.secondary]
                        .into_iter()
                        .flatten()
                        .filter_map(|w| Some((w.used_percent, w.window_minutes?, w.resets_at?)))
                        .collect();
                    if let Some(longest) = windows.iter().max_by_key(|w| w.1) {
                        file.resets_at = longest.2;
                        self.week(limits.plan_type.unwrap_or_default(), windows, usd, at);
                    }
                }
                self.spend(file, true, at, usd);
            }
            _ => {}
        }
    }

    fn week(&mut self, plan: String, limits: Vec<(f64, u32, u64)>, usd: f64, at: u64) {
        let Some(&(used, minutes, resets_at)) = limits.iter().max_by_key(|w| w.1) else {
            return;
        };
        match self
            .weeks
            .iter_mut()
            .find(|w| w.plan == plan && w.resets_at.abs_diff(resets_at) <= RESET_GRACE)
        {
            Some(week) => {
                week.low = week.low.min(used);
                week.high = week.high.max(used);
                week.usd += usd;
                if at >= week.seen {
                    week.seen = at;
                    week.limits = limits;
                }
            }
            None => self.weeks.push(Week {
                plan,
                resets_at,
                minutes,
                low: used,
                high: used,
                usd,
                seen: at,
                limits,
            }),
        }
    }

    /// What this computer spent with the client from `start` to `end`. A limit of Codex is told
    /// from those of other accounts by its reset.
    pub(super) fn spent(&self, codex: bool, resets_at: u64, start: u64, end: u64) -> f64 {
        self.turns
            .iter()
            .filter(|t| t.codex == codex && t.end > start && t.start < end)
            .filter(|t| !codex || t.resets_at.abs_diff(resets_at) <= RESET_GRACE)
            .map(|t| {
                let length = t.end.saturating_sub(t.start).max(1) as f64;
                let inside = t.end.min(end).saturating_sub(t.start.max(start)).max(1) as f64;
                t.usd * (inside / length).min(1.)
            })
            .sum()
    }
}

fn cost(tokens: [u64; 5], price: [f64; 5]) -> f64 {
    tokens
        .iter()
        .zip(price)
        .map(|(n, usd)| *n as f64 * usd)
        .sum::<f64>()
        / 1e6
}

impl Progress {
    /// What was used since the last totals. A resumed session starts with the totals of the
    /// earlier one.
    fn codex_usd(&mut self, info: &Info) -> f64 {
        let Some(t) = info.total_token_usage else {
            return 0.;
        };
        let now = [t.input_tokens, t.cached_input_tokens, t.output_tokens];
        let used = match self.totals.replace(now) {
            Some(before) if now[0] >= before[0] => {
                [0, 1, 2].map(|i| now[i].saturating_sub(before[i]))
            }
            _ => {
                let last = info.last_token_usage.unwrap_or_default();
                [
                    last.input_tokens,
                    last.cached_input_tokens,
                    last.output_tokens,
                ]
            }
        };
        plans::price(&self.model).map_or(0., |price| {
            cost(
                [used[0].saturating_sub(used[1]), used[1], 0, 0, used[2]],
                price,
            )
        })
    }
}

type Found = (u64, PathBuf, u64, u64, bool);

/// The records below `path` that changed after `oldest`. Directories that several accounts share
/// through links count once.
fn find(
    path: &Path,
    codex: bool,
    oldest: u64,
    seen: &mut HashSet<(u64, u64)>,
    files: &mut Vec<Found>,
) {
    let Ok(meta) = std::fs::metadata(path) else {
        return;
    };
    if meta.is_dir() {
        if seen.insert((meta.dev(), meta.ino()))
            && let Ok(entries) = std::fs::read_dir(path)
        {
            for entry in entries.flatten() {
                find(&entry.path(), codex, oldest, seen, files);
            }
        }
    } else if path.extension().is_some_and(|e| e == "jsonl")
        && meta.mtime() as u64 >= oldest
        && let Some(name) = path.file_name()
    {
        let id = hash(&name.to_string_lossy());
        files.push((meta.mtime() as u64, path.into(), id, meta.size(), codex));
    }
}

/// The record directories of every account in the home.
pub(super) fn roots(home: &Path, prefix: &str, parts: &[&str]) -> Vec<PathBuf> {
    let mut clients: Vec<PathBuf> = std::fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path())
        .collect();
    clients.sort();
    clients
        .iter()
        .flat_map(|dir| parts.iter().map(move |part| dir.join(part)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const PROMPT: &str = r#"{"type":"user","timestamp":"2027-01-01T10:00:00Z","cwd":"/work/a","sessionId":"s","message":{"content":"hi"}}"#;

    fn reply(id: &str, minute: u32, output: u32) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"2027-01-01T10:{minute:02}:00Z","cwd":"/work/a","sessionId":"s","message":{{"id":"{id}","model":"claude-opus-5-6","content":[],"usage":{{"input_tokens":0,"output_tokens":{output}}}}}}}"#
        )
    }

    fn codex(minute: u32, total: u32, used: u32) -> String {
        format!(
            r#"{{"type":"event_msg","timestamp":"2027-01-01T11:{minute:02}:00Z","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":0,"output_tokens":{total}}},"last_token_usage":{{"output_tokens":100}}}},"rate_limits":{{"plan_type":"prolite","primary":{{"used_percent":{used},"window_minutes":10080,"resets_at":1800000000}}}}}}}}"#
        )
    }

    fn update(history: &mut History, home: &Path) {
        let claude = roots(home, ".claude", &["projects"]);
        let codex = roots(home, ".codex", &["sessions"]);
        let now = time::parse("2027-01-02T00:00:00Z").unwrap();
        history.update(&claude, &codex, now, Duration::from_secs(60));
    }

    #[test]
    fn added_lines_give_the_same_as_reading_everything() {
        let home = tempfile::tempdir().unwrap();
        let claude = home.path().join(".claude/projects/p");
        let sessions = home.path().join(".codex/sessions");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::create_dir_all(&sessions).unwrap();
        // Another account shares the records through a link.
        std::fs::create_dir(home.path().join(".claude-b")).unwrap();
        std::os::unix::fs::symlink(
            home.path().join(".claude/projects"),
            home.path().join(".claude-b/projects"),
        )
        .unwrap();
        let meta = r#"{"type":"session_meta","timestamp":"2027-01-01T11:00:00Z","payload":{"id":"c","cwd":"/work/b","source":"cli"}}
{"type":"turn_context","timestamp":"2027-01-01T11:00:00Z","payload":{"model":"gpt-6.3-astra"}}"#;
        let mut log = File::create(claude.join("s.jsonl")).unwrap();
        let mut rollout = File::create(sessions.join("c.jsonl")).unwrap();
        let mut stepwise = History::default();
        // The reply is repeated with its final usage, and the last line has no end yet.
        write!(
            log,
            "{PROMPT}\n{}\n{}",
            reply("m1", 1, 10),
            reply("m1", 2, 1000)
        )
        .unwrap();
        write!(rollout, "{meta}\n{}\n", codex(1, 5000, 10)).unwrap();
        update(&mut stepwise, home.path());
        write!(log, "\n{PROMPT}\n{}\n", reply("m2", 30, 500)).unwrap();
        writeln!(rollout, "{}", codex(9, 5400, 16)).unwrap();
        update(&mut stepwise, home.path());
        // A resumed session copies its messages.
        std::fs::write(
            claude.join("t.jsonl"),
            format!("{}\n", reply("m2", 30, 500)),
        )
        .unwrap();
        update(&mut stepwise, home.path());

        let mut whole = History::default();
        update(&mut whole, home.path());
        // The files were read in another order.
        for history in [&mut stepwise, &mut whole] {
            history.turns.sort_by_key(|t| (t.codex, t.start, t.end));
        }
        assert_eq!(stepwise.turns, whole.turns);
        assert!(whole.complete);
        let usd: Vec<_> = whole.turns.iter().map(|t| (t.usd * 1e4).round()).collect();
        // 1000 and 500 tokens of Opus, and 100 and 400 of Astra.
        assert_eq!(usd, [200., 100., 200.]);
        let week = &whole.weeks[0];
        assert_eq!((week.low, week.high, whole.weeks.len()), (10., 16., 1));
        let (start, end) = (whole.turns[2].start, whole.turns[2].end);
        assert!(whole.spent(true, 1_800_000_060, start, end) > 0.019);
        assert_eq!(whole.spent(true, 1_900_000_000, start, end), 0.);
    }

    #[test]
    fn a_worktree_belongs_to_its_repository() {
        let root = tempfile::tempdir().unwrap();
        let (main, tree) = (root.path().join("main"), root.path().join("tree"));
        std::fs::create_dir_all(main.join(".git")).unwrap();
        std::fs::create_dir_all(tree.join("src")).unwrap();
        let link = format!("gitdir: {}/.git/worktrees/tree\n", main.display());
        std::fs::write(tree.join(".git"), link).unwrap();
        assert_eq!(repository(tree.join("src").to_str().unwrap()), main);
        assert_eq!(directory_id("/tmp/x"), 0);
    }
}
