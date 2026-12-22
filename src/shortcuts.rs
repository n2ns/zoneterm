use gpui::{Keystroke, Modifiers};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

// One table defines setting names, display order, labels and default bindings.
macro_rules! actions {
    ($($(#[$attr:meta])* $action:ident => ($zh:literal, $en:literal, $key:literal)),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub(crate) enum Action { $($(#[$attr])* $action),+ }

        impl Action {
            pub const ALL: [Self; [$(stringify!($action)),+].len()] = [$(Self::$action),+];

            pub fn label(self) -> &'static str {
                match self { $(Self::$action => tr!($zh, $en)),+ }
            }

            fn labels(self) -> [&'static str; 2] {
                match self { $(Self::$action => [$zh, $en]),+ }
            }

            fn name(self) -> &'static str {
                match self { $(Self::$action => stringify!($action)),+ }
            }

            pub fn default_key(self) -> &'static str {
                #[cfg(target_os = "macos")]
                if let Some(key) = mac_default(self) {
                    return key;
                }
                match self { $(Self::$action => $key),+ }
            }
        }
    };
}

actions! {
    New => ("新建终端", "New Terminal", "Ctrl+N"),
    Open => ("打开目录", "Open Folder", ""),
    Connect => ("连接 SSH 主机", "Connect to SSH Host", ""),
    Search => ("搜索终端和目录", "Search Terminals and Folders", ""),
    Next => ("下一个终端", "Next Terminal", "Ctrl+Tab"),
    Previous => ("上一个终端", "Previous Terminal", ""),
    ToggleSidebar => ("切换左侧边栏（收起／展开）", "Toggle Sidebar", ""),
    Terminals => ("全部终端", "All Terminals", ""),
    Rename => ("重命名终端", "Rename Terminal", ""),
    Close => ("关闭当前终端", "Close Terminal", ""),
    Settings => ("设置", "Settings", ""),
    #[serde(alias = "minimal")]
    Fullscreen => ("全屏模式", "Full Screen", "F11"),
    Paste => ("粘贴", "Paste", "Shift+Insert"),
    PageUp => ("向上翻页", "Page Up", "Shift+PageUp"),
    PageDown => ("向下翻页", "Page Down", "Shift+PageDown"),
    Split => ("拆分当前窗格", "Split Current Pane", ""),
    Collapse => ("收起当前窗格", "Collapse Pane", ""),
    Columns => ("左右分屏", "Split Left/Right", ""),
    Rows => ("上下分屏", "Split Top/Bottom", ""),
    Grid => ("四宫格", "2×2 Grid", ""),
    History => ("AI 历史会话", "AI History", ""),
    NextCompleted => ("下一个已完成的 AI 任务", "Next Completed AI Task", "F8"),
    NextPending => ("下一个待决策的 AI 任务", "Next AI Awaiting Input", "F9"),
    Handoff => ("将选区交给其他 AI", "Hand Off Selection to AI", ""),
    Find => ("查找终端内容", "Find in Terminal", "Ctrl+F"),
    ZoomIn => ("增大终端字号", "Increase Terminal Font Size", ""),
    ZoomOut => ("减小终端字号", "Decrease Terminal Font Size", ""),
    Workspace1 => ("切换到工作区 1", "Switch to Workspace 1", "Ctrl+1"),
    Workspace2 => ("切换到工作区 2", "Switch to Workspace 2", "Ctrl+2"),
    Workspace3 => ("切换到工作区 3", "Switch to Workspace 3", "Ctrl+3"),
    Workspace4 => ("切换到工作区 4", "Switch to Workspace 4", "Ctrl+4"),
    Workspace5 => ("切换到工作区 5", "Switch to Workspace 5", "Ctrl+5"),
    Workspace6 => ("切换到工作区 6", "Switch to Workspace 6", "Ctrl+6"),
    Workspace7 => ("切换到工作区 7", "Switch to Workspace 7", "Ctrl+7"),
    Workspace8 => ("切换到工作区 8", "Switch to Workspace 8", "Ctrl+8"),
    Workspace9 => ("切换到工作区 9", "Switch to Workspace 9", "Ctrl+9"),
}

