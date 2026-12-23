mod alerts;
mod chrome;
mod clients;
mod clipboard;
pub(crate) use clients::CliState;
mod close;
mod commands;
mod drop_files;
pub(crate) mod find;
pub(crate) mod folder;
pub(crate) mod handoff;
pub(crate) mod hibernate;
pub(crate) mod input;
mod lifecycle;
mod overlays;
pub(crate) use overlays::ContextMenu;
mod paint;
pub(crate) mod pointer;
mod preferences;
pub(crate) mod preview;
pub(crate) mod preview_content;
mod projects;
pub(crate) mod restart;
mod restore;
mod search;
mod selection;
pub(crate) mod ssh;
mod startup;
#[cfg(windows)]
mod sync;
mod themes;
pub(crate) mod tree;
mod tree_model;
mod updates;
#[cfg(any(test, feature = "window-test"))]
pub(crate) mod window_test;

use alacritty_terminal::event::WindowSize;
use alacritty_terminal::term::TermMode;
use gpui::{AppContext, Context, KeyDownEvent, Modifiers, Size, Window, px, size};
use zeroize::Zeroizing;

use crate::{Agent, Pixels, Session, Tab, keys, screen::Metrics, settings, shortcuts::Action};

/// The window's application state. Each field is one area of responsibility; the
/// methods that change several areas at once live on `Workspace` itself.
pub(crate) struct Workspace {
    /// Terminals, selection and pins.
    tabs: crate::tabs::Tabs,
    projects: projects::Projects,
    /// Which terminals each pane holds and how panes are arranged.
    panes: crate::panes::Panes,
    /// The WSL distribution, current directory and directory history.
    host: HostContext,
    /// The host and directory of the command line.
    target: startup::Target,
    settings: crate::settings::Settings,
    settings_writer: settings::Writer,
    pub(crate) storage: std::rc::Rc<settings::Storage>,
    settings_error: Option<String>,
    appearance: gpui::WindowAppearance,
    light: bool,
    metrics: crate::screen::Metrics,
    history: crate::history::History,
    alerts: crate::notifications::Alerts,
    /// Menus, popups and dialogs that cover the terminals.
    overlays: overlays::Overlays,
    /// IME composition and the rename field.
    text: input::TextInput,
    sidebar: crate::ui::SidebarState,
    pointer: pointer::PointerState,
    frame: updates::OutputFrame,
    focus: gpui::FocusHandle,
    scroll: gpui::ScrollHandle,
    error: Option<String>,
    /// The window is logging in to the SSH server again.
    reconnecting: bool,
    fullscreen: bool,
    window_active: bool,
    /// The terminal last told it has focus, for focus reporting (DECSET 1004).
    focus_reported: Option<usize>,
}

/// The WSL distribution this window runs, where new terminals start, and the
/// directory and client lists the pickers offer.
#[derive(Default)]
pub(crate) struct HostContext {
    pub name: String,
    /// The current directory of the active terminal, used for new terminals.
    pub directory: String,
    pub recent: Vec<String>,
    pub pinned: Vec<String>,
    pub(crate) directory_revision: u64,
    directory_pending: usize,
    /// AI clients detected in the distribution.
    pub agents: Vec<Agent>,
    clients: clients::Clients,
}

