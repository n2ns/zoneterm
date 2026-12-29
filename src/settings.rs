mod fonts;
mod history;
mod launch;
mod storage;
use crate::theme::{DirectoryThemes, TerminalDefault, Theme};
pub(crate) use storage::Storage;
use zoneterm_engine::host::Host;
mod writer;
use crate::{Agent, i18n::LanguagePreference, root};
pub(crate) use fonts::FontTarget;
#[cfg(test)]
use gpui::WindowAppearance;
pub(crate) use history::HistoryLimit;
pub(crate) use launch::LaunchDefault;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
pub(crate) use writer::{SaveError, Writer};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    pub language: LanguagePreference,
    pub shortcuts: crate::shortcuts::Shortcuts,
    pub theme: Theme,
    #[serde(default)]
    pub directory_themes: DirectoryThemes,
    #[serde(default)]
    launch_default: LaunchDefault,
    #[serde(default)]
    launch_overrides: crate::directory_overrides::DirectoryOverrides<LaunchDefault>,
    #[cfg(windows)]
    #[serde(default = "Settings::default_enabled")]
    pub append_windows_system_path: bool,
    #[serde(rename = "terminal_scheme")]
    pub terminal_theme: TerminalDefault,
    pub ui_font: gpui::SharedString,
    pub ui_size: u32,
    pub tab_font: gpui::SharedString,
    pub tab_size: u32,
    pub sidebar_font: gpui::SharedString,
    pub sidebar_size: u32,
    pub sidebar_hidden: bool,
    /// Whether ZoneTerm's own lists use less space. Terminals have their own density.
    #[serde(default)]
    pub compact_ui: bool,
    #[serde(default)]
    pub show_hidden_directories: bool,
    #[serde(default)]
    pub show_ignored_files: bool,
    /// The size of all large dialogs, the folder picker among them.
    #[serde(default)]
    pub picker_size: Option<gpui::Size<gpui::Pixels>>,
    /// Whether the computer stays awake while the window is open.
    #[serde(default)]
    pub keep_awake: bool,
    pub hibernate: bool,
    #[serde(default = "Settings::default_enabled")]
    pub restore_ai: bool,
    #[serde(default)]
    pub ai_history_limit: HistoryLimit,
    #[serde(default)]
    pub system_notifications: bool,
    /// Whether programs in local and WSL terminals may read the clipboard.
    #[serde(default)]
    pub clipboard_read: bool,
    /// The clients the user has decided about. The others are not approved, and ZoneTerm asks
    /// about them at the next start.
    #[serde(deserialize_with = "read_permissions")]
    pub auto_allow: BTreeMap<String, bool>,
    pub muted_dirs: std::collections::BTreeSet<(String, String)>,
    pub terminal_font: gpui::SharedString,
    pub terminal_size: u32,
    #[serde(default = "Settings::default_line_height")]
    pub terminal_line_height: u32,
    #[serde(default = "Settings::default_preview_font")]
    pub preview_font: gpui::SharedString,
    #[serde(default = "Settings::default_preview_size")]
    pub preview_size: u32,
    #[serde(default = "Settings::default_enabled")]
    pub preview_line_numbers: bool,
    #[serde(default = "Settings::default_markdown_font")]
    pub markdown_font: gpui::SharedString,
    #[serde(default = "Settings::default_markdown_size")]
    pub markdown_size: u32,
    /// Why settings.json could not be read at startup. Saving would replace settings
    /// that were never seen, so it is refused.
    #[serde(skip)]
    unreadable: Option<String>,
}