/// macOS leaves Ctrl to the shell and gives application commands to Cmd. F11 shows the
/// desktop there, so full screen takes Cmd+Enter as in iTerm2.
#[cfg(target_os = "macos")]
fn mac_default(action: Action) -> Option<&'static str> {
    Some(match action {
        Action::New => "Cmd+N",
        Action::Open => "Cmd+O",
        Action::Search => "Cmd+P",
        Action::Settings => "Cmd+,",
        Action::Fullscreen => "Cmd+Enter",
        Action::Paste => "Cmd+V",
        Action::Find => "Cmd+F",
        Action::Workspace1 => "Cmd+1",
        Action::Workspace2 => "Cmd+2",
        Action::Workspace3 => "Cmd+3",
        Action::Workspace4 => "Cmd+4",
        Action::Workspace5 => "Cmd+5",
        Action::Workspace6 => "Cmd+6",
        Action::Workspace7 => "Cmd+7",
        Action::Workspace8 => "Cmd+8",
        Action::Workspace9 => "Cmd+9",
        _ => return None,
    })
}

const WORKSPACES: [Action; 9] = [
    Action::Workspace1,
    Action::Workspace2,
    Action::Workspace3,
    Action::Workspace4,
    Action::Workspace5,
    Action::Workspace6,
    Action::Workspace7,
    Action::Workspace8,
    Action::Workspace9,
];

// Store only overrides. A missing entry inherits the default, and an empty string unbinds it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub(crate) struct Shortcuts(BTreeMap<Action, String>);

impl Shortcuts {
    pub fn key(&self, action: Action) -> &str {
        self.0
            .get(&action)
            .map_or(action.default_key(), String::as_str)
    }

    pub fn filtered(&self, query: &str) -> Vec<Action> {
        let normalize = |text: &str| {
            text.chars()
                .filter(|c| !c.is_whitespace())
                .map(|c| c.to_ascii_lowercase())
                .collect::<String>()
        };
        let query = normalize(query);
        if query.is_empty() {
            return Action::ALL.to_vec();
        }
        let matches = |text: &str| normalize(text).contains(&query);
        Action::ALL
            .into_iter()
            .filter(|&action| {
                let binding = self.key(action);
                action.labels().into_iter().any(matches)
                    || matches(action.name())
                    || matches(binding)
                    || (binding.is_empty() && (matches("未绑定") || matches("Unbound")))
                    || matches(action.default_key())
                    || (action == Action::ToggleSidebar
                        && [
                            "侧栏",
                            "展开侧边栏",
                            "收起侧边栏",
                            "切换侧边栏",
                            "展开左侧边栏",
                            "收起左侧边栏",
                            "Show Sidebar",
                            "Hide Sidebar",
                        ]
                        .into_iter()
                        .any(matches))
            })
            .collect()
    }

    pub fn resolve(&self, key: &Keystroke) -> Option<Action> {
        let prefix = modifier(key.modifiers)?;
        if prefix.is_empty() && !key.key.starts_with(['f', 'F']) {
            return None;
        }
        Action::ALL.into_iter().find(|&action| {
            self.key(action)
                .strip_prefix(prefix)
                .is_some_and(|name| name.eq_ignore_ascii_case(&key.key))
        })
    }

    pub fn bind(&mut self, action: Action, key: &Keystroke) -> Result<(), String> {
        let prefix = modifier(key.modifiers).ok_or(if cfg!(target_os = "macos") {
            tr!(
                "只能使用一个修饰键，支持 Cmd、Ctrl、Option 或 Shift",
                "Use only one modifier key: Cmd, Ctrl, Option or Shift."
            )
        } else {
            tr!(
                "只能使用一个修饰键，支持 Ctrl、Alt 或 Shift",
                "Use only one modifier key: Ctrl, Alt or Shift."
            )
        })?;
        self.assign(action, canonical(prefix, &key.key)?)
    }

    pub fn clear(&mut self, action: Action) {
        if action != Action::Fullscreen {
            self.store(action, String::new());
        }
    }

    pub fn reset(&mut self, action: Action) -> Result<(), String> {
        self.assign(action, action.default_key().into())
    }

    /// Check the batch as a whole so key swaps work. Reverting an edit can
    /// reclaim another key in either the window or the merged file.
    pub fn resolve_conflicts(&self, previous: &Self, disk: &Self) -> Option<Self> {
        if self == previous || previous == disk {
            return None;
        }
        let mut local = self.clone();
        while let Some(action) = Action::ALL.into_iter().find(|&action| {
            let key = local.key(action);
            !key.is_empty()
                && key != previous.key(action)
                && Action::ALL.into_iter().any(|other| {
                    local.key(other) == previous.key(other)
                        && (disk.key(other) == key || previous.key(other) == key)
                })
        }) {
            local.store(action, previous.key(action).to_owned());
        }
        (local != *self).then_some(local)
    }

