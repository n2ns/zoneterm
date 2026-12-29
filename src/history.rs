use crate::{Agent, SessionId, Status, Tab, session::LaunchPolicy, settings};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use zoneterm_engine::host::Host;

pub(crate) const FILE: &str = "ai-history.json";
type FileData = BTreeMap<String, Vec<Conversation>>;
type Snapshot = BTreeMap<String, Vec<Conversation<serde_json::Value>>>;
type Open = HashSet<(&'static str, SessionId)>;
type WriterSlot = Arc<Mutex<Option<Sender<()>>>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Conversation<Id = SessionId> {
    pub agent: Agent,
    pub id: Id,
    /// Older entries and sessions started at their project root use the cwd.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root: Option<String>,
    pub directory: String,
    pub title: String,
    /// Whether ZoneTerm started the client with automatic approval. Older entries do not say, so
    /// they resume without it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_approve: bool,
}

impl Conversation {
    pub fn project_root(&self) -> &str {
        self.root.as_deref().unwrap_or(&self.directory)
    }

    fn key(&self) -> (&'static str, SessionId) {
        (self.agent.command(), self.id.clone())
    }

    fn valid(&self) -> bool {
        let path =
            |s: &str| s.starts_with('/') && !s.starts_with("//") && !s.contains(char::is_control);
        self.id.valid_for(self.agent)
            && path(&self.directory)
            && self
                .root
                .as_deref()
                .is_none_or(|root| root == "~" || path(root))
    }
}

#[derive(Default)]
pub(crate) struct History {
    host: Host,
    entries: Vec<Conversation>,
    local: Arc<Mutex<LocalEdits>>,
    sender: WriterSlot,
    writer: Option<JoinHandle<()>>,
}

// Keep edits visible across incoming snapshots while the background writer coalesces
// them. The mutex never covers file I/O.
#[derive(Default)]
struct LocalEdits {
    pending: Vec<Conversation>,
    revision: u64,
    retention: Retention,
}

/// What the shared list keeps when it is saved.
#[derive(Clone, Default)]
struct Retention {
    limit: Option<usize>,
    /// The sessions of this window's terminals.
    open: Open,
}

impl LocalEdits {
    fn saved(&mut self, batch: &[Conversation]) {
        // A newer title for the same ID may already be waiting for the next batch.
        self.pending.retain(|item| !batch.contains(item));
        self.revision = self.revision.wrapping_add(1);
    }
}

impl History {
    pub fn load(host: &Host) -> Self {
        Self {
            host: host.clone(),
            entries: Self::read_shared(host).unwrap_or_default(),
            local: Default::default(),
            sender: Default::default(),
            writer: None,
        }
    }

    pub(crate) fn read_shared(host: &Host) -> Option<Vec<Conversation>> {
        let mut file = settings::read_shared::<Snapshot>(FILE)?;
        Some(Self::for_host(&mut file, host))
    }

    fn for_host(file: &mut Snapshot, host: &Host) -> Vec<Conversation> {
        let mut seen = HashSet::new();
        // Decode IDs independently on read. Writes still require a fully decodable file.
        file.remove(&*host.name())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|row| {
                Some(Conversation {
                    agent: row.agent,
                    id: SessionId::parse(row.agent, row.id.as_str()?)?,
                    root: row.root,
                    directory: row.directory,
                    title: row.title,
                    auto_approve: row.auto_approve,
                })
            })
            .filter(|item| item.valid() && seen.insert(item.key()))
            .collect()
    }

    /// A local commit during a background read invalidates that snapshot.
    pub(crate) fn revision(&self) -> u64 {
        self.local.lock().unwrap().revision
    }

    pub(crate) fn apply_shared(&mut self, mut incoming: Vec<Conversation>) -> bool {
        let mut local = self.local.lock().unwrap();
        let kept: Open = incoming.iter().map(Conversation::key).collect();
        // Another window does not know which sessions are open here, and may have dropped one.
        let mut dropped = self.entries.clone();
        dropped.retain(|item| {
            let key = item.key();
            local.retention.open.contains(&key) && !kept.contains(&key)
        });
        for item in dropped.iter().rev() {
            update(&mut local.pending, item, true);
        }
        for item in local.pending.iter().rev() {
            update(&mut incoming, item, true);
        }
        drop(local);
        if !dropped.is_empty() {
            self.wake_writer();
        }
        if incoming == self.entries {
            return false;
        }
        self.entries = incoming;
        true
    }

    pub fn entries(&self) -> &[Conversation] {
        &self.entries
    }

    fn entry(&self, agent: Agent, id: &SessionId) -> Option<&Conversation> {
        self.entries
            .iter()
            .find(|item| item.agent == agent && item.id == *id)
    }

    /// Resume a listed session with no more permissions than it had.
    pub(crate) fn restrict(&self, policy: &mut LaunchPolicy, agent: Agent, id: &SessionId) {
        let allowed = self.entry(agent, id).is_some_and(|item| item.auto_approve);
        policy.restrict_approval(agent, allowed);
    }

    fn conversation(&self, tab: &Tab) -> Option<Conversation> {
        let (agent, id) = (tab.agent?, tab.thread.clone()?);
        let root = crate::root::path(&tab.directory);
        // While the terminal cannot tell, or is already in another session, keep what is known.
        let auto_approve = match tab.resume_choice() {
            Some((a, i, auto_approve)) if a == agent && i == id => auto_approve,
            _ => self.entry(agent, &id).is_some_and(|item| item.auto_approve),
        };
        Some(Conversation {
            agent,
            id,
            root: (root != tab.cwd).then(|| root.to_owned()),
            directory: tab.cwd.clone(),
            title: tab.display_name(),
            auto_approve,
        })
    }

    /// Keep `limit` sessions, and those that `open` lists whatever their age.
    pub fn record(
        &mut self,
        tab: &Tab,
        limit: Option<usize>,
        open: impl FnOnce() -> Vec<(Agent, SessionId)>,
    ) -> bool {
        let open = open().into_iter().map(|(a, id)| (a.command(), id));
        self.local.lock().unwrap().retention = Retention {
            limit,
            open: open.collect(),
        };
        let Some(item) = self.conversation(tab) else {
            return false;
        };
        if tab.exited || !update(&mut self.entries, &item, tab.status != Status::Idle) {
            return false;
        }
        update(&mut self.local.lock().unwrap().pending, &item, true);
        self.wake_writer();
        true
    }

    fn wake_writer(&mut self) {
        let mut sender = self.sender.lock().unwrap();
        if let Some(tx) = sender.as_ref() {
            let _ = tx.send(());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let _ = tx.send(());
        let host = self.host.clone();
        let slot = self.sender.clone();
        let local = self.local.clone();
        if let Ok(handle) = thread::Builder::new()
            .name("AI history".into())
            .spawn(move || {
                persist(
                    rx,
                    slot,
                    &local,
                    Duration::from_secs(30),
                    |batch, retention| save(&host, batch, retention),
                )
            })
        {
            *sender = Some(tx);
            self.writer = Some(handle);
        }
    }
}

impl Drop for History {
    fn drop(&mut self) {
        self.sender.lock().unwrap().take();
        if let Some(handle) = self.writer.take() {
            let _ = handle.join();
        }
    }
}

// The most recent entries stay where they are when their session is used again. Otherwise clients
// that work side by side would rewrite the file in turn. No limit comes close to this number.
const RECENT: usize = 128;

// Even an empty conversation can have an ID. Wait for activity before adding it,
// then allow title changes while the conversation is idle.
fn update(entries: &mut Vec<Conversation>, item: &Conversation, started: bool) -> bool {
    if !item.valid() {
        return false;
    }
    if let Some(i) = entries
        .iter()
        .position(|e| e.id == item.id && e.agent == item.agent)
    {
        if entries[i] == *item && (!started || i < RECENT) {
            return false;
        }
        entries.remove(i);
    } else if !started {
        return false;
    }
    entries.insert(0, item.clone());
    true
}

// A new record can race the timeout. Check the queue under the sender's lock before exiting.
fn retire_if_idle(rx: &Receiver<()>, slot: &WriterSlot) -> Option<()> {
    let mut sender = slot.lock().unwrap();
    let next = rx.try_recv().ok();
    if next.is_none() {
        sender.take();
    }
    next
}

/// Merge `pending` into this distribution's saved list. A file that can't be read is
/// left alone.
fn save(host: &Host, pending: &[Conversation], retention: &Retention) -> std::io::Result<()> {
    settings::update(FILE, |file: &mut FileData| {
        let entries = file.entry(host.name().into_owned()).or_default();
        merge(
            entries,
            pending,
            retention,
            settings::config_dir().as_deref(),
        );
        Ok(())
    })
}

fn merge(
    entries: &mut Vec<Conversation>,
    pending: &[Conversation],
    retention: &Retention,
    layouts: Option<&Path>,
) {
    for item in pending.iter().rev() {
        update(entries, item, true);
    }
    if let Some(limit) = retention.limit
        && entries.len() > limit
        && let Some(mut open) = layouts.map_or_else(|| Some(Open::new()), layout_sessions)
    {
        open.extend(retention.open.iter().cloned());
        trim(entries, limit, &open);
    }
}

/// Drop the least recently used entries above `limit`, except those of `open` sessions.
fn trim(entries: &mut Vec<Conversation>, limit: usize, open: &Open) {
    let mut excess = entries.len().saturating_sub(limit);
    for i in (0..entries.len()).rev() {
        if excess == 0 {
            break;
        }
        if !open.contains(&entries[i].key()) {
            entries.remove(i);
            excess -= 1;
        }
    }
}

/// The sessions in the saved layouts of all windows, open or not.
/// `None` if a layout cannot be read, because its sessions are unknown.
fn layout_sessions(dir: &Path) -> Option<Open> {
    fn collect(value: &serde_json::Value, open: &mut Open) {
        match value {
            serde_json::Value::Array(items) => items.iter().for_each(|item| collect(item, open)),
            serde_json::Value::Object(fields) => {
                if let Some(saved) = fields.get("resume")
                    && let Some(agent) = saved.get("agent")
                    && let Ok(agent) = Agent::deserialize(agent)
                    && let Some(id) = saved.get("id").and_then(|id| id.as_str())
                    && let Some(id) = SessionId::parse(agent, id)
                {
                    open.insert((agent.command(), id));
                }
                fields.values().for_each(|field| collect(field, open));
            }
            _ => (),
        }
    }
    let mut open = Open::new();
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("layouts") && name.ends_with(".json") {
            let layout = std::fs::read(entry.path()).ok()?;
            collect(&serde_json::from_slice(&layout).ok()?, &mut open);
        }
    }
    Some(open)
}