// A missing client is undecided, so reject typos and duplicate keys before
// a map can silently discard an explicit denial.
fn read_permissions<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, bool>, D::Error> {
    use serde::de::{Error, MapAccess, Visitor};
    struct Permissions;
    impl<'de> Visitor<'de> for Permissions {
        type Value = BTreeMap<String, bool>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a map of AI commands to auto-approval flags")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut flags = Self::Value::new();
            while let Some((key, enabled)) = map.next_entry::<String, bool>()? {
                if !Agent::ALL.iter().any(|agent| agent.command() == key) {
                    return Err(M::Error::custom("unknown auto_allow command"));
                }
                if flags.insert(key, enabled).is_some() {
                    return Err(M::Error::custom("duplicate auto_allow command"));
                }
            }
            Ok(flags)
        }
    }
    deserializer.deserialize_map(Permissions)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: LanguagePreference::default(),
            shortcuts: Default::default(),
            theme: Theme::Dark,
            directory_themes: DirectoryThemes::default(),
            launch_default: LaunchDefault::default(),
            launch_overrides: Default::default(),
            #[cfg(windows)]
            append_windows_system_path: Self::default_enabled(),
            terminal_theme: TerminalDefault::FollowApp,
            ui_font: FontTarget::Interface.defaults().0.into(),
            ui_size: FontTarget::Interface.defaults().1,
            tab_font: FontTarget::Tab.defaults().0.into(),
            tab_size: FontTarget::Tab.defaults().1,
            sidebar_font: FontTarget::Sidebar.defaults().0.into(),
            sidebar_size: FontTarget::Sidebar.defaults().1,
            sidebar_hidden: true,
            compact_ui: false,
            show_hidden_directories: false,
            show_ignored_files: false,
            picker_size: None,
            keep_awake: false,
            hibernate: false,
            restore_ai: Self::default_enabled(),
            ai_history_limit: HistoryLimit::default(),
            system_notifications: false,
            clipboard_read: false,
            auto_allow: Default::default(),
            muted_dirs: Default::default(),
            terminal_font: FontTarget::Terminal.defaults().0.into(),
            terminal_size: FontTarget::Terminal.defaults().1,
            terminal_line_height: Self::default_line_height(),
            preview_font: Self::default_preview_font(),
            preview_size: Self::default_preview_size(),
            preview_line_numbers: Self::default_enabled(),
            markdown_font: Self::default_markdown_font(),
            markdown_size: Self::default_markdown_size(),
            unreadable: None,
        }
    }
}
pub(crate) fn user_config_dir() -> Option<PathBuf> {
    zoneterm_engine::platform::paths::config_root()
        .map(|root| root.join(zoneterm_engine::platform::CONFIG_DIR))
}
pub(crate) const SETTINGS: &str = "settings.json";
pub(crate) const RECENT: &str = "recent.json";
pub(crate) const PINNED: &str = "pinned.json";
pub(crate) fn config_dir() -> Option<PathBuf> {
    #[cfg(any(test, feature = "window-test"))]
    {
        crate::workspace::window_test::test_config_dir()
    }
    #[cfg(not(any(test, feature = "window-test")))]
    user_config_dir()
}
/// Read a config file for display. Any failure gives the default.
pub(crate) fn read<T: serde::de::DeserializeOwned + Default>(name: &str) -> T {
    read_shared(name).unwrap_or_default()
}