    fn assign(&mut self, action: Action, value: String) -> Result<(), String> {
        if !value.is_empty()
            && let Some(other) = Action::ALL
                .into_iter()
                .find(|&a| a != action && self.key(a) == value)
        {
            return Err(tr_fmt!(
                "{value} 已用于「{}」",
                "{value} is already assigned to “{}”.",
                other.label()
            ));
        }
        self.store(action, value);
        Ok(())
    }

    fn store(&mut self, action: Action, value: String) {
        if value == action.default_key() {
            self.0.remove(&action);
        } else {
            self.0.insert(action, value);
        }
    }
}

fn modifier(m: Modifiers) -> Option<&'static str> {
    if (m.platform && !cfg!(target_os = "macos")) || m.function || m.number_of_modifiers() > 1 {
        return None;
    }
    Some(if m.platform {
        "Cmd+"
    } else if m.control {
        "Ctrl+"
    } else if m.alt {
        "Alt+"
    } else if m.shift {
        "Shift+"
    } else {
        ""
    })
}

fn canonical(prefix: &str, name: &str) -> Result<String, &'static str> {
    let mut named = "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12 Tab Backspace Enter Space \
        Insert Delete Home End PageUp PageDown Up Down Left Right"
        .split_ascii_whitespace();
    if let Some(key) = named.find(|key| key.eq_ignore_ascii_case(name)) {
        if (prefix == "Alt+" && matches!(key, "F4" | "Tab" | "Space"))
            || (prefix == "Cmd+" && matches!(key, "Tab" | "Space"))
        {
            return Err(tr!(
                "这个组合键由系统使用",
                "This shortcut is reserved by the system."
            ));
        }
        if prefix == "Shift+" && key == "Space" {
            return Err(tr!(
                "请保留 Shift+Space 用于文本输入",
                "Keep Shift+Space available for text input."
            ));
        }
        if !prefix.is_empty() || key.starts_with('F') {
            return Ok(format!("{prefix}{key}"));
        }
    } else if matches!(prefix, "Ctrl+" | "Alt+" | "Cmd+")
        && name.len() == 1
        && name.as_bytes()[0].is_ascii_graphic()
    {
        let key = name.to_ascii_uppercase();
        // The application menu keeps Quit, Hide and Minimize.
        if prefix == "Cmd+" && matches!(key.as_str(), "Q" | "H" | "M") {
            return Err(tr!(
                "这个组合键由系统使用",
                "This shortcut is reserved by the system."
            ));
        }
        return Ok(format!("{prefix}{key}"));
    }
    Err(if cfg!(target_os = "macos") {
        tr!(
            "请用 Cmd、Ctrl 或 Option 组合键、Shift 加功能或导航键，或单独按 F1–F12",
            "Use Cmd, Ctrl or Option with a key, Shift with a function or navigation key, or F1–F12 alone."
        )
    } else {
        tr!(
            "请用 Ctrl 或 Alt 组合键、Shift 加功能或导航键，或单独按 F1–F12",
            "Use Ctrl or Alt with a key, Shift with a function or navigation key, or F1–F12 alone."
        )
    })
}

impl<'de> Deserialize<'de> for Shortcuts {
    /// Accept exactly what the editor saves: known actions, canonical keys, no duplicates.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut result = Self::default();
        let bindings = BTreeMap::<Action, String>::deserialize(deserializer)?;
        for action in [Action::Find, Action::NextPending, Action::NextCompleted] {
            if !bindings.contains_key(&action)
                && bindings.values().any(|key| key == action.default_key())
            {
                result.clear(action);
            }
        }
        // Earlier releases allowed Ctrl+1 through Ctrl+9 as custom shortcuts.
        // Let an existing assignment take precedence over a new implicit default.
        if WORKSPACES
            .iter()
            .all(|action| !bindings.contains_key(action))
        {
            for action in WORKSPACES {
                if bindings.values().any(|key| key == action.default_key()) {
                    result.clear(action);
                }
            }
        }
        for (action, text) in bindings {
            if text.is_empty() {
                if action == Action::Fullscreen {
                    return Err(D::Error::custom("full screen needs a shortcut"));
                }
            } else {
                let (prefix, key) = match text.split_once('+') {
                    Some((prefix, key)) => (format!("{prefix}+"), key),
                    None => (String::new(), text.as_str()),
                };
                let valid = (matches!(prefix.as_str(), "Ctrl+" | "Alt+" | "Shift+" | "")
                    || (cfg!(target_os = "macos") && prefix == "Cmd+"))
                    && canonical(&prefix, key).is_ok_and(|key| key == text);
                if !valid {
                    return Err(D::Error::custom(format!("invalid shortcut {text:?}")));
                }
            }
            result.store(action, text);
        }
        let mut seen = std::collections::BTreeSet::new();
        for action in Action::ALL {
            let key = result.key(action);
            if !key.is_empty() && !seen.insert(key) {
                return Err(D::Error::custom(format!("{key} is bound twice")));
            }
        }
        Ok(result)
    }
}

