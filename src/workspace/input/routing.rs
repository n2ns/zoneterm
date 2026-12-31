//! Input priority. Decisions here need neither a window nor a running terminal.
use crate::{
    settings::FontTarget,
    shortcuts::Action,
    workspace::{
        overlays::{Layer, Overlays},
        preferences::page::Preferences as Page,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Prompt,
    Blocked,
    Search(bool),
    Preferences(Option<FontTarget>),
    Find(usize),
    Rename,
    Terminal,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Text {
    Composition,
    Committed,
}

// A menu takes the composition away from its previous owner. An explicit paste
// still goes to the underlying field. Find receives commits before preferences.
pub(super) fn field(overlays: &Overlays, editing: bool, text: Text) -> Field {
    let composing = text == Text::Composition;
    if overlays.prompt.is_some() {
        Field::Prompt
    } else if overlays.blocks_text() || composing && overlays.menu.is_some() {
        Field::Blocked
    } else if let Some(search) = &overlays.search {
        Field::Search(search.history)
    } else if let Some(page) = &overlays.preferences
        && (composing || overlays.find.is_none())
    {
        Field::Preferences(page.choosing)
    } else if let Some(find) = &overlays.find {
        Field::Find(find.id)
    } else if editing {
        Field::Rename
    } else {
        Field::Terminal
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Terminal(usize),
    Rename(usize),
    Overlay(Field),
}

pub(super) fn composition_target(
    overlays: &Overlays,
    editing: bool,
    active: Option<usize>,
    live: impl FnOnce(usize) -> bool,
) -> Target {
    match field(overlays, editing, Text::Composition) {
        Field::Rename => active.map(Target::Rename),
        Field::Terminal => active.filter(|&id| live(id)).map(Target::Terminal),
        overlay => Some(Target::Overlay(overlay)),
    }
    .unwrap_or(Target::Overlay(Field::Blocked))
}

// These targets take precedence even over cancelling a terminal drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Priority {
    Fullscreen,
    Prompt,
    Approval,
    Loading,
    Close,
    About,
    Handoff,
    Hosts,
}

pub(super) fn priority(
    overlays: &Overlays,
    shortcut: Option<Action>,
    loaded: bool,
    composing: bool,
) -> Option<Priority> {
    if shortcut == Some(Action::Fullscreen)
        && loaded
        && !composing
        && !overlays.preferences.as_ref().is_some_and(Page::recording)
    {
        return Some(Priority::Fullscreen);
    }
    match overlays.top(Layer::modal) {
        Some(Layer::Prompt) => Some(Priority::Prompt),
        Some(Layer::Approval) => Some(Priority::Approval),
        // The two above are shown before the host has loaded.
        _ if !loaded => Some(Priority::Loading),
        Some(Layer::Close) => Some(Priority::Close),
        Some(Layer::About) => Some(Priority::About),
        Some(Layer::Handoff) => Some(Priority::Handoff),
        Some(Layer::Hosts) => Some(Priority::Hosts),
        Some(
            Layer::ContextMenu
            | Layer::Search
            | Layer::Preferences
            | Layer::Launcher
            | Layer::Menu
            | Layer::Picker
            | Layer::Preview
            | Layer::Find,
        )
        | None => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeyTarget {
    ContextMenu,
    Search,
    Record,
    Preferences,
    Launcher,
    Menu,
    Picker,
    Preview,
    Find,
    Composition,
    Shortcut(Action),
    Suppress,
    Rename,
    Terminal,
}

impl KeyTarget {
    pub(super) fn closes_menu(self) -> bool {
        !matches!(
            self,
            Self::ContextMenu | Self::Search | Self::Record | Self::Preferences | Self::Launcher
        )
    }
}

pub(super) fn key_target(
    overlays: &Overlays,
    shortcut: Option<Action>,
    held: bool,
    composing: bool,
    editing: bool,
) -> KeyTarget {
    use KeyTarget::*;
    let top = overlays.top(|layer| !layer.modal() && (layer != Layer::Menu || shortcut.is_none()));
    match top {
        Some(Layer::ContextMenu) => return ContextMenu,
        Some(Layer::Search) => return Search,
        Some(Layer::Preferences) => {
            let recording = overlays.preferences.as_ref().is_some_and(Page::recording);
            return if recording { Record } else { Preferences };
        }
        Some(Layer::Launcher) => return Launcher,
        Some(Layer::Menu) => return Menu,
        Some(Layer::Picker) => return Picker,
        Some(Layer::Preview) => return Preview,
        Some(Layer::Find) => return Find,
        // `priority` answers the modal layers first.
        Some(
            Layer::Prompt
            | Layer::Approval
            | Layer::Close
            | Layer::About
            | Layer::Handoff
            | Layer::Hosts,
        )
        | None => {}
    }
    if composing && !matches!(shortcut, Some(Action::Next | Action::Previous)) {
        Composition
    } else if let Some(action) = shortcut
        && (!editing || matches!(action, Action::Next | Action::Previous | Action::Paste))
    {
        let dismiss =
            action == Action::Terminals && overlays.menu == Some(crate::workspace::Menu::Terminals);
        let repeats = matches!(
            action,
            Action::PageUp
                | Action::PageDown
                | Action::ZoomIn
                | Action::ZoomOut
                | Action::Next
                | Action::Previous
        );
        if dismiss || held && !repeats {
            Suppress
        } else {
            Shortcut(action)
        }
    } else if editing {
        Rename
    } else {
        Terminal
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        CloseTarget,
        workspace::{ContextMenu, find::Find, ssh::Prompt},
        workspace::{
            Menu,
            preferences::page::{Editor, Preferences},
            search::entries::Search,
        },
    };
    use zoneterm_engine::host::ssh::{Kind, Question};

    #[test]
    fn login_precedes_loading_and_modals_but_allows_fullscreen() {
        let mut overlays = Overlays {
            pending_close: Some(CloseTarget::Window),
            about: true,
            ..Default::default()
        };
        let fullscreen = Some(Action::Fullscreen);
        assert_eq!(
            priority(&overlays, None, true, false),
            Some(Priority::Close)
        );
        assert_eq!(
            priority(&overlays, None, false, false),
            Some(Priority::Loading)
        );
        // It is shown before the host has loaded.
        overlays.approval = true;
        assert_eq!(
            priority(&overlays, None, false, false),
            Some(Priority::Approval)
        );
        assert_eq!(field(&overlays, false, Text::Committed), Field::Blocked);
        let (question, _answer) = Question::new("test", Kind::Notice(String::new()), None);
        overlays.prompt = Some(Prompt {
            question,
            text: Default::default(),
            scroll: Default::default(),
            grip: Default::default(),
        });
        assert_eq!(
            priority(&overlays, fullscreen, false, false),
            Some(Priority::Prompt)
        );
        assert_eq!(
            priority(&overlays, fullscreen, true, true),
            Some(Priority::Prompt)
        );
        assert_eq!(
            priority(&overlays, fullscreen, true, false),
            Some(Priority::Fullscreen)
        );
        assert_eq!(field(&overlays, true, Text::Committed), Field::Prompt);
        assert_eq!(field(&overlays, true, Text::Composition), Field::Prompt);
    }

    #[test]
    fn menu_closes_only_after_higher_priority_fields() {
        let mut overlays = Overlays {
            menu: Some(Menu::Terminals),
            search: Some(Search::default()),
            context_menu: Some((ContextMenu::Tab(1), Default::default())),
            preferences: Some(Preferences {
                shortcuts: Some(Editor {
                    recording: Some(Action::New),
                    ..Default::default()
                }),
                ..Default::default()
            }),
            ..Default::default()
        };
        let key = |o: &Overlays, action| key_target(o, action, false, false, false);
        assert_eq!(key(&overlays, None), KeyTarget::ContextMenu);
        assert!(!key(&overlays, None).closes_menu());
        overlays.context_menu = None;
        assert_eq!(key(&overlays, None), KeyTarget::Search);
        overlays.search = None;
        let fullscreen = Some(Action::Fullscreen);
        assert_eq!(priority(&overlays, fullscreen, true, false), None);
        assert_eq!(key(&overlays, fullscreen), KeyTarget::Record);
        overlays.preferences = None;
        assert_eq!(key(&overlays, None), KeyTarget::Menu);
        assert_eq!(key(&overlays, Some(Action::Terminals)), KeyTarget::Suppress);
        assert_eq!(
            key(&overlays, Some(Action::New)),
            KeyTarget::Shortcut(Action::New)
        );
        assert!(key(&overlays, Some(Action::New)).closes_menu());
    }

    #[test]
    fn shortcut_repetition_respects_composition_and_rename() {
        let overlays = Overlays::default();
        let key = |action, held, composing, editing| {
            key_target(&overlays, Some(action), held, composing, editing)
        };
        assert_eq!(
            key(Action::Next, true, true, true),
            KeyTarget::Shortcut(Action::Next)
        );
        assert_eq!(
            key(Action::Paste, false, true, true),
            KeyTarget::Composition
        );
        assert_eq!(
            key(Action::Paste, false, false, true),
            KeyTarget::Shortcut(Action::Paste)
        );
        assert_eq!(key(Action::New, false, false, true), KeyTarget::Rename);
        assert_eq!(key(Action::New, true, false, false), KeyTarget::Suppress);
        assert_eq!(
            key(Action::PageDown, true, false, false),
            KeyTarget::Shortcut(Action::PageDown)
        );
    }

    #[test]
    fn composition_and_commit_keep_their_field_priority() {
        let mut overlays = Overlays {
            find: Some(Find::default()),
            preferences: Some(Preferences::default()),
            search: Some(Search::default()),
            ..Default::default()
        };
        assert_eq!(
            field(&overlays, true, Text::Composition),
            Field::Search(false)
        );
        overlays.search = None;
        assert_eq!(
            field(&overlays, true, Text::Composition),
            Field::Preferences(None)
        );
        assert_eq!(field(&overlays, true, Text::Committed), Field::Find(0));
        overlays.menu = Some(Menu::Edit);
        assert_eq!(field(&overlays, true, Text::Composition), Field::Blocked);
        assert_eq!(field(&overlays, true, Text::Committed), Field::Find(0));
        overlays.about = true;
        assert_eq!(field(&overlays, true, Text::Committed), Field::Blocked);

        let overlays = Overlays::default();
        let target = |id, editing| composition_target(&overlays, editing, id, |id| id == 7);
        assert_eq!(target(Some(7), false), Target::Terminal(7));
        assert_eq!(target(Some(8), false), Target::Overlay(Field::Blocked));
        assert_eq!(target(Some(8), true), Target::Rename(8));
        assert_eq!(target(None, true), Target::Overlay(Field::Blocked));
    }
}