/// Never replace a live snapshot with defaults on a transient read or parse failure.
pub(crate) fn read_shared<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    serde_json::from_slice(&fs::read(config_dir()?.join(name)).ok()?).ok()
}
/// Only a missing file can be initialized. Never replace data we could not decode.
pub(crate) fn update<T, R>(name: &str, edit: impl FnOnce(&mut T) -> io::Result<R>) -> io::Result<R>
where
    T: serde::de::DeserializeOwned + Serialize + Default,
{
    let Some(dir) = config_dir() else {
        return edit(&mut T::default());
    };
    fs::create_dir_all(&dir)?;
    update_file(&dir.join(name), edit)
}
pub(crate) fn update_file<T, R>(
    path: &Path,
    edit: impl FnOnce(&mut T) -> io::Result<R>,
) -> io::Result<R>
where
    T: serde::de::DeserializeOwned + Serialize + Default,
{
    let lock = lock_file(path)?;
    // Allow a competing instance to finish, without hanging shutdown on a stale owner.
    let start = std::time::Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) if start.elapsed().as_secs() < 2 => {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => return Err(e.into()),
        }
    }
    let mut data = read_file(path)?;
    let result = edit(&mut data)?;
    write_file(path, &serde_json::to_vec_pretty(&data)?)?;
    Ok(result)
}
fn lock_file(path: &Path) -> io::Result<fs::File> {
    // Keep the lock file on disk so every writer locks the same file.
    fs::File::create(path.with_extension("lock"))
}
fn read_file<T: serde::de::DeserializeOwned + Default>(path: &Path) -> io::Result<T> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e),
    }
}
pub(crate) fn write(name: &str, data: &impl Serialize) -> io::Result<()> {
    let Some(dir) = config_dir() else {
        return Ok(());
    };
    fs::create_dir_all(&dir)?;
    write_file(&dir.join(name), &serde_json::to_vec_pretty(data)?)
}
/// Replace `path` through a temporary file whose data reaches the disk before the rename,
/// so a crash leaves either the old or the new file.
fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = fs::File::create(&temp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

impl Settings {
    fn default_enabled() -> bool {
        true
    }

    /// Whether the file panel and the folder picker list `entry`.
    pub(crate) fn shows(&self, entry: &crate::dirs::Entry) -> bool {
        (self.show_hidden_directories || !entry.name.starts_with('.'))
            && (self.show_ignored_files || !entry.ignored)
    }

    pub(crate) fn auto_allow(&self, agent: Agent) -> bool {
        self.unreadable.is_none()
            && self
                .auto_allow
                .get(agent.command())
                .copied()
                .unwrap_or(false)
    }

    /// The clients to ask the user about. Settings that cannot be saved ask nothing.
    pub(crate) fn undecided_approvals(&self) -> impl Iterator<Item = Agent> {
        Agent::ALL.into_iter().filter(|agent| {
            self.unreadable.is_none() && !self.auto_allow.contains_key(agent.command())
        })
    }

    /// Keep every choice made before, also by an older version.
    pub(crate) fn decide_approvals(&mut self, allow: bool) {
        for agent in self.undecided_approvals().collect::<Vec<_>>() {
            self.auto_allow.insert(agent.command().into(), allow);
        }
    }

    pub(crate) fn launch_policy(&self) -> zoneterm_engine::ai::LaunchPolicy {
        zoneterm_engine::ai::LaunchPolicy {
            auto_approve: Agent::ALL.map(|agent| self.auto_allow(agent)),
            clipboard_read: self.clipboard_read,
            #[cfg(windows)]
            append_windows_system_path: self.append_windows_system_path,
            ..Default::default()
        }
    }

    pub(crate) fn toggle_auto_allow(&mut self, agent: Agent) {
        self.auto_allow
            .insert(agent.command().into(), !self.auto_allow(agent));
    }

    fn ensure_writable(&self) -> io::Result<()> {
        if let Some(error) = &self.unreadable {
            return Err(io::Error::other(tr_fmt!(
                "启动时无法读取设置文件，不会覆盖它 · {error}",
                "settings.json could not be read at startup and won't be overwritten · {error}"
            )));
        }
        Ok(())
    }

    pub fn load(cx: &gpui::App) -> Self {
        let mut value = match config_dir() {
            Some(dir) => Self::load_from(&dir.join(SETTINGS)),
            #[cfg(any(test, feature = "window-test"))]
            None => Self::default(),
            #[cfg(not(any(test, feature = "window-test")))]
            None => Self {
                restore_ai: false,
                unreadable: Some(
                    tr!("找不到配置目录", "The configuration folder is unavailable").into(),
                ),
                ..Self::default()
            },
        };
        value.resolve_fonts(cx);
        value
    }

    fn load_from(path: &Path) -> Self {
        Self::read_existing(path)
            .map(Option::unwrap_or_default)
            .unwrap_or_else(|e| Self {
                restore_ai: false,
                unreadable: Some(e.to_string()),
                ..Self::default()
            })
    }

    // Only a missing file gets the defaults. Preserve invalid files.
    fn read_existing(path: &Path) -> io::Result<Option<Self>> {
        match fs::read(path) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The startup read error, shown instead of the settings being saved.
    pub(crate) fn unreadable(&self) -> Option<&str> {
        self.unreadable.as_deref()
    }
}

type History = std::collections::BTreeMap<String, Vec<String>>;
const PINNED_LIMIT: usize = 5;

#[derive(Clone, Copy)]
pub(crate) enum DirectoryEdit {
    Visit,
    Forget,
    Pin(bool),
}

impl DirectoryEdit {
    pub fn apply(self, host: &Host, dirs: &mut Vec<String>, path: &str) {
        let known = dirs.iter().find(|dir| root::same_folder(host, dir, path));
        let path = &known.map_or(path, |dir| dir).to_owned();
        match self {
            Self::Visit => {
                dirs.retain(|p| p != path);
                dirs.insert(0, path.to_owned());
                dirs.truncate(12);
            }
            Self::Forget | Self::Pin(false) => dirs.retain(|p| p != path),
            Self::Pin(true) if dirs.len() < PINNED_LIMIT && !dirs.iter().any(|p| p == path) => {
                dirs.insert(0, path.to_owned());
            }
            Self::Pin(true) => (),
        }
    }

    pub fn save(self, host: Host, path: String, initial: Vec<String>) -> io::Result<Vec<String>> {
        let file = match self {
            Self::Visit | Self::Forget => RECENT,
            Self::Pin(_) => PINNED,
        };
        update(file, |history| Ok(self.edit(history, host, &path, initial)))
    }

    fn edit(
        self,
        history: &mut History,
        host: Host,
        path: &str,
        initial: Vec<String>,
    ) -> Vec<String> {
        let dirs = history.entry(host.name().into_owned()).or_insert(initial);
        self.apply(&host, dirs, path);
        dirs.clone()
    }
}

#[test]
fn queued_directory_edits_merge_with_other_windows_by_intent() {
    let ubuntu = Host::Wsl("Ubuntu".into());
    let mut dirs = vec!["/other".into()];
    for _ in 0..2 {
        DirectoryEdit::Pin(true).apply(&ubuntu, &mut dirs, "/local");
    }
    assert_eq!(dirs, ["/local", "/other"]);
    DirectoryEdit::Visit.apply(&ubuntu, &mut dirs, "/other");
    assert_eq!(dirs, ["/other", "/local"]);
    DirectoryEdit::Pin(false).apply(&ubuntu, &mut dirs, "/local");
    assert_eq!(dirs, ["/other"]);
    DirectoryEdit::Forget.apply(&ubuntu, &mut dirs, "/other");
    assert!(dirs.is_empty());
    // Windows ignores case, so the folder keeps the name it has in the list.
    let mut dirs = vec!["/D:/x".into(), "/D:/_Dev/\u{c4}b".into()];
    DirectoryEdit::Visit.apply(&Host::Windows, &mut dirs, "/D:/_dev/\u{e4}B");
    assert_eq!(dirs, ["/D:/_Dev/\u{c4}b", "/D:/x"]);
    DirectoryEdit::Forget.apply(&Host::Windows, &mut dirs, "/D:/X");
    assert_eq!(dirs, ["/D:/_Dev/\u{c4}b"]);
}

/// Drop the recent and pinned folders of `host`.
pub(crate) fn forget_host(host: &Host) -> io::Result<()> {
    for file in [RECENT, PINNED] {
        update(file, |history| {
            forget_folders(history, host);
            Ok(())
        })?;
    }
    Ok(())
}

fn forget_folders(history: &mut History, host: &Host) {
    // Without an entry, another window would save its own list again.
    history.entry(host.name().into_owned()).or_default().clear();
}

#[test]
fn a_removed_host_does_not_return_with_the_folders_of_another_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(RECENT);
    write_file(&path, br#"{"ssh:dev":["/a","/b"],"Ubuntu":["/keep"]}"#).unwrap();
    update_file(&path, |history| {
        forget_folders(history, &Host::Ssh("dev".into()));
        Ok(())
    })
    .unwrap();
    let saved = read_file::<History>(&path).unwrap();
    assert_eq!(saved["Ubuntu"], ["/keep"]);
    assert!(saved["ssh:dev"].is_empty());
    // Another window still shows the old folders and opens one of them.
    let dirs = update_file(&path, |history: &mut History| {
        Ok(DirectoryEdit::Visit.edit(history, Host::Ssh("dev".into()), "/b", vec!["/a".into()]))
    });
    assert_eq!(dirs.unwrap(), ["/b"]);
}

/// The hosts that have recent or pinned folders, sorted by name.
pub(crate) fn hosts_with_folders() -> Vec<Host> {
    [RECENT, PINNED]
        .into_iter()
        .filter_map(read_shared::<History>)
        .flatten()
        .filter(|(_, dirs)| !dirs.is_empty())
        .map(|(host, _)| host)
        .collect::<std::collections::BTreeSet<_>>()
        .iter()
        .map(|name| Host::from_name(name))
        .collect()
}

pub(crate) fn recent_dirs(host: &Host) -> Vec<String> {
    shared_dirs(RECENT, host).unwrap_or_default()
}

pub(crate) fn pinned_dirs(host: &Host) -> Vec<String> {
    shared_dirs(PINNED, host).unwrap_or_default()
}

pub(crate) fn shared_dirs(file: &str, host: &Host) -> Option<Vec<String>> {
    Some(
        read_shared::<History>(file)?
            .remove(&*host.name())
            .unwrap_or_default(),
    )
}

// Windows can open a file with no sharing, which makes it unreadable to others.
#[cfg(windows)]
#[test]
fn only_missing_files_can_be_initialized() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recent.json");
    assert_eq!(read_file::<History>(&path).unwrap(), History::new());
    write_file(&path, br#"{"Debian":["/keep"]}"#).unwrap();
    assert_eq!(read_file::<History>(&path).unwrap()["Debian"], ["/keep"]);
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    assert!(read_file::<History>(&path).is_err());
    assert!(write_file(&path, b"{}").is_err());
    drop(lock);
    assert_eq!(
        fs::read_dir(&dir).unwrap().count(),
        1,
        "temporary file left behind"
    );
    for bytes in [r#"{"Debian":"/old-format"}"#, "{", ""] {
        fs::write(&path, bytes).unwrap();
        let error = update_file(&path, |history: &mut History| {
            history.clear();
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&path).unwrap(), bytes.as_bytes());
    }
}

#[cfg(windows)]
#[test]
fn settings_that_could_not_be_read_are_never_overwritten() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(SETTINGS);
    let saved = Settings {
        theme: Theme::Light,
        ..Default::default()
    };
    saved.save_to(&path, &Settings::default()).unwrap();
    let lock = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let loaded = Settings::load_from(&path);
    drop(lock);
    assert!(loaded.unreadable().is_some());
    assert!(!loaded.restore_ai);
    assert!(
        Agent::ALL
            .into_iter()
            .all(|agent| !loaded.launch_policy().auto_approves(agent))
    );
    assert!(loaded.save_to(&path, &saved).is_err());
    assert_eq!(Settings::load_from(&path), saved);
}

#[test]
fn concurrent_updates_keep_every_change() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recent.json");
    std::thread::scope(|scope| {
        for host in ["Debian", "Ubuntu"] {
            let path = &path;
            scope.spawn(move || {
                update_file(path, |history: &mut History| {
                    // Hold the file between reading and writing, as a slow writer would.
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    history.insert(host.into(), vec!["/".into()]);
                    Ok(())
                })
                .unwrap();
            });
        }
    });
    let history: History = read_file(&path).unwrap();
    assert_eq!(history.len(), 2, "{history:?}");
}