// These tests use the Windows default keys.
#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::*;

    fn key(value: &'static str) -> Keystroke {
        Keystroke::parse(value).unwrap()
    }

    #[test]
    fn defaults_keep_terminal_keys_available() {
        let map = Shortcuts::default();
        for (value, action) in [
            ("ctrl-n", Action::New),
            ("ctrl-f", Action::Find),
            ("ctrl-tab", Action::Next),
            ("f8", Action::NextCompleted),
            ("f9", Action::NextPending),
            ("f11", Action::Fullscreen),
            ("shift-insert", Action::Paste),
            ("shift-pageup", Action::PageUp),
            ("shift-pagedown", Action::PageDown),
        ] {
            assert_eq!(map.resolve(&key(value)), Some(action));
        }
        for value in [
            "ctrl-c",
            "ctrl-o",
            "ctrl-p",
            "ctrl-u",
            "tab",
            "shift-tab",
            "space",
            "enter",
            "a",
        ] {
            assert_eq!(map.resolve(&key(value)), None);
        }
    }

    #[test]
    fn folder_and_search_keys_are_opt_in_and_reset_to_unbound() {
        let mut map = Shortcuts::default();
        for (action, stroke) in [(Action::Open, "ctrl-o"), (Action::Search, "ctrl-p")] {
            assert_eq!(map.key(action), "");
            map.bind(action, &key(stroke)).unwrap();
            let saved = serde_json::to_string(&map).unwrap();
            map = serde_json::from_str(&saved).unwrap();
            assert_eq!(map.resolve(&key(stroke)), Some(action));
            map.reset(action).unwrap();
            assert_eq!(map.resolve(&key(stroke)), None);
        }
        assert_eq!(map, Shortcuts::default());
        assert_eq!(map.resolve(&key("ctrl-f")), Some(Action::Find));
    }

    #[test]
    fn workspace_bindings_support_search_customization_and_reset() {
        let mut map = Shortcuts::default();
        assert_eq!(map.filtered("工作区"), WORKSPACES);
        assert_eq!(map.filtered("switch to workspace"), WORKSPACES);
        for (i, action) in WORKSPACES.into_iter().enumerate() {
            let digit = i + 1;
            let stroke = Keystroke {
                key: digit.to_string(),
                modifiers: Modifiers::control(),
                ..Keystroke::default()
            };
            assert_eq!(map.resolve(&stroke), Some(action));
            assert_eq!(map.filtered(&format!("ctrl + {digit}")), [action]);
            assert!(map.bind(Action::New, &stroke).is_err());
        }
        assert_eq!(map.resolve(&key("ctrl-0")), None);
        map.bind(Action::Workspace1, &key("alt-1")).unwrap();
        assert_eq!(map.resolve(&key("ctrl-1")), None);
        assert_eq!(map.resolve(&key("alt-1")), Some(Action::Workspace1));
        map.reset(Action::Workspace1).unwrap();
        assert_eq!(map, Shortcuts::default());
    }

    #[test]
    fn existing_keys_take_precedence_over_find_and_pending_defaults() {
        let map: Shortcuts = serde_json::from_str(r#"{"split":"Ctrl+F","grid":"F9"}"#).unwrap();
        assert_eq!(map.resolve(&key("ctrl-f")), Some(Action::Split));
        assert_eq!(map.resolve(&key("f9")), Some(Action::Grid));
        assert_eq!(map.key(Action::NextPending), "");
        assert_eq!(map.key(Action::Find), "");
    }

    #[test]
    fn existing_shortcuts_take_precedence_over_new_workspace_defaults() {
        let mut map: Shortcuts =
            serde_json::from_str(r#"{"split":"Ctrl+1","grid":"Ctrl+9"}"#).unwrap();
        assert_eq!(map.resolve(&key("ctrl-1")), Some(Action::Split));
        assert_eq!(map.resolve(&key("ctrl-9")), Some(Action::Grid));
        assert_eq!(map.resolve(&key("ctrl-2")), Some(Action::Workspace2));
        assert_eq!(map.key(Action::Workspace1), "");
        assert_eq!(map.key(Action::Workspace9), "");
        assert!(map.reset(Action::Workspace1).is_err());
        let saved = serde_json::to_string(&map).unwrap();
        assert_eq!(serde_json::from_str::<Shortcuts>(&saved).unwrap(), map);
        map.clear(Action::Split);
        map.reset(Action::Workspace1).unwrap();
        assert_eq!(map.resolve(&key("ctrl-1")), Some(Action::Workspace1));
    }

    #[test]
    fn filter_matches_labels_current_and_default_keys_in_action_order() {
        let mut map = Shortcuts::default();
        map.bind(Action::Next, &key("f6")).unwrap();
        assert_eq!(map.filtered("   "), Action::ALL);
        for query in ["侧边栏", "侧栏", "展开侧边栏", "收起侧边栏", "side bar"] {
            assert_eq!(map.filtered(query), [Action::ToggleSidebar], "{query}");
        }
        assert_eq!(map.filtered("aI 历史"), [Action::History]);
        assert_eq!(map.filtered("new TERMINAL"), [Action::New]);
        assert_eq!(map.filtered("open folder"), [Action::Open]);
        assert_eq!(map.filtered("show sidebar"), [Action::ToggleSidebar]);
        assert_eq!(map.filtered("unbound"), map.filtered("未绑定"));
        assert_eq!(map.filtered("Ctrl + n"), [Action::New]);
        assert_eq!(map.filtered("F6"), [Action::Next]);
        assert_eq!(map.filtered("cTrL + taB"), [Action::Next]);
        assert_eq!(map.filtered("翻页"), [Action::PageUp, Action::PageDown]);
        assert!(map.filtered("未绑定").contains(&Action::Rename));
        assert!(map.filtered("not-found").is_empty());
    }

    #[test]
    fn merge_rechecks_reclaimed_keys_without_rejecting_swaps() {
        let start = Shortcuts::default();
        let mut disk = start.clone();
        disk.bind(Action::Next, &key("f6")).unwrap();
        let mut local = start.clone();
        local.bind(Action::Find, &key("f6")).unwrap();
        local.bind(Action::New, &key("ctrl-f")).unwrap();
        assert_eq!(local.resolve_conflicts(&start, &disk), Some(start.clone()));
        local.bind(Action::Find, &key("ctrl-n")).unwrap();
        assert_eq!(local.resolve_conflicts(&start, &disk), None);
    }

    #[test]
    fn invalid_or_conflicting_assignments_do_not_change_bindings() {
        let mut map = Shortcuts::default();
        for value in [
            "x",
            "tab",
            "escape",
            "ctrl-escape",
            "shift-a",
            "alt-space",
            "alt-f4",
            "alt-tab",
            "ctrl-shift-b",
            "alt-ctrl-q",
            "win-p",
            "fn-delete",
            "f13",
        ] {
            assert!(map.bind(Action::Next, &key(value)).is_err(), "{value}");
        }
        let error = map.bind(Action::New, &key("ctrl-f")).unwrap_err();
        assert!(error.contains(Action::Find.label()));
        map.clear(Action::Fullscreen);
        assert_eq!(map, Shortcuts::default());
        map.clear(Action::New);
        map.bind(Action::Previous, &key("ctrl-n")).unwrap();
        assert!(map.reset(Action::New).is_err());
        assert_eq!(map.resolve(&key("ctrl-n")), Some(Action::Previous));
        map.reset(Action::Previous).unwrap();
        map.reset(Action::New).unwrap();
        assert_eq!(map, Shortcuts::default());
    }

    #[test]
    fn swapped_and_unbound_keys_survive_reload() {
        let mut map = Shortcuts::default();
        map.clear(Action::Find);
        map.bind(Action::New, &key("ctrl-f")).unwrap();
        map.bind(Action::Find, &key("ctrl-n")).unwrap();
        map.bind(Action::Previous, &key("alt-left")).unwrap();
        map.clear(Action::NextCompleted);
        map.bind(Action::Fullscreen, &key("f8")).unwrap();
        map.clear(Action::Paste);
        let saved = serde_json::to_string(&map).unwrap();
        let loaded: Shortcuts = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded, map);
        assert_eq!(loaded.key(Action::Previous), "Alt+Left");
        assert_eq!(loaded.resolve(&key("shift-insert")), None);
        assert_eq!(loaded.resolve(&key("f11")), None);
        assert_eq!(loaded.resolve(&key("f8")), Some(Action::Fullscreen));
    }

    #[test]
    fn fullscreen_inherits_legacy_shortcut_and_keeps_an_exit_key() {
        let mut map: Shortcuts = serde_json::from_str(r#"{"minimal":"F8"}"#).unwrap();
        map.clear(Action::Fullscreen);
        assert_eq!(map.resolve(&key("f8")), Some(Action::Fullscreen));
        assert_eq!(map.resolve(&key("f11")), None);
        assert_eq!(
            serde_json::to_string(&map).unwrap(),
            r#"{"fullscreen":"F8","next_completed":""}"#
        );
        map.reset(Action::Fullscreen).unwrap();
        assert_eq!(map.resolve(&key("f11")), Some(Action::Fullscreen));
    }

    #[test]
    fn only_bindings_the_editor_can_produce_load() {
        let map: Shortcuts = serde_json::from_str(r#"{"new":"Alt+T","open":""}"#).unwrap();
        assert_eq!(map.key(Action::New), "Alt+T");
        assert_eq!(map.key(Action::Open), "");
        for saved in [
            r#"{"new":"Alt+t"}"#,
            r#"{"new":"alt+T"}"#,
            r#"{"new":"Win+T"}"#,
            r#"{"minimal":""}"#,
            r#"{"fullscreen":""}"#,
            r#"{"next":"Tab"}"#,
            r#"{"paste":1}"#,
            r#"{"unknown":"F3"}"#,
            r#"{"open":"Ctrl+N"}"#,
            r#"{"new":"F11"}"#,
            r#"{"workspace2":"Ctrl+1"}"#,
            r#"{"split":"Ctrl+1","grid":"Ctrl+1"}"#,
            "null",
            "[]",
        ] {
            assert!(serde_json::from_str::<Shortcuts>(saved).is_err(), "{saved}");
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod mac_tests {
    use super::*;

    fn key(value: &'static str) -> Keystroke {
        Keystroke::parse(value).unwrap()
    }

    #[test]
    fn defaults_use_cmd_and_leave_ctrl_to_the_shell() {
        let map = Shortcuts::default();
        for (value, action) in [
            ("cmd-n", Action::New),
            ("cmd-o", Action::Open),
            ("cmd-p", Action::Search),
            ("cmd-,", Action::Settings),
            ("cmd-f", Action::Find),
            ("cmd-v", Action::Paste),
            ("cmd-enter", Action::Fullscreen),
            ("cmd-1", Action::Workspace1),
            ("cmd-9", Action::Workspace9),
            ("ctrl-tab", Action::Next),
            ("f8", Action::NextCompleted),
            ("f9", Action::NextPending),
            ("shift-pageup", Action::PageUp),
        ] {
            assert_eq!(map.resolve(&key(value)), Some(action), "{value}");
        }
        for value in [
            "ctrl-n", "ctrl-c", "ctrl-f", "ctrl-1", "alt-b", "f11", "cmd-q",
        ] {
            assert_eq!(map.resolve(&key(value)), None, "{value}");
        }
    }

    #[test]
    fn cmd_bindings_save_load_and_keep_system_keys() {
        let mut map = Shortcuts::default();
        map.bind(Action::Close, &key("cmd-w")).unwrap();
        assert_eq!(map.key(Action::Close), "Cmd+W");
        assert_eq!(map.resolve(&key("cmd-w")), Some(Action::Close));
        for value in [
            "cmd-q",
            "cmd-h",
            "cmd-m",
            "cmd-tab",
            "cmd-space",
            "cmd-shift-n",
        ] {
            assert!(map.bind(Action::Rename, &key(value)).is_err(), "{value}");
        }
        let saved = serde_json::to_string(&map).unwrap();
        assert_eq!(saved, r#"{"close":"Cmd+W"}"#);
        assert_eq!(serde_json::from_str::<Shortcuts>(&saved).unwrap(), map);
        assert!(serde_json::from_str::<Shortcuts>(r#"{"close":"Cmd+Q"}"#).is_err());
    }
}