/// Read-only views of the state. Views render from these; every change goes through
/// a `Workspace` method defined in this module or its submodules.
impl Workspace {
    pub fn tabs(&self) -> &crate::tabs::Tabs {
        &self.tabs
    }
    pub fn panes(&self) -> &crate::panes::Panes {
        &self.panes
    }
    pub fn host(&self) -> &HostContext {
        &self.host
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
    pub fn sidebar_state(&self) -> &crate::ui::SidebarState {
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
            &self.settings_error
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
        host: Option<String>,
        directory: Option<String>,
        storage: std::rc::Rc<settings::Storage>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        gpui_base::GlobalState::init(cx);
        let settings = settings::Settings::load(cx);
        crate::i18n::set_language(settings.language);
        #[cfg(target_os = "macos")]
        crate::ui::app_menu::install(&settings.shortcuts, cx);
        let error = settings.unreadable().map(|e| {
            tr_fmt!(
                "无法读取设置，已禁用 AI 自动允许和设置保存 · {e}",
                "Could not read settings. Auto-approval and saving are disabled · {e}"
            )
        });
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
            history: Default::default(),
            window_active: window.is_window_active(),
            focus_reported: None,
            frame: Default::default(),
            host: HostContext::default(),
            target: startup::Target { host, directory },
            reconnecting: false,
            sidebar: crate::ui::SidebarState {
                hidden: settings.sidebar_hidden,
                ..Default::default()
            },
            settings_writer: Self::settings_writer(&settings, cx),
            storage,
            settings_error: error,
            settings,
            appearance: window.appearance(),
            light,
            metrics,
            fullscreen: false,
            tabs: Default::default(),
            projects: Default::default(),
            panes: Default::default(),
            overlays: Default::default(),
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
            if !this.window_active {
                this.reveal_panel(None, cx);
                this.overlays.context_menu = None;
                this.pointer.pressed.clear();
                this.cancel_terminal_drag(win, cx);
                if this.panes.layout_mut().cancel_resize() {
                    cx.notify();
                }
            }
        })
        .detach();
        this.watch_prompts(window, cx);
        this.start_host(cx);
        this
    }

    pub(super) fn current(&self) -> Option<&Tab> {
        self.tabs.current()
    }

    #[cfg(any(test, feature = "window-test"))]
    pub(super) fn active_session(&self) -> Option<&Session> {
        self.tabs.live(self.tabs.active?).map(|t| &t.session)
    }

    pub(super) fn begin_edit(&mut self, cx: &mut Context<Self>) {
        self.text.cancel_composition();
        // The macOS menu bar can start this while another field has the text input.
        self.overlays.search = None;
        self.overlays.find = None;
        self.error = None;
        self.text.edit = self.current().map(|_| String::new());
        cx.notify();
    }

    pub(super) fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.text.marked.is_empty() {
            return;
        }
        if let Some(name) = self.text.edit.take()
            && let Some(tab) = self.tabs.current_mut()
        {
            let name = name.trim();
            tab.name = (!name.is_empty()).then(|| name.into());
            let id = tab.id;
            self.record_history(id);
            self.refresh_search_tab(id);
        }
        cx.notify();
    }

    pub(super) fn commit(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(prompt) = &mut self.overlays.prompt {
            prompt.insert(text);
            cx.notify();
            return;
        }
        if self.overlays.blocks_text() {
            return;
        }
        if self.overlays.search.is_some() {
            self.search_input(text, cx);
            return;
        }
        if self.overlays.find.is_some() {
            self.find_input(text, cx);
            return;
        }
        if let Some(page) = &mut self.overlays.preferences {
            page.insert_query(text);
        } else if let Some(edit) = &mut self.text.edit {
            edit.extend(text.chars().filter(|c| !c.is_control()));
            self.error = None;
        } else if let Some(tab) = self.tabs.active.and_then(|id| self.tabs.live_mut(id)) {
            tab.cancel_restart_check();
            tab.session.input(text.as_bytes().to_vec());
        }
        cx.notify();
    }

    pub(super) fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if self.overlays.prompt.is_none() && self.overlays.blocks_text() {
            return;
        }
        if self.overlays.prompt.is_some()
            || self.overlays.search.is_some()
            || self.overlays.find.is_some()
            || self.overlays.preferences.is_some()
            || self.text.edit.is_some()
        {
            self.commit(text, cx);
        } else if let Some(id) = self.tabs.active {
            self.paste_into(id, text, cx);
        }
    }

    pub(super) fn paste_into(&mut self, id: usize, text: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.live_mut(id) {
            tab.cancel_restart_check();
            let s = &tab.session;
            let bracketed = s.mode().contains(TermMode::BRACKETED_PASTE);
            s.input(paste_bytes(text, bracketed));
            cx.notify();
        }
    }

    pub(super) fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        // It can be a password for the SSH login.
        if let Some(text) = clipboard::read(cx).map(Zeroizing::new) {
            self.paste_text(&text, cx);
        }
    }

    pub(super) fn cancel_terminal_drag(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pointer.drag.take().is_none() {
            return false;
        }
        cx.stop_active_drag(window)
    }

    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        if key.key_char.is_some() {
            self.text.start_character();
        }
        let name = key.key.as_str();
        let m = key.modifiers;
        // Leave Quit, Hide and Minimize to the application menu in every state.
        #[cfg(target_os = "macos")]
        if crate::ui::app_menu::system_key(key) {
            return;
        }
        if self.overlays.prompt.is_some() {
            self.prompt_key(event, cx);
            return;
        }
        // Nothing else applies before the window has a host.
        if self.host.name.is_empty() {
            return;
        }
        if self.handle_modal_key(name, window, cx) {
            cx.stop_propagation();
            return;
        }
        if name == "escape" && self.cancel_terminal_drag(window, cx) {
            cx.stop_propagation();
            return;
        }
        let shortcut = self.settings.shortcuts.resolve(key);
        // A key the window leaves unhandled runs the menu item that shows it. The window
        // decides alone, as on Windows, whether a shortcut or Cmd key applies now.
        #[cfg(target_os = "macos")]
        if shortcut.is_some() || m.platform {
            cx.stop_propagation();
        }
        if shortcut == Some(Action::Fullscreen)
            && self.text.marked.is_empty()
            && !self
                .overlays
                .preferences
                .as_ref()
                .is_some_and(|p| p.recording())
        {
            if !event.is_held {
                self.toggle_fullscreen(window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.overlays.context_menu.take().is_some() {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if self.overlays.search.is_some() {
            self.search_key(event, window, cx);
            return;
        }
        if let Some(page) = &self.overlays.preferences {
            if page.recording() {
                if !event.is_held {
                    self.capture_shortcut(key, cx);
                }
                cx.stop_propagation();
                return;
            }
            if !self.text.marked.is_empty() {
                return;
            }
            if page.searching()
                && ((m == Modifiers::secondary_key(cx) && name == "v")
                    || (m == Modifiers::shift() && name == "insert"))
            {
                self.paste_clipboard(cx);
            } else if matches!(name, "escape" | "backspace") {
                self.preference_key(name, cx);
            } else if page.searching() && !m.platform && (!m.control || m.alt) {
                // Let the font search field's text handler process plain text and IME commits.
                return;
            }
            cx.stop_propagation();
            return;
        }
        if self.overlays.launcher.is_some() {
            if name == "escape" {
                self.overlays.launcher = None;
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        let menu = self.overlays.menu.take();
        if menu.is_some() {
            cx.notify();
            if name == "escape" {
                cx.stop_propagation();
                return;
            }
        }
        if self.overlays.picker.is_some() {
            if m == Modifiers::default() {
                self.folder_key(name, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        let ctrl = m == Modifiers::control();
        if self.overlays.preview.is_some() {
            if name == "escape" {
                self.close_preview(window, cx);
            } else if let Some(action) = shortcut
                && !event.is_held
            {
                self.run_shortcut(action, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.overlays.find.is_some() {
            self.find_key(event, shortcut, window, cx);
            return;
        }
        if !self.text.marked.is_empty()
            && !matches!(shortcut, Some(Action::Next | Action::Previous))
        {
            return;
        }
        if let Some(action) = shortcut
            && (self.text.edit.is_none()
                || matches!(action, Action::Next | Action::Previous | Action::Paste))
        {
            let dismiss = action == Action::Terminals && menu == Some(crate::ui::Menu::Terminals);
            if !dismiss
                && (!event.is_held
                    || matches!(
                        action,
                        Action::PageUp
                            | Action::PageDown
                            | Action::ZoomIn
                            | Action::ZoomOut
                            | Action::Next
                            | Action::Previous
                    ))
            {
                self.run_shortcut(action, window, cx);
            }
        } else if m == Modifiers::secondary_key(cx) && name == "v" && self.text.edit.is_some() {
            self.paste_clipboard(cx);
        } else if let Some(edit) = &mut self.text.edit {
            if m.control && m.shift {
                return;
            }
            match name {
                "escape" => {
                    self.text.edit = None;
                    self.error = None;
                }
                "enter" => self.submit(cx),
                "backspace" => {
                    edit.pop();
                }
                "u" if ctrl => edit.clear(),
                _ => return,
            }
        } else if let Some(tab) = self.tabs.active.and_then(|id| self.tabs.live_mut(id)) {
            if let Some(bytes) = keys::encode(key, || tab.session.mode()) {
                tab.cancel_restart_check();
                tab.session.input(bytes);
            } else {
                return;
            }
        } else {
            return;
        }
        cx.stop_propagation();
        cx.notify();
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