#[test]
fn adding_opencode_preserves_existing_client_permissions() {
    let mut saved = serde_json::to_value(Settings::default()).unwrap();
    saved["auto_allow"] = serde_json::json!({
        "codex": false, "claude": true, "pi": true, "agy": false
    });
    let mut settings: Settings = serde_json::from_value(saved.clone()).unwrap();
    assert!(!settings.launch_policy().auto_approves(Agent::OpenCode));
    assert_eq!(
        settings.undecided_approvals().collect::<Vec<_>>(),
        [Agent::OpenCode]
    );
    settings.decide_approvals(true);
    assert_eq!(settings.undecided_approvals().count(), 0);
    saved["auto_allow"]["opencode"] = true.into();
    assert_eq!(serde_json::to_value(&settings).unwrap(), saved);
    let loaded: Settings = serde_json::from_value(saved).unwrap();
    let policy = loaded.launch_policy();
    assert!(policy.auto_approves(Agent::OpenCode));
    assert!(!policy.auto_approves(Agent::Codex));
    assert!(policy.auto_approves(Agent::Claude));
    assert!(policy.auto_approves(Agent::Pi));
    assert!(!policy.auto_approves(Agent::Antigravity));
}

#[test]
fn auto_allow_stays_off_until_chosen_and_persists_per_cli() {
    let mut settings = Settings {
        theme: Theme::Light,
        ..Default::default()
    };
    assert!(
        Agent::ALL
            .into_iter()
            .all(|agent| !settings.auto_allow(agent))
    );
    settings.decide_approvals(true);
    for selected in Agent::ALL {
        settings.toggle_auto_allow(selected);
        let saved = serde_json::to_vec(&settings).unwrap();
        settings = serde_json::from_slice(&saved).unwrap();
        for agent in Agent::ALL {
            assert_eq!(settings.auto_allow(agent), agent != selected);
        }
        settings.toggle_auto_allow(selected);
    }
    assert_eq!(settings.theme, Theme::Light);
}

