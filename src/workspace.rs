mod alerts;
mod arrange;
mod awake;
mod chrome;
mod clients;
mod clipboard;
pub(crate) use clients::CliState;
mod close;
mod commands;
mod dialog_size;
mod drop_files;
mod editor;
pub(crate) mod find;
pub(crate) mod folder;
pub(crate) mod geometry;
pub(crate) mod handoff;
pub(crate) mod hibernate;
pub(crate) mod hosts;
pub(crate) use hosts::{HostContext, Hosts};
pub(crate) mod input;
mod launch;
mod launcher;
mod lifecycle;
mod overlays;
pub(crate) use overlays::{ContextMenu, FullscreenPanel, LaunchTarget, Menu};
mod paint;
pub(crate) mod pointer;
pub(crate) mod preferences;
pub(crate) mod preview;
pub(crate) mod preview_content;
mod project_actions;
mod projects;
pub(crate) mod restart;
mod restore;
pub(crate) mod search;
mod selection;
pub(crate) mod sidebar;
pub(crate) mod ssh;
mod startup;
mod sync;
mod tab_menu;
mod themes;
pub(crate) mod tree;
mod tree_model;
mod updates;
pub(crate) mod usage;
#[cfg(any(test, feature = "window-test"))]
pub(crate) mod window_test;

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::term::TermMode;
use gpui::{AppContext, Context, KeyDownEvent, Modifiers, Size, Window, px, size};
use zoneterm_engine::host::Host;

use crate::{Agent, Pixels, Session, Tab, screen::Metrics, settings, shortcuts::Action};

/// The window's application state. Each field is one area of responsibility; the
/// methods that change several areas at once live on `Workspace` itself.
pub(crate) struct Workspace {
    /// Terminals, selection and pins.
    tabs: crate::tabs::Tabs,
    projects: projects::Projects,
    /// The window's own host and the SSH hosts it has used.
    hosts: Hosts,
    settings: preferences::SettingsState,
    pub(crate) storage: std::rc::Rc<settings::Storage>,
    appearance: gpui::WindowAppearance,
    light: bool,
    metrics: crate::screen::Metrics,
    alerts: crate::notifications::Alerts,
    /// Menus, popups and dialogs that cover the terminals.
    overlays: overlays::Overlays,
    /// What to open once the user has answered `Overlays::approval`.
    startup: Option<startup::Startup>,
    awake: awake::Awake,
    usage: usage::Usage,
    /// IME composition and the rename field.
    text: input::TextInput,
    sidebar: sidebar::SidebarState,
    pointer: pointer::PointerState,
    frame: updates::OutputFrame,
    focus: gpui::FocusHandle,
    scroll: gpui::ScrollHandle,
    error: Option<String>,
    fullscreen: bool,
    terminal_focus: selection::TerminalFocus,
}

/// Read-only views of the state. Views render from these; every change goes through
/// a `Workspace` method defined in this module or its submodules.
impl Workspace {
    pub fn tabs(&self) -> &crate::tabs::Tabs {
        &self.tabs
    }
    pub fn panes(&self) -> &crate::panes::Panes {
        self.projects.panes()
    }
    pub fn hosts(&self) -> &Hosts {
        &self.hosts
    }

    /// The host of the current workspace.
    pub fn host(&self) -> &HostContext {
        self.hosts.current()
    }
    pub fn settings(&self) -> &crate::settings::Settings {
        &self.settings
    }
    pub fn light(&self) -> bool {
        self.light
    }
    pub fn metrics(&self) -> &Metrics {
        &self.metrics
    }
    pub fn alerts(&self) -> &crate::notifications::Alerts {
        &self.alerts
    }
    pub fn overlays(&self) -> &overlays::Overlays {
        &self.overlays
    }
    pub fn text(&self) -> &input::TextInput {
        &self.text
    }
    pub fn sidebar_state(&self) -> &sidebar::SidebarState {
        &self.sidebar
    }
    pub fn pointer(&self) -> &pointer::PointerState {
        &self.pointer
    }
    pub fn focus(&self) -> &gpui::FocusHandle {
        &self.focus
    }
    pub fn scroll(&self) -> &gpui::ScrollHandle {
        &self.scroll
    }
    pub fn error(&self) -> &Option<String> {
        if self.error.is_some() {
            &self.error
        } else {
            self.settings.error()
        }
    }
    pub fn fullscreen(&self) -> bool {
        self.fullscreen
    }
}

