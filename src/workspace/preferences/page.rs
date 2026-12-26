//! What the settings page shows: its section, the font list and the shortcut editor.
use crate::{settings::FontTarget, shortcuts::Action, theme::Scope};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Section {
    #[default]
    General,
    Fonts,
    Appearance,
    Ai,
    Shortcuts,
}

impl Section {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::General => tr!("常规", "General"),
            Self::Fonts => tr!("字体", "Fonts"),
            Self::Appearance => tr!("外观", "Appearance"),
            Self::Ai => tr!("AI 助手", "AI Agents"),
            Self::Shortcuts => tr!("快捷键", "Shortcuts"),
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::General => "system",
            Self::Fonts => "edit",
            Self::Appearance => "sun",
            Self::Ai => "sparkles",
            Self::Shortcuts => "keyboard",
        }
    }
}

#[derive(Default)]
pub(crate) struct Preferences {
    pub(crate) theme_scope: Scope,
    pub(crate) section: Section,
    pub(crate) fonts: Vec<String>,
    pub(crate) choosing: Option<FontTarget>,
    pub(crate) query: String,
    pub(crate) shortcuts: Option<Editor>,
}

impl Preferences {
    pub(crate) fn select(&mut self, section: Section) {
        self.section = section;
        self.choosing = None;
        self.query.clear();
        self.shortcuts = (section == Section::Shortcuts).then(Editor::default);
    }

    #[cfg(any(test, feature = "window-test"))]
    pub(crate) fn query(&self) -> &str {
        &self.query
    }

    pub(crate) fn searching(&self) -> bool {
        self.choosing.is_some() || self.shortcuts.as_ref().is_some_and(Editor::searching)
    }

    pub(crate) fn recording(&self) -> bool {
        self.shortcuts
            .as_ref()
            .is_some_and(|editor| editor.recording.is_some())
    }

    pub(crate) fn insert_query(&mut self, text: &str) {
        if self.searching() {
            self.query.extend(text.chars().filter(|c| !c.is_control()));
            self.query_changed();
        }
    }

    pub(crate) fn query_changed(&mut self) {
        if let Some(editor) = &mut self.shortcuts {
            editor.query_changed();
        }
    }
}

#[derive(Default)]
pub(crate) struct Editor {
    pub(crate) recording: Option<Action>,
    pub(crate) confirm_reset: bool,
    pub(crate) scroll: gpui::ScrollHandle,
    pub(crate) error: Option<String>,
}

impl Editor {
    pub(crate) fn searching(&self) -> bool {
        self.recording.is_none() && !self.confirm_reset
    }

    pub(crate) fn query_changed(&mut self) {
        self.scroll.set_offset(Default::default());
        self.error = None;
    }

    pub(crate) fn cancel(&mut self) {
        self.recording = None;
        self.confirm_reset = false;
        self.error = None;
    }
}