#[cfg(windows)]
#[test]
fn windows_system_path_defaults_on_and_persists_when_disabled() {
    let defaults = Settings::default();
    assert!(defaults.append_windows_system_path);
    let mut legacy = serde_json::to_value(&defaults).unwrap();
    legacy
        .as_object_mut()
        .unwrap()
        .remove("append_windows_system_path");
    let mut settings: Settings = serde_json::from_value(legacy).unwrap();
    assert!(settings.launch_policy().append_windows_system_path);
    settings.append_windows_system_path = false;
    let saved = serde_json::to_vec(&settings).unwrap();
    let loaded: Settings = serde_json::from_slice(&saved).unwrap();
    assert!(!loaded.launch_policy().append_windows_system_path);
}

#[test]
fn hidden_and_ignored_entries_have_a_switch_each() {
    let entry = |name: &str, ignored| crate::dirs::Entry {
        name: name.into(),
        is_dir: true,
        ignored,
    };
    let entries = [
        entry("src", false),
        entry(".config", false),
        entry("target", true),
        entry(".cache", true),
    ];
    for (hidden, ignored, expected) in [
        (false, false, &[0][..]),
        (true, false, &[0, 1]),
        (false, true, &[0, 2]),
        (true, true, &[0, 1, 2, 3]),
    ] {
        let settings = Settings {
            show_hidden_directories: hidden,
            show_ignored_files: ignored,
            ..Default::default()
        };
        let shown = (0..4).filter(|&i| settings.shows(&entries[i]));
        assert_eq!(shown.collect::<Vec<_>>(), expected);
    }
    assert!(!Settings::default().show_ignored_files);
}

