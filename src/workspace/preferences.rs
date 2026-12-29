//! Settings changes: language, theme, fonts, directory pins and history. Each change
//! updates the live state and saves the settings files.

pub(crate) mod page;
use gpui::{Context, SharedString, Window};
use page::Section;
use zoneterm_engine::host::Host;

use super::Workspace;
use crate::i18n::LanguagePreference;
use crate::root;
use crate::settings::{self, DirectoryEdit, FontTarget};
use crate::shortcuts::{Action, Shortcuts};
use gpui::Keystroke;
use page::Preferences;

mod directories;
mod state;
pub(super) use state::SettingsState;

fn folders_not_saved(e: &std::io::Error) -> String {
    tr_fmt!("无法保存目录 · {e}", "Could not save folders · {e}")
}

impl SettingsState {
    pub(super) fn load(cx: &mut Context<Workspace>) -> Self {
        let settings = settings::Settings::load(cx);
        crate::i18n::set_language(settings.language);
        #[cfg(target_os = "macos")]
        crate::desktop::menu::install(&settings.shortcuts, cx);
        let (state, rx) = Self::new(settings);
        cx.spawn(async move |view, cx| {
            while let Ok(result) = rx.recv().await {
                if view
                    .update(cx, |app, cx| {
                        let changed = app.settings.saved(result);
                        #[cfg(target_os = "macos")]
                        if changed.shortcuts {
                            crate::desktop::menu::install(&app.settings.shortcuts, cx);
                        }
                        if changed.shortcuts || changed.error {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        state
    }
}

impl Workspace {
    pub(crate) fn set_language(&mut self, language: LanguagePreference, cx: &mut Context<Self>) {
        if self.settings.language != language {
            self.settings.language = language;
            crate::i18n::set_language(language);
            #[cfg(target_os = "macos")]
            crate::desktop::menu::install(&self.settings.shortcuts, cx);
            self.save_settings(cx);
        }
    }

    pub(crate) fn toggle_pin(&mut self, host: &Host, path: &str, cx: &mut Context<Self>) {
        let Some(context) = self.hosts.get(host) else {
            return;
        };
        let pin = !context.pinned.iter().any(|p| p == path);
        self.edit_directory(host, DirectoryEdit::Pin(pin), path, cx);
        cx.notify();
    }

    /// Drop a folder from the recent and the pinned ones.
    pub(crate) fn forget_dir(&mut self, host: &Host, path: &str, cx: &mut Context<Self>) {
        for edit in [DirectoryEdit::Forget, DirectoryEdit::Pin(false)] {
            self.edit_directory(host, edit, path, cx);
        }
        cx.notify();
    }

    /// Drop an SSH host from the locations, with its folders and its workspaces, which have no
    /// terminals. A connection to it stays open for this window.
    pub(crate) fn forget_host(&mut self, host: &Host, cx: &mut Context<Self>) {
        let here = |root: &str| root::host(root).as_ref() == Some(host);
        if self.tabs.iter().any(|tab| here(&tab.directory)) {
            return;
        }
        loop {
            let index = self.project_roots().position(here);
            let Some(index) = index else { break };
            self.close_project(index, cx);
        }
        self.hosts.remove(host);
        let (tx, rx) = async_channel::bounded(1);
        let host = host.clone();
        self.storage.submit(move || {
            let _ = tx.try_send(settings::forget_host(&host));
        });
        cx.spawn(async move |view, cx| {
            if let Ok(Err(e)) = rx.recv().await {
                let _ = view.update(cx, |app, cx| {
                    app.error = Some(folders_not_saved(&e));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn remember_dir(&mut self, dir: &str, cx: &mut Context<Self>) {
        let host = self.hosts.current().id.clone();
        self.set_start_directory(&host, dir.to_owned());
        if !self
            .hosts
            .current()
            .recent
            .first()
            .is_some_and(|p| p == dir)
        {
            self.edit_directory(&host, DirectoryEdit::Visit, dir, cx);
        }
    }

    fn edit_directory(
        &mut self,
        host: &Host,
        edit: DirectoryEdit,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(write) = self
            .hosts
            .get_mut(host)
            .and_then(|h| h.edit_directory(edit, path))
        else {
            return;
        };
        let pending = write.submit(&self.storage);
        cx.spawn(async move |view, cx| {
            let saved = pending.await;
            let _ = view.update(cx, |app, cx| {
                let Some(context) = app.hosts.get_mut(&saved.host) else {
                    return;
                };
                match context.folders_saved(saved) {
                    Ok(true) => app.refresh_shared_search(true, false),
                    Ok(false) => return,
                    Err(e) => app.error = Some(folders_not_saved(&e)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn save_settings(&mut self, cx: &mut Context<Self>) {
        if let Err(message) = self.settings.save() {
            self.error = Some(message);
        }
        cx.notify();
    }
}

impl Workspace {
    pub(super) fn refresh_terminal_metrics(&mut self, cx: &Context<Self>) {
        self.metrics = crate::screen::Metrics::new(&self.settings, self.metrics.palette, cx);
    }

    pub(crate) fn set_terminal_density(&mut self, preset: (u32, u32), cx: &mut Context<Self>) {
        if self.settings.terminal_density() == preset {
            return;
        }
        let (size, height) = preset;
        let face = self.settings.terminal_font.clone();
        FontTarget::Terminal.apply(&mut self.settings, face, size);
        self.settings.set_line_height(height);
        self.refresh_terminal_metrics(cx);
        self.save_settings(cx);
    }

    pub(crate) fn set_terminal_line_height(&mut self, percent: u32, cx: &mut Context<Self>) {
        let old = self.settings.terminal_line_height;
        self.settings.set_line_height(percent);
        if old != self.settings.terminal_line_height {
            self.refresh_terminal_metrics(cx);
            self.save_settings(cx);
        }
    }

    fn apply_font(
        &mut self,
        target: FontTarget,
        face: SharedString,
        size: u32,
        cx: &mut Context<Self>,
    ) {
        if target.face(&self.settings) == face.as_str() && target.size(&self.settings) == size {
            return;
        }
        target.apply(&mut self.settings, face, size);
        if target == FontTarget::Terminal {
            self.refresh_terminal_metrics(cx);
        }
        self.save_settings(cx);
    }

    pub(crate) fn set_font_face(
        &mut self,
        target: FontTarget,
        face: String,
        cx: &mut Context<Self>,
    ) {
        self.apply_font(target, face.into(), target.size(&self.settings), cx);
    }

    pub(crate) fn change_font_size(
        &mut self,
        target: FontTarget,
        delta: i32,
        cx: &mut Context<Self>,
    ) {
        let (min, max) = target.limits();
        let next = target
            .size(&self.settings)
            .saturating_add_signed(delta)
            .clamp(min, max);
        self.apply_font(target, target.family(&self.settings).clone(), next, cx);
    }

    pub(crate) fn reset_font(&mut self, target: FontTarget, cx: &mut Context<Self>) {
        self.apply_font(target, target.default_face(cx), target.defaults().1, cx);
    }

    pub(crate) fn zoom_terminal(&mut self, delta: i32, cx: &mut Context<Self>) {
        self.change_font_size(FontTarget::Terminal, delta, cx);
    }
}

impl Workspace {
    pub(crate) fn open_settings(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let mut fonts = win.text_system().all_font_names();
        fonts.retain(|name| !name.starts_with('@'));
        fonts.sort_by_cached_key(|name| name.to_lowercase());
        fonts.dedup();
        self.overlays.preferences = Some(Preferences {
            fonts,
            ..Default::default()
        });
        self.overlays.menu = None;
        self.overlays.search = None;
        self.overlays.find = None;
        self.text.cancel_composition();
        self.pointer.pressed.clear();
        self.focus.focus(win, cx);
        cx.notify();
    }
    pub(crate) fn preference_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(page) = &mut self.overlays.preferences else {
            return;
        };
        match key {
            "escape" if page.shortcuts.as_ref().is_some_and(|s| s.confirm_reset) => {
                page.shortcuts.as_mut().unwrap().confirm_reset = false;
            }
            "escape" if page.searching() && !page.query.is_empty() => {
                page.query.clear();
                page.query_changed();
            }
            "back" | "escape" if page.choosing.is_some() => {
                page.choosing = None;
                page.query.clear();
                self.text.cancel_composition();
            }
            "back" | "escape" => {
                self.text.cancel_composition();
                self.overlays.preferences = None;
            }
            "backspace" if page.searching() => {
                page.query.pop();
                page.query_changed();
            }
            _ => return,
        }
        cx.notify();
    }
}

impl Workspace {
    pub(crate) fn capture_shortcut(&mut self, key: &Keystroke, cx: &mut Context<Self>) {
        let Some(editor) = self
            .overlays
            .preferences
            .as_mut()
            .and_then(|p| p.shortcuts.as_mut())
        else {
            return;
        };
        let Some(action) = editor.recording else {
            return;
        };
        if key.key == "escape" {
            editor.cancel();
            cx.notify();
        } else {
            self.change_shortcut(|keys| keys.bind(action, key), cx);
        }
    }
    pub(crate) fn change_shortcut(
        &mut self,
        edit: impl FnOnce(&mut Shortcuts) -> Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self
            .overlays
            .preferences
            .as_mut()
            .and_then(|p| p.shortcuts.as_mut())
        else {
            return;
        };
        match self.settings.change_shortcut(edit) {
            Ok(()) => {
                editor.cancel();
                #[cfg(target_os = "macos")]
                crate::desktop::menu::install(&self.settings.shortcuts, cx);
            }
            Err(error) => {
                editor.confirm_reset = false;
                editor.error = Some(error);
            }
        }
        cx.notify();
    }

    pub(crate) fn select_settings_section(
        &mut self,
        section: Section,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(page) = &mut self.overlays.preferences {
            if page.section == section && page.choosing.is_none() {
                return;
            }
            page.select(section);
            if section == Section::Ai {
                let host = self.hosts.current().id.clone();
                self.refresh_clients(&host, cx);
            }
            self.text.cancel_composition();
            self.focus.focus(win, cx);
            cx.notify();
        }
    }

    pub(crate) fn focus_workspace(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.overlays.preferences.take().is_some() {
            self.text.cancel_composition();
            cx.notify();
        }
        self.focus.focus(win, cx);
    }

    /// Open the font list for `target`.
    pub(crate) fn choose_font(&mut self, target: FontTarget, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.overlays.preferences {
            page.choosing = Some(target);
            page.query.clear();
        }
        cx.notify();
    }

    /// Apply a font picked from the list and close the list.
    pub(crate) fn pick_font(&mut self, target: FontTarget, font: String, cx: &mut Context<Self>) {
        self.text.cancel_composition();
        if let Some(page) = &mut self.overlays.preferences {
            page.choosing = None;
            page.query.clear();
        }
        self.set_font_face(target, font, cx);
    }

    pub(crate) fn toggle_preview_line_numbers(&mut self, cx: &mut Context<Self>) {
        self.settings.preview_line_numbers = !self.settings.preview_line_numbers;
        self.save_settings(cx);
    }

    pub(crate) fn toggle_compact_ui(&mut self, cx: &mut Context<Self>) {
        self.settings.compact_ui = !self.settings.compact_ui;
        self.save_settings(cx);
    }

    pub(crate) fn toggle_hidden_directories(&mut self, cx: &mut Context<Self>) {
        self.settings.show_hidden_directories = !self.settings.show_hidden_directories;
        self.apply_entry_filter(cx);
        self.save_settings(cx);
    }

    pub(crate) fn toggle_ignored_files(&mut self, cx: &mut Context<Self>) {
        self.settings.show_ignored_files = !self.settings.show_ignored_files;
        self.apply_entry_filter(cx);
        self.save_settings(cx);
    }

    pub(super) fn apply_entry_filter(&mut self, cx: &mut Context<Self>) {
        self.refresh_tree(cx);
        if let Some(picker) = &mut self.overlays.picker {
            picker.filter(&self.settings);
        }
    }

    pub(crate) fn choose_launch_default(
        &mut self,
        root: Option<&str>,
        value: Option<settings::LaunchDefault>,
        cx: &mut Context<Self>,
    ) {
        self.settings
            .set_launch_default(&self.hosts.current().id, root.map(root::path), value);
        self.save_settings(cx);
    }

    #[cfg(windows)]
    pub(crate) fn toggle_windows_system_path(&mut self, cx: &mut Context<Self>) {
        self.settings.append_windows_system_path = !self.settings.append_windows_system_path;
        self.save_settings(cx);
    }

    pub(crate) fn toggle_keep_awake(&mut self, cx: &mut Context<Self>) {
        self.settings.keep_awake = !self.settings.keep_awake;
        self.sync_awake(cx);
        self.save_settings(cx);
    }

    pub(crate) fn toggle_hibernate(&mut self, cx: &mut Context<Self>) {
        self.settings.hibernate = !self.settings.hibernate;
        self.save_settings(cx);
    }

    pub(crate) fn toggle_restore_ai(&mut self, cx: &mut Context<Self>) {
        self.settings.restore_ai = !self.settings.restore_ai;
        self.save_settings(cx);
    }

    /// A shorter history drops sessions only when it is saved next, so a wrong click can be undone.
    pub(crate) fn set_history_limit(
        &mut self,
        limit: settings::HistoryLimit,
        cx: &mut Context<Self>,
    ) {
        self.settings.ai_history_limit = limit;
        self.save_settings(cx);
    }

    pub(crate) fn toggle_system_notifications(&mut self, cx: &mut Context<Self>) {
        self.settings.system_notifications = !self.settings.system_notifications;
        self.save_settings(cx);
    }

    pub(crate) fn toggle_clipboard_read(&mut self, cx: &mut Context<Self>) {
        self.settings.clipboard_read = !self.settings.clipboard_read;
        self.save_settings(cx);
    }

    pub(crate) fn toggle_auto_allow(&mut self, agent: crate::Agent, cx: &mut Context<Self>) {
        if !self.can_auto_approve(agent) {
            return;
        }
        self.settings.toggle_auto_allow(agent);
        self.save_settings(cx);
    }

    fn shortcut_editor(&mut self) -> Option<&mut page::Editor> {
        self.overlays
            .preferences
            .as_mut()
            .and_then(|p| p.shortcuts.as_mut())
    }

    /// Clicking the shortcut search box stops recording and focuses the query.
    pub(crate) fn focus_shortcut_query(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.shortcut_editor() {
            editor.cancel();
            self.focus.focus(win, cx);
            cx.notify();
        }
    }

    pub(crate) fn clear_settings_query(&mut self, cx: &mut Context<Self>) {
        if let Some(page) = &mut self.overlays.preferences {
            page.query.clear();
            if let Some(editor) = &mut page.shortcuts {
                editor.cancel();
            }
            page.query_changed();
            self.text.cancel_composition();
            cx.notify();
        }
    }

    /// First click on "Reset all" asks for confirmation.
    pub(crate) fn ask_reset_shortcuts(&mut self, cx: &mut Context<Self>) {
        if self.shortcut_editor().is_some() {
            self.text.cancel_composition();
            let editor = self.shortcut_editor().expect("checked above");
            editor.cancel();
            editor.confirm_reset = true;
            cx.notify();
        }
    }

    /// Start or stop recording a new key for `action`.
    pub(crate) fn toggle_recording(
        &mut self,
        action: Action,
        recording: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(editor) = self.shortcut_editor() {
            editor.cancel();
            editor.recording = (!recording).then_some(action);
            self.text.cancel_composition();
            cx.notify();
        }
    }
}