pub fn grid_size(area: Size<Pixels>, metrics: &Metrics) -> WindowSize {
    WindowSize {
        num_cols: ((f32::from(area.width) / metrics.cell_w) as u16).max(2),
        num_lines: ((f32::from(area.height) / metrics.cell_h) as u16).max(1),
        cell_width: metrics.cell_w as u16,
        cell_height: metrics.cell_h as u16,
    }
}

pub(super) fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text = text.replace("\r\n", "\n");
    if bracketed {
        format!("\x1b[200~{}\x1b[201~", text.replace(['\x1b', '\x03'], "")).into_bytes()
    } else {
        text.replace('\n', "\r").into_bytes()
    }
}

impl Workspace {
    pub(super) fn new(
        host: Option<Host>,
        directory: Option<String>,
        storage: std::rc::Rc<settings::Storage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // Once for all windows. It also binds the keys of the editor.
        if !cx.has_global::<gpui_base::Theme>() {
            gpui_base::init(cx);
        }
        let settings = preferences::SettingsState::load(cx);
        let light = settings.theme.is_light(window.appearance());
        let metrics = Metrics::new(
            &settings,
            settings
                .default_terminal_theme()
                .terminal_palette(window.appearance()),
            cx,
        );
        let mut this = Self {
            alerts: crate::notifications::Alerts::attach(window, cx),
            terminal_focus: selection::TerminalFocus::new(window.is_window_active()),
            frame: Default::default(),
            hosts: Default::default(),
            sidebar: sidebar::SidebarState {
                hidden: settings.sidebar_hidden,
                ..Default::default()
            },
            storage,
            settings,
            appearance: window.appearance(),
            light,
            metrics,
            fullscreen: false,
            tabs: Default::default(),
            projects: Default::default(),
            overlays: Default::default(),
            startup: None,
            awake: Default::default(),
            usage: Default::default(),
            text: Default::default(),
            pointer: Default::default(),
            scroll: Default::default(),
            focus: cx.focus_handle(),
            error: None,
        };
        this.focus.focus(window, cx);
        crate::placement::observe(window, cx);
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |win, cx| {
            view.update(cx, |this, cx| this.request_window_close(win, cx))
                .unwrap_or(true)
        });
        cx.observe_window_appearance(window, |this, win, cx| this.apply_theme(win, cx))
            .detach();
        cx.observe_window_activation(window, |this, win, cx| {
            this.set_window_active(win.is_window_active(), cx);
            if !this.terminal_focus.active {
                this.reveal_panel(None, cx);
                this.overlays.context_menu = None;
                this.pointer.pressed.clear();
                this.cancel_terminal_drag(win, cx);
                if this.projects.cancel_resize() {
                    cx.notify();
                }
            }
        })
        .detach();
        this.watch_prompts(window, cx);
        this.start_host(host, directory, cx);
        this.sync_awake(cx);
        this.watch_usage(cx);
        this
    }

    /// The selected terminal of the current workspace.
    pub(crate) fn active(&self) -> Option<usize> {
        self.projects.active()
    }

    pub(super) fn current(&self) -> Option<&Tab> {
        self.tabs.get(self.active()?)
    }

    #[cfg(any(test, feature = "window-test"))]
    pub(super) fn current_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active()?)
    }

    /// Where new terminals start: in the directory of the active one, or without a workspace in
    /// the start directory of the host.
    pub(crate) fn directory(&self) -> &str {
        let start = &self.hosts.current().start_directory;
        self.projects.directory().unwrap_or(start)
    }

    /// Where new terminals start on `host`.
    pub(crate) fn directory_on<'a>(&'a self, host: &'a HostContext) -> &'a str {
        if host.id == self.hosts.current().id {
            self.directory()
        } else {
            &host.start_directory
        }
    }

    #[cfg(any(test, feature = "window-test"))]
    pub(super) fn active_session(&self) -> Option<&Session> {
        self.tabs.live(self.active()?).map(|t| &t.session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_grid_edges() {
        let metrics = Metrics::default();
        let tiny = grid_size(size(px(0.), px(0.)), &metrics);
        assert_eq!((tiny.num_cols, tiny.num_lines), (2, 1));
        let full = grid_size(
            size(px(90. * metrics.cell_w + 0.2), px(21. * metrics.cell_h)),
            &metrics,
        );
        assert_eq!((full.num_cols, full.num_lines), (90, 21));
    }

    #[test]
    fn normalizes_pastes_and_prevents_early_end_marker() {
        assert_eq!(paste_bytes("a\r\nb", false), b"a\rb");
        assert_eq!(
            paste_bytes("中文\r\n\x1b[201~", true),
            "\x1b[200~中文\n[201~\x1b[201~".as_bytes()
        );
    }
}