#[test]
fn preview_line_numbers_default_on_and_persist_when_hidden() {
    let mut settings = Settings::default();
    assert!(settings.preview_line_numbers);
    settings.preview_line_numbers = false;
    let mut saved = serde_json::to_value(&settings).unwrap();
    assert_eq!(settings, serde_json::from_value(saved.clone()).unwrap());
    saved
        .as_object_mut()
        .unwrap()
        .remove("preview_line_numbers");
    assert_eq!(Settings::default(), serde_json::from_value(saved).unwrap());
}

#[test]
fn settings_round_trip_and_follow_appearance() {
    assert!(Settings::default().sidebar_hidden);
    assert!(Settings::default().restore_ai);
    let mut prefs = Settings {
        language: LanguagePreference::En,
        theme: Theme::System,
        terminal_theme: TerminalDefault::Custom(Theme::Dracula),
        sidebar_font: "微软雅黑".into(),
        sidebar_hidden: false,
        compact_ui: true,
        show_hidden_directories: true,
        restore_ai: false,
        clipboard_read: true,
        keep_awake: true,
        system_notifications: true,
        picker_size: Some(gpui::size(gpui::px(842.), gpui::px(534.))),
        terminal_size: 22,
        ..Default::default()
    };
    prefs
        .shortcuts
        .bind(
            crate::shortcuts::Action::Next,
            &gpui::Keystroke::parse("f6").unwrap(),
        )
        .unwrap();
    let encoded = serde_json::to_vec(&prefs).unwrap();
    assert_eq!(prefs, serde_json::from_slice(&encoded).unwrap());
    // Older files lack the AI restore and banner switches and some picker preferences.
    let mut legacy = serde_json::to_value(&prefs).unwrap();
    legacy.as_object_mut().unwrap().remove("restore_ai");
    prefs.restore_ai = true;
    assert_eq!(prefs, serde_json::from_value(legacy.clone()).unwrap());
    legacy
        .as_object_mut()
        .unwrap()
        .remove("system_notifications");
    prefs.system_notifications = false;
    assert!(!Settings::default().system_notifications);
    assert_eq!(prefs, serde_json::from_value(legacy.clone()).unwrap());
    legacy.as_object_mut().unwrap().remove("clipboard_read");
    prefs.clipboard_read = false;
    assert_eq!(prefs, serde_json::from_value(legacy.clone()).unwrap());
    legacy.as_object_mut().unwrap().remove("keep_awake");
    prefs.keep_awake = false;
    assert_eq!(prefs, serde_json::from_value(legacy.clone()).unwrap());
    legacy.as_object_mut().unwrap().remove("compact_ui");
    prefs.compact_ui = false;
    assert!(!Settings::default().compact_ui);
    assert_eq!(prefs, serde_json::from_value(legacy.clone()).unwrap());
    legacy.as_object_mut().unwrap().remove("directory_themes");
    assert_eq!(prefs, serde_json::from_value(legacy.clone()).unwrap());
    legacy.as_object_mut().unwrap().remove("picker_size");
    prefs.picker_size = None;
    assert_eq!(prefs, serde_json::from_value(legacy.clone()).unwrap());
    legacy
        .as_object_mut()
        .unwrap()
        .remove("show_hidden_directories");
    prefs.show_hidden_directories = false;
    assert_eq!(prefs, serde_json::from_value(legacy).unwrap());
    assert!(!Settings::default().show_hidden_directories);
    let mut full = serde_json::to_value(Settings::default()).unwrap();
    assert!(serde_json::from_value::<Settings>(full.clone()).is_ok());
    for (field, value) in [
        ("/language", serde_json::json!("unknown")),
        ("/terminal_scheme", serde_json::json!("unknown")),
        (
            "/shortcuts",
            serde_json::json!({"open": crate::shortcuts::Action::New.default_key()}),
        ),
    ] {
        let mut data = full.clone();
        *data.pointer_mut(field).unwrap() = value;
        assert!(serde_json::from_value::<Settings>(data).is_err(), "{field}");
    }
    let mut stale = full.clone();
    stale
        .as_object_mut()
        .unwrap()
        .insert("stale".into(), serde_json::json!(1));
    assert!(serde_json::from_value::<Settings>(stale).is_err());
    full.as_object_mut().unwrap().remove("theme");
    assert!(serde_json::from_value::<Settings>(full).is_err());
    assert!(prefs.theme.is_light(WindowAppearance::Light));
    assert!(!prefs.theme.is_light(WindowAppearance::Dark));
    assert!(!Theme::Dark.is_light(WindowAppearance::Light));
    assert!(Theme::Light.is_light(WindowAppearance::Dark));
}
