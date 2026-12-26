//! Resolve each tab independently of window focus. Only application and folder
//! preferences are shared across instances. A tab override lives in its layout.
use super::Workspace;
use crate::{
    Tab,
    colors::Palette,
    root,
    settings::Settings,
    theme::{Ink, Scope, TerminalDefault, Theme},
};
use gpui::{Context, Window};

impl Settings {
    pub(super) fn default_terminal_theme(&self) -> Theme {
        self.terminal_theme.resolve(self.theme)
    }
}

impl Workspace {
    pub(crate) fn ink(&self) -> Ink {
        Ink::new(self.settings.theme, self.appearance)
    }

    fn folder_theme(&self, root: &str) -> Theme {
        self.settings.directory_themes.resolve(
            self.settings.default_terminal_theme(),
            &self.hosts.host_of(root),
            root::path(root),
        )
    }

    fn tab_theme(&self, tab: &Tab) -> Theme {
        tab.theme
            .unwrap_or_else(|| self.folder_theme(&tab.directory))
    }

    pub(crate) fn tab_ink(&self, tab: &Tab) -> Ink {
        Ink::new(self.tab_theme(tab), self.appearance)
    }

    pub(super) fn tab_palette(&self, tab: &Tab) -> &'static Palette {
        if tab.theme.is_none() && self.settings.directory_themes.is_empty() {
            return self.metrics.palette;
        }
        self.tab_theme(tab).terminal_palette(self.appearance)
    }

    pub(crate) fn terminal_palette(&self, id: usize) -> &'static Palette {
        self.tabs
            .get(id)
            .map_or(self.metrics.palette, |tab| self.tab_palette(tab))
    }

    pub(crate) fn selected_theme(&self, scope: Scope) -> Theme {
        match (scope, self.current()) {
            (Scope::App, _) => self.settings.theme,
            (Scope::Tab, Some(tab)) => self.tab_theme(tab),
            (Scope::Folder, _) => self.project_root().map_or_else(
                || self.settings.default_terminal_theme(),
                |root| self.folder_theme(root),
            ),
            _ => self.settings.default_terminal_theme(),
        }
    }

    pub(crate) fn theme_inherited(&self, scope: Scope) -> bool {
        match scope {
            Scope::App => false,
            Scope::Terminals => self.settings.terminal_theme == TerminalDefault::FollowApp,
            Scope::Folder => self.project_root().is_none_or(|root| {
                self.settings
                    .directory_themes
                    .get(&self.hosts.current().id, root::path(root))
                    .is_none()
            }),
            Scope::Tab => self.current().is_none_or(|tab| tab.theme.is_none()),
        }
    }

    pub(crate) fn apply_theme(&mut self, win: &Window, cx: &mut Context<Self>) {
        self.appearance = win.appearance();
        self.light = self.settings.theme.is_light(self.appearance);
        self.metrics.palette = self
            .settings
            .default_terminal_theme()
            .terminal_palette(self.appearance);
        cx.notify();
    }

    pub(crate) fn select_theme_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.overlays.preferences {
            page.theme_scope = scope;
            cx.notify();
        }
    }

    pub(crate) fn set_folder_theme(&mut self, rule: Option<Option<Theme>>, cx: &mut Context<Self>) {
        if let Some(root) = self.project_root().map(str::to_owned) {
            self.settings
                .directory_themes
                .set(&self.hosts.current().id, root::path(&root), rule);
            self.save_settings(cx);
        }
    }

    pub(crate) fn set_theme(&mut self, theme: Theme, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = &self.overlays.preferences {
            self.change_theme(page.theme_scope, Some(theme), win, cx);
        }
    }

    pub(crate) fn reset_theme(&mut self, scope: Scope, win: &mut Window, cx: &mut Context<Self>) {
        self.change_theme(scope, None, win, cx);
    }

    fn change_theme(
        &mut self,
        scope: Scope,
        value: Option<Theme>,
        win: &Window,
        cx: &mut Context<Self>,
    ) {
        match scope {
            Scope::App => {
                let Some(theme) = value else { return };
                self.settings.theme = theme;
            }
            Scope::Terminals => {
                self.settings.terminal_theme =
                    value.map_or(TerminalDefault::FollowApp, TerminalDefault::Custom)
            }
            Scope::Folder => return self.set_folder_theme(value.map(Some), cx),
            Scope::Tab => {
                if let Some(tab) = self.tabs.active.and_then(|id| self.tabs.get_mut(id)) {
                    tab.theme = value;
                    cx.notify();
                }
                return;
            }
        }
        self.apply_theme(win, cx);
        self.save_settings(cx);
    }
}
