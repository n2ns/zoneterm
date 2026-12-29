//! Apply key routes to the window. Input fields handle their own editing keys.
use super::routing::{self, KeyTarget, Priority};
use crate::{Workspace, keys};
use gpui::{Context, KeyDownEvent, Modifiers, Window};

impl Workspace {
    pub(crate) fn cancel_terminal_drag(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pointer.drag.take().is_none() {
            return false;
        }
        cx.stop_active_drag(window)
    }

    pub(crate) fn key_down(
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
        if crate::desktop::menu::system_key(key) {
            return;
        }
        let shortcut = self.settings.shortcuts.resolve(key);
        let composing = !self.text.marked.is_empty();
        if let Some(priority) =
            routing::priority(&self.overlays, shortcut, self.hosts.own().loaded, composing)
        {
            match priority {
                Priority::Fullscreen if !event.is_held => self.toggle_fullscreen(window, cx),
                Priority::Prompt => return self.prompt_key(event, cx),
                Priority::Approval if name == "escape" => self.answer_approval(None, window, cx),
                Priority::Loading => return,
                Priority::Close if name == "escape" => self.cancel_close(window, cx),
                Priority::About if matches!(name, "escape" | "enter") => {
                    self.set_about(false, window, cx)
                }
                Priority::Handoff if name == "escape" => self.cancel_handoff(window, cx),
                Priority::Hosts => self.host_key(name, cx),
                _ => {}
            }
            cx.stop_propagation();
            return;
        }
        if name == "escape" && self.cancel_terminal_drag(window, cx) {
            cx.stop_propagation();
            return;
        }
        // The window decides whether a shortcut applies before the macOS menu can run it.
        #[cfg(target_os = "macos")]
        if shortcut.is_some() || m.platform {
            cx.stop_propagation();
        }
        let target = routing::key_target(
            &self.overlays,
            shortcut,
            event.is_held,
            composing,
            self.text.edit.is_some(),
        );
        if target.closes_menu() && self.overlays.menu.take().is_some() {
            cx.notify();
        }
        match target {
            KeyTarget::ContextMenu => {
                self.overlays.context_menu = None;
                cx.notify();
            }
            KeyTarget::Search => return self.search_key(event, window, cx),
            KeyTarget::Record => {
                if !event.is_held {
                    self.capture_shortcut(key, cx);
                }
            }
            KeyTarget::Preferences => {
                if composing {
                    return;
                }
                let searching = self.overlays.preferences.as_ref().unwrap().searching();
                if searching
                    && ((m == Modifiers::secondary_key(cx) && name == "v")
                        || (m == Modifiers::shift() && name == "insert"))
                {
                    self.paste_clipboard(cx);
                } else if matches!(name, "escape" | "backspace") {
                    self.preference_key(name, cx);
                } else if searching && !m.platform && (!m.control || m.alt) {
                    return;
                }
            }
            KeyTarget::Launcher => {
                self.overlays.launcher = None;
                cx.notify();
            }
            KeyTarget::Menu => {}
            KeyTarget::Picker => {
                if m == Modifiers::default() {
                    self.folder_key(name, window, cx);
                }
            }
            KeyTarget::Preview => {
                let editor = self.overlays.preview.as_ref().unwrap().editor.as_ref();
                let editing = editor.is_some_and(|editor| editor.visible);
                if editor.is_some() && m == Modifiers::secondary_key(cx) && name == "s" {
                    if !event.is_held {
                        self.save_file(window, cx);
                    }
                } else if name == "escape" {
                    self.close_preview(window, cx);
                } else if let Some(action) = shortcut
                    && !event.is_held
                {
                    self.run_shortcut(action, window, cx);
                } else if editing {
                    // The text input of the editor gets the character.
                    return;
                }
            }
            KeyTarget::Find => return self.find_key(event, shortcut, window, cx),
            KeyTarget::Composition => return,
            KeyTarget::Shortcut(action) => {
                self.run_shortcut(action, window, cx);
                cx.notify();
            }
            KeyTarget::Suppress => cx.notify(),
            KeyTarget::Rename => {
                let edit = self.text.edit.as_mut().unwrap();
                if m == Modifiers::secondary_key(cx) && name == "v" {
                    self.paste_clipboard(cx);
                } else if m.control && m.shift {
                    return;
                } else {
                    match name {
                        "escape" => {
                            self.cancel_rename(cx);
                        }
                        "enter" => self.submit(cx),
                        "backspace" => {
                            edit.backspace();
                        }
                        // The caret stays at the end of the name.
                        "left" | "right" | "home" | "end" => edit.selected = false,
                        "u" if m == Modifiers::control() => edit.clear(),
                        _ => return,
                    }
                }
                cx.notify();
            }
            KeyTarget::Terminal => {
                let Some(tab) = self.active().and_then(|id| self.tabs.live_mut(id)) else {
                    return;
                };
                let Some(bytes) = keys::encode(key, || tab.session.mode()) else {
                    return;
                };
                tab.cancel_restart_check();
                tab.session.input(bytes);
                cx.notify();
            }
        }
        cx.stop_propagation();
    }
}