// Coalesce the initial title and first rename on the background writer.
// Closing the window disconnects the channel and triggers an immediate flush.
fn persist(
    rx: Receiver<()>,
    slot: WriterSlot,
    local: &Mutex<LocalEdits>,
    idle: Duration,
    mut save: impl FnMut(&[Conversation], &Retention) -> std::io::Result<()>,
) {
    // Only the shared list owns edits. A failed batch survives an idle timeout
    // and is retried even when the user never opens another conversation.
    let mut retry = false;
    loop {
        let mut closing = false;
        match rx.recv_timeout(if retry {
            idle.min(Duration::from_secs(5))
        } else {
            idle
        }) {
            Ok(()) => {
                let deadline = Instant::now() + Duration::from_millis(500);
                while let Some(wait) = deadline.checked_duration_since(Instant::now()) {
                    match rx.recv_timeout(wait) {
                        Ok(()) => (),
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => {
                            closing = true;
                            break;
                        }
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => closing = true,
            Err(RecvTimeoutError::Timeout) if !retry && retire_if_idle(&rx, &slot).is_none() => {
                return;
            }
            Err(RecvTimeoutError::Timeout) => (),
        }
        let (batch, retention) = {
            let local = local.lock().unwrap();
            (local.pending.clone(), local.retention.clone())
        };
        if !batch.is_empty() {
            let mut result = save(&batch, &retention);
            // A window can close during the first coalescing interval. Give a
            // transient sharing violation a bounded retry even on that first flush.
            if closing
                && result.as_ref().is_err_and(|e| {
                    matches!(
                        e.kind(),
                        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::Interrupted
                    ) || e.raw_os_error() == Some(32)
                })
            {
                thread::sleep(Duration::from_millis(50));
                result = save(&batch, &retention);
            }
            match result {
                Ok(()) => {
                    local.lock().unwrap().saved(&batch);
                    retry = false;
                }
                Err(e) => {
                    if !retry || closing {
                        eprintln!(
                            "{}",
                            tr_fmt!("无法保存 AI 历史 · {e}", "Could not save AI history · {e}")
                        );
                    }
                    retry = true;
                }
            }
        }
        if closing {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codex_id(value: u128) -> SessionId {
        SessionId::parse(Agent::Codex, &uuid::Uuid::from_u128(value).to_string()).unwrap()
    }

    fn conversation() -> Conversation {
        Conversation {
            agent: Agent::Codex,
            id: codex_id(1),
            root: None,
            directory: "/home/demo".into(),
            title: "重构字体设置".into(),
            auto_approve: false,
        }
    }

    #[test]
    fn a_listed_session_resumes_with_no_more_permissions_than_it_had() {
        let agent = Agent::Codex;
        let id = codex_id(1);
        let approves = |history: &History| {
            let mut policy = LaunchPolicy {
                auto_approve: Agent::ALL.map(|_| true),
                ..Default::default()
            };
            history.restrict(&mut policy, agent, &id);
            assert!(policy.auto_approves(Agent::Claude));
            policy.auto_approves(agent)
        };
        let mut history = History::default();
        assert!(!approves(&history));
        // An entry of an older version does not say how the client was started.
        let mut row = serde_json::to_value(conversation()).unwrap();
        assert!(row.get("auto_approve").is_none());
        history.entries = vec![serde_json::from_value(row.clone()).unwrap()];
        assert!(!approves(&history));
        row["auto_approve"] = true.into();
        let mut file: Snapshot =
            serde_json::from_value(serde_json::json!({ "One": [row] })).unwrap();
        history.entries = History::for_host(&mut file, &Host::Wsl("One".into()));
        assert!(approves(&history));
        // A setting that is off stays off.
        let mut off = LaunchPolicy {
            auto_approve: Agent::ALL.map(|_| true),
            ..Default::default()
        };
        off.restrict_approval(agent, false);
        history.restrict(&mut off, agent, &id);
        assert!(!off.auto_approves(agent));
    }

    #[test]
    fn history_records_how_the_client_was_started() {
        use crate::{Session, session::Launch};
        let agent = Agent::Codex;
        let mut history = History::default();
        let mut tab = Tab::new(
            1,
            1,
            "/work".into(),
            Session::dormant(),
            LaunchPolicy {
                auto_approve: Agent::ALL.map(|_| true),
                ..Default::default()
            },
        );
        tab.agent = Some(agent);
        tab.thread = Some(codex_id(1));
        // Nothing confirms that ZoneTerm started this client.
        assert!(!history.conversation(&tab).unwrap().auto_approve);
        // The state between two clients does not change what is known.
        history.entries = vec![Conversation {
            auto_approve: true,
            ..conversation()
        }];
        assert!(history.conversation(&tab).unwrap().auto_approve);
        history.entries.clear();
        // A hibernated terminal keeps the choice it was launched with.
        tab.track_launch(Some(Launch::Resume(agent, codex_id(1))));
        tab.idle.sleeping = true;
        assert!(history.conversation(&tab).unwrap().auto_approve);
        // The client can switch to another session before the tab shows it.
        history.entries = vec![Conversation {
            auto_approve: true,
            ..conversation()
        }];
        tab.track_launch(Some(Launch::Resume(agent, codex_id(2))));
        assert!(history.conversation(&tab).unwrap().auto_approve);
        tab.track_launch(Some(Launch::Resume(agent, codex_id(1))));
        tab.launch_policy.restrict_approval(agent, false);
        assert!(!history.conversation(&tab).unwrap().auto_approve);
    }

    #[test]
    fn shared_history_only_imports_valid_unique_entries_in_this_distribution() {
        let current = conversation();
        let older = Conversation {
            title: "older".into(),
            ..current.clone()
        };
        let other_agent = Conversation {
            agent: Agent::Claude,
            ..current.clone()
        };
        let mut raw = serde_json::json!({
            "One": [current, older, other_agent],
            "Two": [current],
        });
        for invalid in [
            "00000000-0000-0000-0000-000000000000",
            "not_a_codex_id",
            "--last; ls",
        ] {
            let mut row = raw["One"][0].clone();
            row["id"] = invalid.into();
            raw["One"].as_array_mut().unwrap().insert(0, row);
        }
        // A snapshot must not become a lossy replacement for the original file.
        assert!(serde_json::from_value::<FileData>(raw.clone()).is_err());
        let mut file: Snapshot = serde_json::from_value(raw).unwrap();
        assert_eq!(
            History::for_host(&mut file, &Host::Wsl("One".into())),
            [current, other_agent]
        );
        assert_eq!(
            History::for_host(&mut file, &Host::Wsl("Two".into())),
            [conversation()]
        );
        assert!(History::for_host(&mut file, &Host::Wsl("Three".into())).is_empty());
    }

    #[test]
    fn incoming_history_preserves_unpublished_edits_and_accepts_later_renames() {
        let mut history = History::default();
        let initial = conversation();
        let renamed = Conversation {
            title: "renamed".into(),
            ..initial.clone()
        };
        let remote = Conversation {
            id: codex_id(2),
            ..initial.clone()
        };
        let snapshot = vec![remote.clone(), initial.clone()];
        let revision = history.revision();
        {
            let mut local = history.local.lock().unwrap();
            update(&mut local.pending, &initial, true);
            update(&mut local.pending, &renamed, true);
            local.saved(&[initial]);
        }
        assert_ne!(revision, history.revision());
        assert!(history.apply_shared(snapshot.clone()));
        assert_eq!(history.entries(), [renamed.clone(), remote]);
        assert!(!history.apply_shared(snapshot.clone()));
        history.local.lock().unwrap().saved(&[renamed]);
        assert!(history.apply_shared(snapshot.clone()));
        assert_eq!(history.entries(), snapshot);
        assert!(history.writer.is_none());
    }

    #[test]
    fn idle_writer_keeps_a_racing_update_before_releasing_sender() {
        let (tx, rx) = mpsc::channel();
        let slot = Arc::new(Mutex::new(Some(tx)));
        slot.lock().unwrap().as_ref().unwrap().send(()).unwrap();
        assert_eq!(retire_if_idle(&rx, &slot), Some(()));
        assert!(slot.lock().unwrap().is_some());
        assert_eq!(retire_if_idle(&rx, &slot), None);
        assert!(slot.lock().unwrap().is_none());
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::TryRecvError::Disconnected)
        ));
    }

    #[test]
    fn first_flush_after_disconnect_retries_transient_failure() {
        let (tx, rx) = mpsc::channel();
        tx.send(()).unwrap();
        drop(tx);
        let local = Mutex::new(LocalEdits {
            pending: vec![conversation()],
            ..Default::default()
        });
        let mut calls = 0;
        persist(
            rx,
            WriterSlot::default(),
            &local,
            Duration::from_secs(30),
            |_, _| {
                calls += 1;
                if calls == 1 {
                    return Err(std::io::Error::from_raw_os_error(32));
                }
                Ok(())
            },
        );
        assert_eq!(calls, 2);
        assert!(local.lock().unwrap().pending.is_empty());
    }

    #[test]
    fn failed_save_retries_without_activity_and_flushes_on_shutdown() {
        for close in [false, true] {
            let (tx, rx) = mpsc::channel();
            tx.send(()).unwrap();
            let slot = Arc::new(Mutex::new(Some(tx)));
            let local = Mutex::new(LocalEdits::default());
            let first = conversation();
            let second = Conversation {
                id: codex_id(2),
                ..first.clone()
            };
            update(&mut local.lock().unwrap().pending, &first, true);
            let mut batches = vec![];
            persist(
                rx,
                slot.clone(),
                &local,
                Duration::from_millis(10),
                |batch, _| {
                    batches.push(batch.to_vec());
                    if batches.len() == 1 {
                        if close {
                            update(&mut local.lock().unwrap().pending, &second, true);
                            slot.lock().unwrap().take();
                        }
                        return Err(std::io::ErrorKind::PermissionDenied.into());
                    }
                    Ok(())
                },
            );
            assert_eq!(batches.len(), 2);
            assert_eq!(
                batches[1],
                if close {
                    vec![second, first]
                } else {
                    vec![first]
                }
            );
            assert!(local.lock().unwrap().pending.is_empty());
        }
    }

    #[test]
    fn ignores_empty_threads_and_updates_titles_without_duplicates() {
        let mut entries = Vec::new();
        let mut item = conversation();
        assert!(!update(&mut entries, &item, false));
        assert!(update(&mut entries, &item, true));
        assert!(!update(&mut entries, &item, true));
        item.title = "已重命名".into();
        assert!(update(&mut entries, &item, false));
        assert_eq!(entries, [item.clone()]);
        item.agent = Agent::Claude;
        assert!(update(&mut entries, &item, true));
        assert_eq!(entries.len(), 2);
    }

    fn sessions(numbers: impl IntoIterator<Item = u128>) -> Vec<Conversation> {
        let item = |n| Conversation {
            id: codex_id(n),
            ..conversation()
        };
        numbers.into_iter().map(item).collect()
    }

    #[test]
    fn a_full_history_drops_the_least_recently_used_sessions_that_are_not_open() {
        let open = |ids: &[u128]| -> Open {
            ids.iter()
                .map(|&n| (Agent::Codex.command(), codex_id(n)))
                .collect()
        };
        let mut entries = sessions(1..=6);
        trim(&mut entries, 6, &open(&[]));
        assert_eq!(entries, sessions(1..=6));
        trim(&mut entries, 4, &open(&[6]));
        assert_eq!(entries, sessions([1, 2, 3, 6]));
        // More open sessions than the limit all stay.
        trim(&mut entries, 1, &open(&[2, 3, 6]));
        assert_eq!(entries, sessions([2, 3, 6]));
        // The same ID of another client is another session.
        let other = Open::from([(Agent::Claude.command(), codex_id(6))]);
        trim(&mut entries, 2, &other);
        assert_eq!(entries, sessions([2, 3]));
    }

    #[test]
    fn an_open_session_that_another_window_dropped_returns() {
        let mut history = History::default();
        history.entries = sessions(1..=3);
        let open = Open::from([(Agent::Codex.command(), codex_id(3))]);
        history.local.lock().unwrap().retention.open = open;
        assert!(history.apply_shared(sessions([1])));
        assert_eq!(history.entries(), sessions([3, 1]));
        assert!(history.writer.is_some());
    }

    #[test]
    fn using_an_old_session_again_makes_it_recent() {
        let count = RECENT as u128 + 10;
        let mut entries = sessions(1..=count);
        let old = entries.last().unwrap().clone();
        // An open but unused session keeps its place.
        assert!(!update(&mut entries, &old, false));
        assert!(update(&mut entries, &old, true));
        assert_eq!(entries[0], old);
        assert_eq!(entries.len() as u128, count);
        let recent = entries[RECENT - 1].clone();
        assert!(!update(&mut entries, &recent, true));
    }

    #[test]
    fn sessions_in_the_layouts_of_all_windows_count_as_open() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        assert_eq!(layout_sessions(dir.path()), Some(Open::new()));
        let layout = |id| {
            let saved = serde_json::json!({
                "agent": Agent::Codex, "id": codex_id(id), "auto_approve": false
            });
            serde_json::json!({ "Ubuntu": { "tabs": [{ "resume": saved }, { "id": 2 }] } })
        };
        write("layouts.json", &layout(1).to_string());
        write("layouts-2.json", &layout(2).to_string());
        write("window.json", "{");
        let expected = [1, 2].map(|n| (Agent::Codex.command(), codex_id(n)));
        assert_eq!(layout_sessions(dir.path()), Some(expected.into()));
        // A new session makes room for itself, but not at the cost of open ones.
        let retention = Retention {
            limit: Some(3),
            open: [(Agent::Codex.command(), codex_id(4))].into(),
        };
        let saved = |retention: &Retention| {
            let mut entries = sessions([5, 3, 4, 2, 1]);
            merge(&mut entries, &sessions([6]), retention, Some(dir.path()));
            entries
        };
        assert_eq!(saved(&retention), sessions([4, 2, 1]));
        let wider = Retention {
            limit: Some(5),
            ..retention.clone()
        };
        assert_eq!(saved(&wider), sessions([6, 5, 4, 2, 1]));
        assert_eq!(saved(&Retention::default()).len(), 6);
        // Nothing is dropped while a layout cannot be read.
        write("layouts-3.json", "{");
        assert_eq!(layout_sessions(dir.path()), None);
        assert_eq!(saved(&retention).len(), 6);
    }

    #[test]
    fn resume_keeps_workspace_separate_from_shell_directory() {
        let mut item = conversation();
        assert_eq!(item.project_root(), item.directory);
        item.root = Some("/work".into());
        let saved = serde_json::to_string(&item).unwrap();
        let mut restored: Conversation = serde_json::from_str(&saved).unwrap();
        assert!(restored.valid());
        assert_eq!(restored.project_root(), "/work");
        assert_eq!(restored.directory, "/home/demo");
        restored.root = Some("--shutdown".into());
        assert!(!restored.valid());
    }

    #[test]
    fn only_round_trips_resume_metadata_and_valid_wsl_paths() {
        let item = conversation();
        let data = FileData::from([("Ubuntu".into(), vec![item.clone()])]);
        let json = serde_json::to_value(&data).unwrap();
        assert_eq!(json["Ubuntu"][0].as_object().unwrap().len(), 4);
        assert_eq!(
            json["Ubuntu"][0]["id"],
            "00000000-0000-0000-0000-000000000001"
        );
        assert_eq!(serde_json::from_value::<FileData>(json).unwrap(), data);
        assert!(
            !Conversation {
                id: serde_json::from_value(serde_json::json!(uuid::Uuid::nil().to_string()))
                    .unwrap(),
                ..item.clone()
            }
            .valid()
        );
        for directory in ["", "//host/share", "-c", "C:/", "/bad\0"] {
            assert!(
                !Conversation {
                    directory: directory.into(),
                    ..item.clone()
                }
                .valid()
            );
        }
    }
}
