//! Save only the fields edited by this window. One pending snapshot replaces a
//! burst of font changes, even while another window holds the file lock.

use super::{SETTINGS, Settings, config_dir, lock_file, write_file};
use crate::shortcuts::Shortcuts;
use async_channel::{Receiver, Sender};
use serde_json::Value;
use std::{
    fs, io,
    path::Path,
    sync::{Arc, Mutex},
    thread::{self, JoinHandle},
    time::Duration,
};

pub(crate) struct Writer {
    revision: u64,
    baseline: Arc<Mutex<Snapshot>>,
    status: Sender<Result<(), SaveError>>,
    worker: Option<(Sender<Snapshot>, JoinHandle<()>)>,
}

// The UI can replace the comparison baseline between writes, never mid-save.
// The worker holds this lock only to copy or publish a snapshot, never during I/O.
struct Snapshot {
    revision: u64,
    settings: Settings,
}

#[derive(Debug)]
pub(crate) struct SaveError {
    pub error: io::Error,
    pub shortcuts: Option<(Shortcuts, Shortcuts)>,
}

impl Writer {
    pub fn new(initial: &Settings, status: Sender<Result<(), SaveError>>) -> Self {
        Self {
            revision: 0,
            baseline: Arc::new(Mutex::new(Snapshot {
                revision: 0,
                settings: initial.clone(),
            })),
            status,
            worker: None,
        }
    }

    // Only `workspace/sync.rs` needs these outside tests. macOS has no file watcher for it.
    #[cfg(any(not(target_os = "macos"), test))]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    #[cfg(any(not(target_os = "macos"), test))]
    pub fn is_pending(&self) -> bool {
        self.baseline.lock().unwrap().revision != self.revision
    }

    /// Adopt a fresh disk snapshot without treating another window's edits as ours.
    #[cfg(any(not(target_os = "macos"), test))]
    pub fn adopt(&mut self, settings: &Settings) -> bool {
        let mut baseline = self.baseline.lock().unwrap();
        if baseline.revision != self.revision {
            return false;
        }
        baseline.settings.clone_from(settings);
        true
    }

    pub fn save(&mut self, settings: &Settings) -> io::Result<()> {
        settings.ensure_writable()?;
        let Some(dir) = config_dir() else {
            return Ok(());
        };
        self.enqueue(settings, &dir.join(SETTINGS))
    }

    fn enqueue(&mut self, settings: &Settings, path: &Path) -> io::Result<()> {
        if self.worker.is_none() {
            let (tx, rx) = async_channel::bounded(1);
            let path = path.to_owned();
            let baseline = self.baseline.clone();
            let status = self.status.clone();
            let handle = thread::Builder::new()
                .name("ZoneTerm settings".into())
                .spawn(move || persist(baseline, rx, status, &path))?;
            self.worker = Some((tx, handle));
        }
        let (tx, _) = self.worker.as_ref().unwrap();
        let revision = self.revision + 1;
        tx.force_send(Snapshot {
            revision,
            settings: settings.clone(),
        })
        .map_err(|_| io::Error::other(tr!("设置写入线程已停止", "Settings writer stopped")))?;
        self.revision = revision;
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if let Some((tx, handle)) = self.worker.take() {
            tx.close();
            let _ = handle.join();
        }
    }
}

fn persist(
    baseline: Arc<Mutex<Snapshot>>,
    rx: Receiver<Snapshot>,
    status: Sender<Result<(), SaveError>>,
    path: &Path,
) {
    while let Ok(mut next) = rx.recv_blocking() {
        let previous = baseline.lock().unwrap().settings.clone();
        if !rx.is_closed() && previous.auto_allow == next.settings.auto_allow {
            thread::sleep(Duration::from_millis(75));
            if let Ok(newer) = rx.try_recv() {
                next = newer;
            }
        }
        // Retry short sharing violations. A stuck lock must not prevent window teardown.
        let mut result = next.settings.save_to(path, &previous);
        for delay in [25, 50, 100, 200] {
            if !result
                .as_ref()
                .is_err_and(|err| err.kind() != io::ErrorKind::InvalidData)
            {
                break;
            }
            thread::sleep(Duration::from_millis(delay));
            if let Ok(newer) = rx.try_recv() {
                next = newer;
            }
            result = next.settings.save_to(path, &previous);
        }
        let (settings, result) = match result {
            Ok(corrected) => {
                let mut settings = next.settings;
                let warning = corrected.map(|keys| SaveError {
                    error: io::Error::other(tr!(
                        "已撤销与其他窗口冲突的快捷键",
                        "Reverted shortcuts conflicting with another window."
                    )),
                    shortcuts: Some((
                        std::mem::replace(&mut settings.shortcuts, keys.clone()),
                        keys,
                    )),
                });
                // Compare future edits to the accepted local snapshot only.
                (settings, warning.map_or(Ok(()), Err))
            }
            Err(error) => {
                let shortcuts = (previous.shortcuts != next.settings.shortcuts)
                    .then(|| (next.settings.shortcuts, previous.shortcuts.clone()));
                (previous, Err(SaveError { error, shortcuts }))
            }
        };
        *baseline.lock().unwrap() = Snapshot {
            revision: next.revision,
            settings,
        };
        let _ = status.force_send(result);
    }
}

