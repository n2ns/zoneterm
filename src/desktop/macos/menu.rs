//! The macOS menu bar: its items, their action types and the keys that they show.
use crate::shortcuts::{Action, Shortcuts};
use engine::app_name;
use engine::tr;
use gpui::{App, KeyBinding, KeyBindingContextPredicate, Menu, MenuItem, SystemMenuType};
use std::rc::Rc;

/// Call a macro with every window command that the menu bar offers.
macro_rules! menu_commands {
    ($with:ident) => {
        $with! {
            New,
            Open,
            Connect,
            History,
            Close,
            Settings,
            Rename,
            Paste,
            Handoff,
            Find,
            ToggleSidebar,
            Split,
            Columns,
            Rows,
            Grid,
            Collapse,
            Next,
            Search,
            NextCompleted,
            NextPending,
            Fullscreen,
        }
    };
}
pub(crate) use menu_commands;

// macOS enables a menu item only while the focused element handles its action type, so each
// command needs a type of its own.
macro_rules! commands {
    ($($name:ident),+ $(,)?) => {
        pub(crate) mod command {
            gpui::actions!(n2n, [$($name),+]);
        }

        fn command(action: Action) -> MenuItem {
            match action {
                $(Action::$name => MenuItem::action(action.label(), command::$name),)+
                _ => unreachable!("{action:?} is not in the menu bar"),
            }
        }

        fn command_bindings(shortcuts: &Shortcuts, cx: &App) -> Vec<KeyBinding> {
            let mut bindings = Vec::new();
            $(
                let key = shortcuts.key(Action::$name);
                if !key.is_empty() {
                    bindings.push(binding(&keystroke(key), Box::new(command::$name), cx));
                }
            )+
            bindings
        }
    };
}

menu_commands!(commands);

gpui::actions!(
    n2n,
    [About, Quit, Hide, HideOthers, ShowAll, Minimize, Zoom, Tip]
);

// A menu item shows the key of its action's binding. The bindings sit in a context that no
// element has, so the workspace key handler still receives every key. AppKit runs a menu item
// for a key equivalent that the window leaves unhandled, such as Cmd+Q.
fn binding(keys: &str, action: Box<dyn gpui::Action>, cx: &App) -> KeyBinding {
    let context = KeyBindingContextPredicate::parse("MenuBar").expect("valid context");
    KeyBinding::load(keys, action, Some(Rc::new(context)), false, None, cx)
        .expect("shortcuts are stored in canonical form")
}

/// GPUI's form of a stored shortcut, such as `cmd-n` for `Cmd+N`. GPUI gives AppKit the key
/// name itself for Tab and Enter, which AppKit shows as T and E, and it splits bindings at
/// whitespace, so their own characters do not work. The menu shows these two keys by their
/// symbols instead. The bindings only label the menu, and the window handles the keys.
fn keystroke(key: &str) -> String {
    let (modifier, key) = key.split_once('+').unwrap_or(("", key));
    let key = match key {
        "Tab" => "⇥".to_owned(),
        "Enter" => "↩".to_owned(),
        key => key.to_ascii_lowercase(),
    };
    if modifier.is_empty() {
        key
    } else {
        format!("{}-{key}", modifier.to_ascii_lowercase())
    }
}

/// A key the application menu keeps: Quit, Hide, Hide Others or Minimize.
pub(crate) fn system_key(key: &gpui::Keystroke) -> bool {
    let m = key.modifiers;
    let cmd = m.platform && !m.control && !m.shift && !m.function;
    cmd && match key.key.as_str() {
        "q" | "m" => !m.alt,
        "h" => true,
        _ => false,
    }
}

