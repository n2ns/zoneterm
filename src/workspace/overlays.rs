//! Overlay state and navigation from notifications.

use super::{
    Workspace,
    dialog_size::DialogResize,
    folder::FolderPicker,
    handoff::Handoff,
    preferences::page::Preferences,
    preview::FilePreview,
    search::entries::Search,
    ssh::{HostPicker, Prompt},
};
use crate::{CloseTarget, Status};
use gpui::{Bounds, Context, Pixels, Point, Window};
use std::collections::VecDeque;
use zoneterm_engine::host::ssh::Question;

pub(crate) enum ContextMenu {
    Tab(usize),
    File(super::preview::FileMenu),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Menu {
    // The title-bar menus, which macOS shows in the menu bar instead.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    File,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Edit,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    View,
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Help,
    Layout,
    Tasks(Status),
    Inbox,
    Terminals,
    /// The limits of the AI subscriptions, below their lines.
    Usage,
}

impl Menu {
    pub(crate) fn in_footer(self) -> bool {
        matches!(self, Self::Inbox | Self::Terminals)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LaunchTarget {
    /// Keep the current workspace, even if the shell has changed directories.
    Current(String),
    /// Use the selected workspace root for both grouping and the shell directory.
    Workspace(String),
    /// Open beside or below this terminal, in its working directory.
    Split { id: usize, down: bool },
    /// Fill the panes missing from this arrangement.
    Arrange(crate::panes::Arrangement),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FullscreenPanel {
    TitleBar,
    Sidebar,
}

/// A surface that can cover the terminals. They are declared in the order in which they take
/// keys, which `next` repeats.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Layer {
    Prompt,
    Approval,
    Close,
    About,
    Handoff,
    Hosts,
    ContextMenu,
    Search,
    Preferences,
    Launcher,
    Menu,
    Picker,
    Preview,
    Find,
}

impl Layer {
    fn next(self) -> Option<Self> {
        Some(match self {
            Self::Prompt => Self::Approval,
            Self::Approval => Self::Close,
            Self::Close => Self::About,
            Self::About => Self::Handoff,
            Self::Handoff => Self::Hosts,
            Self::Hosts => Self::ContextMenu,
            Self::ContextMenu => Self::Search,
            Self::Search => Self::Preferences,
            Self::Preferences => Self::Launcher,
            Self::Launcher => Self::Menu,
            Self::Menu => Self::Picker,
            Self::Picker => Self::Preview,
            Self::Preview => Self::Find,
            Self::Find => return None,
        })
    }

    /// Waits for an answer that must not be lost.
    fn confirms(self) -> bool {
        match self {
            Self::Prompt | Self::Approval | Self::Close | Self::Handoff => true,
            Self::About
            | Self::Hosts
            | Self::ContextMenu
            | Self::Search
            | Self::Preferences
            | Self::Launcher
            | Self::Menu
            | Self::Picker
            | Self::Preview
            | Self::Find => false,
        }
    }

    /// Takes every key before the shortcuts and the other layers.
    pub(crate) fn modal(self) -> bool {
        match self {
            Self::Prompt
            | Self::Approval
            | Self::Close
            | Self::About
            | Self::Handoff
            | Self::Hosts => true,
            Self::ContextMenu
            | Self::Search
            | Self::Preferences
            | Self::Launcher
            | Self::Menu
            | Self::Picker
            | Self::Preview
            | Self::Find => false,
        }
    }

    /// Keeps the title bar, the sidebar and the terminals from being used.
    fn blocks_chrome(self) -> bool {
        match self {
            Self::Prompt
            | Self::Approval
            | Self::Close
            | Self::About
            | Self::Handoff
            | Self::Hosts
            | Self::ContextMenu
            | Self::Launcher
            | Self::Picker => true,
            Self::Search | Self::Preferences | Self::Menu | Self::Preview | Self::Find => false,
        }
    }
}

/// Open menus, popups and dialogs. Several may be open at once; `Layer` orders them.
#[derive(Default)]
pub(crate) struct Overlays {
    pub revealed: Option<FullscreenPanel>,
    pub about: bool,
    /// Asks at the start whether AI clients may act without asking. Nothing starts before.
    pub approval: bool,
    /// A close waiting for confirmation because an AI client is busy.
    pub pending_close: Option<CloseTarget>,
    pub search: Option<Search>,
    pub find: Option<super::find::Find>,
    pub context_menu: Option<(ContextMenu, Point<Pixels>)>,
    pub preview: Option<FilePreview>,
    pub handoff: Option<Handoff>,
    /// The settings page, which replaces the workspace view.
    pub preferences: Option<Preferences>,
    /// The new-terminal launcher: starting directory and anchor.
    pub launcher: Option<(LaunchTarget, Bounds<Pixels>)>,
    pub menu: Option<Menu>,
    pub picker: Option<FolderPicker>,
    pub resize: Option<DialogResize>,
    /// A click began since the last dialog, search or context menu opened. Before that, the
    /// second click of a double click still belongs to the button that opened it.
    pub clicked: bool,
    /// The SSH hosts to choose from.
    pub hosts: Option<HostPicker>,
    /// What the SSH login asks. It covers everything else.
    pub prompt: Option<Prompt>,
    /// Questions of other logins that wait for that answer.
    pub questions: VecDeque<Question>,
}

impl Overlays {
    pub(crate) fn tab_menu_id(&self) -> Option<usize> {
        match &self.context_menu {
            Some((ContextMenu::Tab(id), _)) => Some(*id),
            _ => None,
        }
    }

    pub(crate) fn unsaved(&self) -> bool {
        self.preview.as_ref().is_some_and(FilePreview::unsaved)
    }

    pub(crate) fn is_open(&self, layer: Layer) -> bool {
        // Every field is named, so that a new one cannot be added without a look at the layers.
        let Self {
            revealed: _,
            about,
            approval,
            pending_close,
            search,
            find,
            context_menu,
            preview,
            handoff,
            preferences,
            launcher,
            menu,
            picker,
            resize: _,
            clicked: _,
            hosts,
            prompt,
            questions: _,
        } = self;
        match layer {
            Layer::Prompt => prompt.is_some(),
            Layer::Approval => *approval,
            Layer::Close => pending_close.is_some(),
            Layer::About => *about,
            Layer::Handoff => handoff.is_some(),
            Layer::Hosts => hosts.is_some(),
            Layer::ContextMenu => context_menu.is_some(),
            Layer::Search => search.is_some(),
            Layer::Preferences => preferences.is_some(),
            Layer::Launcher => launcher.is_some(),
            Layer::Menu => menu.is_some(),
            Layer::Picker => picker.is_some(),
            Layer::Preview => preview.is_some(),
            Layer::Find => find.is_some(),
        }
    }

    /// The first open layer that `wanted` accepts.
    pub(crate) fn top(&self, wanted: impl Fn(Layer) -> bool) -> Option<Layer> {
        std::iter::successors(Some(Layer::Prompt), |layer| layer.next())
            .find(|&layer| wanted(layer) && self.is_open(layer))
    }

    pub(super) fn protects_confirmation(&self) -> bool {
        self.top(Layer::confirms).is_some()
    }

    /// Notifications can dismiss temporary navigation surfaces, but must never
    /// interrupt a confirmation or mark its destination read behind a dialog.
    fn dismiss_for_notification(&mut self) -> bool {
        if self.protects_confirmation() {
            return false;
        }
        // Unsaved changes stay until the user decides about them.
        let preview = self.preview.take().filter(FilePreview::unsaved);
        *self = Self {
            preview,
            ..Default::default()
        };
        true
    }

    /// Modal surfaces that take no text: typed and pasted text is dropped while one
    /// is open.
    pub fn blocks_text(&self) -> bool {
        self.blocks_chrome()
            || (self.preview.is_some() && self.search.is_none() && self.preferences.is_none())
    }

    pub fn blocks_chrome(&self) -> bool {
        self.top(Layer::blocks_chrome).is_some()
    }
}

impl Workspace {
    pub(crate) fn open_from_notification(
        &mut self,
        id: usize,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.tabs.contains(id) {
            return;
        }
        win.activate_window();
        let leaving_field = self.overlays.search.is_some()
            || self.overlays.find.is_some()
            || self.overlays.preferences.is_some();
        if !self.overlays.dismiss_for_notification() {
            return;
        }
        if leaving_field {
            self.text.cancel_composition();
        }
        self.activate(id, cx);
        self.focus.focus(win, cx);
    }

    pub(crate) fn set_about(&mut self, visible: bool, win: &mut Window, cx: &mut Context<Self>) {
        self.overlays.about = visible;
        self.overlays.clicked = false;
        self.text.cancel_composition();
        self.close_menu(cx);
        self.focus.focus(win, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_dismisses_navigation_only_after_confirmation() {
        let mut overlays = Overlays {
            about: true,
            pending_close: Some(CloseTarget::Window),
            ..Default::default()
        };
        assert!(!overlays.dismiss_for_notification());
        assert!(overlays.about && overlays.pending_close.is_some());
        overlays.pending_close = None;
        assert!(overlays.dismiss_for_notification());
        assert!(!overlays.blocks_text());

        overlays.search = Some(Search::default());
        assert!(overlays.dismiss_for_notification());
        assert!(overlays.search.is_none());
    }

    #[test]
    fn notification_preserves_handoff_draft() {
        let mut overlays = Overlays {
            handoff: Some(Handoff {
                source: 1,
                directory: "/".into(),
                text: "draft".into(),
                agent: crate::Agent::Pi,
                target: Some(2),
            }),
            ..Default::default()
        };
        assert!(!overlays.dismiss_for_notification());
        let draft = overlays.handoff.unwrap();
        assert_eq!(draft.target, Some(2));
        assert_eq!(&*draft.text, "draft");
    }
}