impl Settings {
    pub(super) fn save_to(&self, path: &Path, previous: &Self) -> io::Result<Option<Shortcuts>> {
        self.ensure_writable()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let lock = lock_file(path)?;
        lock.try_lock()?;
        let Some(mut current) = Self::read_existing(path)? else {
            write_file(path, &serde_json::to_vec_pretty(self)?)?;
            return Ok(None);
        };
        let mut muted = std::mem::take(&mut current.muted_dirs);
        for dir in previous.muted_dirs.difference(&self.muted_dirs) {
            muted.remove(dir);
        }
        muted.extend(self.muted_dirs.difference(&previous.muted_dirs).cloned());
        let corrected = self
            .shortcuts
            .resolve_conflicts(&previous.shortcuts, &current.shortcuts);
        let mut edits = serde_json::to_value(self)?;
        if let Some(keys) = &corrected {
            edits["shortcuts"] = serde_json::to_value(keys)?;
        }
        let mut themes = std::mem::take(&mut current.directory_themes);
        themes.merge(&previous.directory_themes, &self.directory_themes);
        let mut launches = std::mem::take(&mut current.launch_overrides);
        launches.merge(&previous.launch_overrides, &self.launch_overrides);
        let mut merged = serde_json::to_value(current)?;
        apply_edits(&mut merged, &serde_json::to_value(previous)?, &edits);
        // Revalidate after merging, including conflicting shortcut assignments.
        let mut value: Self = serde_json::from_value(merged)?;
        value.directory_themes = themes;
        value.launch_overrides = launches;
        value.muted_dirs = muted;
        write_file(path, &serde_json::to_vec_pretty(&value)?)?;
        Ok(corrected)
    }
}