/// Show the menus in the current language with the current shortcuts. Call again when either
/// changes.
pub(crate) fn install(shortcuts: &Shortcuts, cx: &mut App) {
    let mut bindings = command_bindings(shortcuts, cx);
    bindings.extend([
        binding("cmd-h", Box::new(Hide), cx),
        binding("alt-cmd-h", Box::new(HideOthers), cx),
        binding("cmd-q", Box::new(Quit), cx),
        binding("cmd-m", Box::new(Minimize), cx),
    ]);
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
    cx.set_menus([
        Menu::new(app_name!()).items([
            MenuItem::action(
                tr!(
                    concat!("关于 ", app_name!()),
                    concat!("About ", app_name!())
                ),
                About,
            ),
            MenuItem::separator(),
            command(Action::Settings),
            MenuItem::separator(),
            MenuItem::os_submenu(tr!("服务", "Services"), SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(
                tr!(concat!("隐藏 ", app_name!()), concat!("Hide ", app_name!())),
                Hide,
            ),
            MenuItem::action(tr!("隐藏其他", "Hide Others"), HideOthers),
            MenuItem::action(tr!("全部显示", "Show All"), ShowAll),
            MenuItem::separator(),
            MenuItem::action(
                tr!(concat!("退出 ", app_name!()), concat!("Quit ", app_name!())),
                Quit,
            ),
        ]),
        Menu::new(tr!("文件", "File")).items([
            command(Action::New),
            command(Action::Open),
            command(Action::Connect),
            command(Action::History),
            MenuItem::separator(),
            command(Action::Close),
        ]),
        Menu::new(tr!("编辑", "Edit"))
            .items([Action::Rename, Action::Paste, Action::Handoff, Action::Find].map(command)),
        Menu::new(tr!("视图", "View")).items([
            command(Action::ToggleSidebar),
            MenuItem::separator(),
            command(Action::Split),
            command(Action::Columns),
            command(Action::Rows),
            command(Action::Grid),
            command(Action::Collapse),
            MenuItem::separator(),
            command(Action::Next),
            command(Action::Search),
            command(Action::NextCompleted),
            command(Action::NextPending),
            MenuItem::separator(),
            command(Action::Fullscreen),
        ]),
        Menu::new(tr!("窗口", "Window")).items([
            MenuItem::action(tr!("最小化", "Minimize"), Minimize),
            MenuItem::action(tr!("缩放", "Zoom"), Zoom),
        ]),
        // Mouse gestures from the title-bar Help menu. Nothing handles Tip, so they show as
        // disabled notes.
        Menu::new(tr!("帮助", "Help")).items([
            MenuItem::action(
                tr!("调整列顺序：拖动顶部标签", "Reorder Columns: Drag a Tab"),
                Tip,
            ),
            MenuItem::action(
                tr!(
                    "关闭终端：中键点击标签",
                    "Close Terminal: Middle-Click a Tab"
                ),
                Tip,
            ),
        ]),
    ]);
}

#[test]
fn stored_shortcuts_convert_to_gpui_keystrokes() {
    use gpui::{Keystroke, OperatingSystem};
    // Named keys take any single modifier, and characters take Cmd, Ctrl or Alt.
    let named = "F1 F12 Tab Backspace Enter Space Insert Delete Home End PageUp PageDown Up Left";
    let keys = named
        .split_ascii_whitespace()
        .map(|key| (key.to_owned(), &["", "Cmd+", "Ctrl+", "Alt+", "Shift+"][..]))
        .chain(('!'..='~').map(|c| {
            (
                c.to_ascii_uppercase().to_string(),
                &["Cmd+", "Ctrl+", "Alt+"][..],
            )
        }));
    for (key, prefixes) in keys {
        for &prefix in prefixes {
            let stored = format!("{prefix}{key}");
            let parsed = Keystroke::parse_with_os(&keystroke(&stored), OperatingSystem::Mac)
                .unwrap_or_else(|_| panic!("{stored}"));
            let expected = match key.as_str() {
                "Tab" => "⇥".to_owned(),
                "Enter" => "↩".to_owned(),
                key => key.to_ascii_lowercase(),
            };
            assert_eq!(parsed.key, expected, "{stored}");
            assert_eq!(parsed.modifiers.platform, prefix == "Cmd+", "{stored}");
            assert_eq!(parsed.modifiers.control, prefix == "Ctrl+", "{stored}");
            assert_eq!(parsed.modifiers.alt, prefix == "Alt+", "{stored}");
            assert_eq!(parsed.modifiers.shift, prefix == "Shift+", "{stored}");
        }
    }
}