// Nested objects include per-client permissions and per-action shortcuts.
fn apply_edits(current: &mut Value, previous: &Value, next: &Value) {
    if previous == next {
        return;
    }
    if let (Value::Object(current), Value::Object(previous), Value::Object(next)) =
        (&mut *current, previous, next)
    {
        for key in previous.keys() {
            if !next.contains_key(key) {
                current.remove(key);
            }
        }
        for (key, value) in next {
            match previous.get(key) {
                Some(old) if old == value => {}
                Some(old) => apply_edits(current.entry(key).or_insert(Value::Null), old, value),
                None => {
                    current.insert(key.clone(), value.clone());
                }
            }
        }
    } else {
        current.clone_from(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Agent, shortcuts::Action};
    use zoneterm_engine::host::Host;

    fn with_settings(test: impl FnOnce(&Path)) {
        let dir = tempfile::tempdir().unwrap();
        test(&dir.path().join(SETTINGS));
    }

    fn approving() -> Settings {
        let mut settings = Settings::default();
        settings.decide_approvals(true);
        settings
    }

    #[test]
    fn invalid_settings_never_enable_auto_approval_or_replace_the_file() {
        with_settings(|path| {
            let mut original = Settings::load_from(path);
            assert!(!original.auto_allow(Agent::Codex));
            original.decide_approvals(true);
            let mut denied = original.clone();
            denied.toggle_auto_allow(Agent::Codex);
            let sparse = serde_json::to_string(&denied).unwrap();
            fs::write(path, &sparse).unwrap();
            assert_eq!(Settings::load_from(path), denied);
            let object = serde_json::to_value(&denied).unwrap();
            let mut missing = object.clone();
            missing.as_object_mut().unwrap().remove("theme");
            let mut unknown = object.clone();
            unknown["unknown"] = true.into();
            let mut conflicting = object;
            conflicting["shortcuts"] = serde_json::json!({"open": Action::New.default_key()});
            for bytes in [
                b"{".to_vec(),
                sparse.replace(r#""codex""#, r#""Codex""#).into_bytes(),
                sparse
                    .replace(r#""codex":false"#, r#""codex":false,"codex":true"#)
                    .into_bytes(),
                serde_json::to_vec(&missing).unwrap(),
                serde_json::to_vec(&unknown).unwrap(),
                serde_json::to_vec(&conflicting).unwrap(),
            ] {
                fs::write(path, &bytes).unwrap();
                let mut loaded = Settings::load_from(path);
                assert!(loaded.unreadable().is_some());
                loaded.toggle_auto_allow(Agent::Codex);
                assert!(
                    Agent::ALL
                        .into_iter()
                        .all(|agent| !loaded.launch_policy().auto_approves(agent))
                );
                assert!(loaded.save_to(path, &original).is_err());
                // A second window that loaded successfully must refuse the bad file too.
                assert!(original.save_to(path, &original).is_err());
                assert_eq!(fs::read(path).unwrap(), bytes);
            }
        });
    }

    #[test]
    fn merge_independent_edits_from_two_windows() {
        with_settings(|path| {
            let start = approving();
            let mut a = start.clone();
            let mut b = start.clone();
            a.toggle_auto_allow(Agent::Codex);
            a.system_notifications = true;
            a.restore_ai = false;
            a.set_line_height(125);
            a.muted_dirs.insert(("Linux".into(), "/one".into()));
            a.shortcuts.clear(Action::Open);
            a.save_to(path, &start).unwrap();
            b.terminal_size += 1;
            b.toggle_auto_allow(Agent::Pi);
            b.muted_dirs.insert(("Linux".into(), "/two".into()));
            b.shortcuts.clear(Action::Next);
            b.save_to(path, &start).unwrap();
            let merged = Settings::load_from(path);
            assert!(!merged.auto_allow(Agent::Codex));
            assert!(!merged.auto_allow(Agent::Pi));
            assert_eq!(merged.muted_dirs.len(), 2);
            assert!(merged.system_notifications);
            assert!(!merged.restore_ai);
            assert_eq!(merged.shortcuts.key(Action::Open), "");
            assert_eq!(merged.shortcuts.key(Action::Next), "");
            let previous = a.clone();
            a.system_notifications = false;
            a.restore_ai = true;
            a.muted_dirs.clear();
            a.shortcuts.reset(Action::Open).unwrap();
            a.save_to(path, &previous).unwrap();
            let merged = Settings::load_from(path);
            assert_eq!(merged.muted_dirs, b.muted_dirs);
            assert!(!merged.system_notifications);
            assert!(merged.restore_ai);
            assert_eq!(merged.shortcuts, b.shortcuts);
            assert_eq!(merged.terminal_size, b.terminal_size);
            assert_eq!(merged.terminal_line_height, a.terminal_line_height);
            assert!(!merged.auto_allow(Agent::Pi));
        });
    }

    #[test]
    fn directory_edits_merge_even_when_a_distribution_appears_or_disappears() {
        use crate::settings::LaunchDefault;
        use crate::theme::Theme;
        with_settings(|path| {
            let start = approving();
            let mut a = start.clone();
            let mut b = start.clone();
            a.directory_themes.set(
                &Host::from_name("Ubuntu"),
                "/one",
                Some(Some(Theme::DarkPlus)),
            );
            let codex = LaunchDefault::Agent(Agent::Codex);
            a.set_launch_default(&Host::from_name("Ubuntu"), Some("/one"), Some(codex));
            a.save_to(path, &start).unwrap();
            b.directory_themes
                .set(&Host::from_name("Ubuntu"), "/two", Some(None));
            b.set_launch_default(&Host::from_name("Ubuntu"), None, Some(LaunchDefault::Shell));
            b.set_launch_default(
                &Host::from_name("Ubuntu"),
                Some("/two"),
                Some(LaunchDefault::Ask),
            );
            b.save_to(path, &start).unwrap();
            let both = Settings::load_from(path);
            assert_eq!(
                both.launch_default(&Host::from_name("Ubuntu"), Some("/one")),
                codex
            );
            assert_eq!(
                both.launch_default(&Host::from_name("Ubuntu"), Some("/two")),
                LaunchDefault::Ask
            );
            assert_eq!(
                both.launch_default(&Host::from_name("Ubuntu"), None),
                LaunchDefault::Shell
            );
            assert_eq!(
                both.directory_themes
                    .resolve(both.theme, &Host::from_name("Ubuntu"), "/one"),
                Theme::DarkPlus
            );
            assert_eq!(
                both.directory_themes
                    .get(&Host::from_name("Ubuntu"), "/two"),
                Some(None)
            );

            // Window A removes the only entry it knows about. Window B's override survives.
            start.save_to(path, &a).unwrap();
            assert_eq!(Settings::load_from(path), b);
            start.save_to(path, &b).unwrap();
            assert_eq!(Settings::load_from(path), start);

            // A stale window adding a third theme cannot resurrect the two deleted entries.
            let mut later = both.clone();
            later.directory_themes.set(
                &Host::from_name("Ubuntu"),
                "/three",
                Some(Some(Theme::KimbieDark)),
            );
            later.save_to(path, &both).unwrap();
            let saved = Settings::load_from(path);
            assert_eq!(
                saved
                    .directory_themes
                    .get(&Host::from_name("Ubuntu"), "/one"),
                None
            );
            assert_eq!(
                saved
                    .directory_themes
                    .get(&Host::from_name("Ubuntu"), "/two"),
                None
            );
            assert_eq!(
                saved
                    .directory_themes
                    .resolve(saved.theme, &Host::from_name("Ubuntu"), "/three"),
                Theme::KimbieDark
            );
        });
    }

    #[test]
    fn adopting_an_external_snapshot_rebases_the_next_local_edit() {
        with_settings(|path| {
            let start = approving();
            let (tx, rx) = async_channel::bounded(1);
            let mut writer = Writer::new(&start, tx);
            let mut local = start.clone();
            local.toggle_auto_allow(Agent::Codex);
            writer.enqueue(&local, path).unwrap();
            rx.recv_blocking().unwrap().unwrap();
            assert!(!writer.is_pending());

            let mut external = local.clone();
            external.terminal_size += 1;
            external.show_hidden_directories = true;
            external.save_to(path, &local).unwrap();
            assert!(writer.adopt(&external));

            // Another window writes again before this window observes its second edit.
            let mut latest = external.clone();
            latest.terminal_size += 1;
            latest.toggle_auto_allow(Agent::Pi);
            latest.save_to(path, &external).unwrap();
            external.show_hidden_directories = false;
            writer.enqueue(&external, path).unwrap();
            rx.recv_blocking().unwrap().unwrap();
            latest.show_hidden_directories = false;
            assert_eq!(Settings::load_from(path), latest);
        });
    }

    #[test]
    fn conflicting_shortcuts_keep_independent_bindings_and_permissions() {
        with_settings(|path| {
            let start = approving();
            let mut a = start.clone();
            let mut b = start.clone();
            let key = gpui::Keystroke::parse("f6").unwrap();
            a.shortcuts.bind(Action::Next, &key).unwrap();
            a.toggle_auto_allow(Agent::Codex);
            a.save_to(path, &start).unwrap();
            b.shortcuts.bind(Action::New, &key).unwrap();
            let f7 = gpui::Keystroke::parse("f7").unwrap();
            b.shortcuts.bind(Action::Open, &f7).unwrap();
            b.toggle_auto_allow(Agent::Claude);
            let (tx, rx) = async_channel::bounded(1);
            let mut writer = Writer::new(&start, tx);
            writer.enqueue(&b, path).unwrap();
            drop(writer);
            let failure = rx.recv_blocking().unwrap().unwrap_err();
            let mut accepted = start.shortcuts;
            accepted.bind(Action::Open, &f7).unwrap();
            assert_eq!(failure.shortcuts, Some((b.shortcuts, accepted)));
            let saved = Settings::load_from(path);
            a.shortcuts.bind(Action::Open, &f7).unwrap();
            assert_eq!(saved.shortcuts, a.shortcuts);
            assert!(!saved.auto_allow(Agent::Claude));
            assert!(!saved.auto_allow(Agent::Codex));
        });
    }

    #[test]
    fn sharing_violation_recovers_and_lock_wait_is_bounded() {
        with_settings(|path| {
            let start = approving();
            let mut next = start.clone();
            next.toggle_auto_allow(Agent::Codex);
            let (tx, rx) = async_channel::bounded(1);
            let mut writer = Writer::new(&start, tx);
            let lock = lock_file(path).unwrap();
            lock.lock().unwrap();
            let before = writer.revision();
            writer.enqueue(&next, path).unwrap();
            assert_ne!(before, writer.revision());
            assert!(writer.is_pending());
            assert!(!writer.adopt(&start));
            thread::sleep(Duration::from_millis(80));
            drop(lock);
            rx.recv_blocking().unwrap().unwrap();
            assert!(!writer.is_pending());
            assert_eq!(Settings::load_from(path), next);
            let lock = lock_file(path).unwrap();
            lock.lock().unwrap();
            next.terminal_size += 1;
            writer.enqueue(&next, path).unwrap();
            drop(writer);
            assert!(rx.recv_blocking().unwrap().is_err());
            drop(lock);
            assert_eq!(Settings::load_from(path).terminal_size, start.terminal_size);
        });
    }

    #[test]
    fn slow_disk_does_not_block_zoom_and_close_flushes_latest_snapshot() {
        with_settings(|path| {
            let start = approving();
            let mut next = start.clone();
            let (tx, rx) = async_channel::bounded(1);
            let mut writer = Writer::new(&start, tx);
            let lock = lock_file(path).unwrap();
            lock.lock().unwrap();
            for size in 20..=40 {
                next.terminal_size = size;
                writer.enqueue(&next, path).unwrap();
            }
            assert!(writer.is_pending());
            assert!(!writer.adopt(&start));
            assert!(!path.exists());
            drop(lock);
            drop(writer);
            rx.recv_blocking().unwrap().unwrap();
            assert_eq!(Settings::load_from(path), next);
        });
    }
}
