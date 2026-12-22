//! Settings changes: language, theme, fonts, directory pins and history. Each change
//! updates the live state and saves the settings files.

use crate::ui::preferences::Section;
use gpui::{Context, SharedString, Window};

use super::Workspace;
use crate::i18n::LanguagePreference;
use crate::settings::{self, FontTarget};
use crate::shortcuts::{Action, Shortcuts};
use crate::ui::Preferences;
use gpui::Keystroke;

impl super::HostContext {
    fn directories(&mut self, edit: settings::DirectoryEdit) -> &mut Vec<String> {
        match edit {
            settings::DirectoryEdit::Visit => &mut self.recent,
            settings::DirectoryEdit::Pin(_) => &mut self.pinned,
        }
    }
}

impl Workspace {
    pub(super) fn settings_writer(
        initial: &settings::Settings,
        cx: &mut Context<Self>,
    ) -> settings::Writer {
        let (tx, rx) = async_channel::bounded::<Result<(), settings::SaveError>>(1);
        cx.spawn(async move |view, cx| {
            while let Ok(result) = rx.recv().await {
                if view
                    .update(cx, |app, cx| {
                        let error = result.err().map(|failure| {
                            if let Some((rejected, previous)) = failure.shortcuts
                                && app.settings.shortcuts == rejected
                            {
                                app.settings.shortcuts = previous;
                                #[cfg(target_os = "macos")]
                                crate::ui::app_menu::install(&app.settings.shortcuts, cx);
                                cx.notify();
                            }
                            let e = failure.error;
                            tr_fmt!("无法保存设置 · {e}", "Could not save settings · {e}")
                        });
                        if app.settings_error != error {
                            app.settings_error = error;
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
        settings::Writer::new(initial, tx)
    }

    pub(crate) fn set_language(&mut self, language: LanguagePreference, cx: &mut Context<Self>) {
        if self.settings.language != language {
            self.settings.language = language;
            crate::i18n::set_language(language);
            #[cfg(target_os = "macos")]
            crate::ui::app_menu::install(&self.settings.shortcuts, cx);
            self.save_settings(cx);
        }
    }

    pub(crate) fn toggle_pin(&mut self, path: &str, cx: &mut Context<Self>) {
        let pin = !self.host.pinned.iter().any(|p| p == path);
        self.edit_directory(settings::DirectoryEdit::Pin(pin), path, cx);
        cx.notify();
    }

    pub(super) fn remember_dir(&mut self, dir: &str, cx: &mut Context<Self>) {
        if !self.host.recent.first().is_some_and(|p| p == dir) {
            self.edit_directory(settings::DirectoryEdit::Visit, dir, cx);
        }
    }

    fn edit_directory(
        &mut self,
        edit: settings::DirectoryEdit,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        let dirs = self.host.directories(edit);
        let previous = dirs.clone();
        edit.apply(dirs, path);
        if *dirs == previous {
            return;
        }
        self.host.directory_revision = self.host.directory_revision.wrapping_add(1);
        let revision = self.host.directory_revision;
        self.host.directory_pending += 1;
        let (tx, rx) = async_channel::bounded(1);
        let host = self.host.name.clone();
        let path = path.to_owned();
        self.storage.submit(move || {
            let _ = tx.try_send(edit.save(host, path, previous));
        });
        cx.spawn(async move |view, cx| {
            let result = rx
                .recv()
                .await
                .map_err(std::io::Error::other)
                .and_then(|r| r);
            let _ = view.update(cx, |app, cx| {
                app.host.directory_pending -= 1;
                match result {
                    Ok(dirs) if app.host.directory_revision == revision => {
                        let local = app.host.directories(edit);
                        if *local != dirs {
                            *local = dirs;
                            app.refresh_shared_search(true, false);
                            cx.notify();
                        }
                    }
                    Ok(_) => (),
                    Err(e) => {
                        app.error = Some(tr_fmt!(
                            "无法保存目录 · {e}",
                            "Could not save folders · {e}"
                        ));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
    pub(crate) fn save_settings(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.settings_writer.save(&self.settings) {
            self.error = Some(tr_fmt!(
                "无法保存设置 · {e}",
                "Could not save settings · {e}"
            ));
        }
        cx.notify();
    }
}

impl Workspace {
    pub(super) fn refresh_terminal_metrics(&mut self, cx: &Context<Self>) {
        self.metrics = crate::screen::Metrics::new(&self.settings, self.metrics.palette, cx);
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
            "escape" if page.shortcuts.is_some() && !page.query.is_empty() => {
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
        // Validate the new bindings before queueing them or changing the live map.
        let mut next = self.settings.clone();
        match edit(&mut next.shortcuts).and_then(|_| {
            self.settings_writer
                .save(&next)
                .map_err(|e| tr_fmt!("保存失败 · {e}", "Save failed · {e}"))
        }) {
            Ok(()) => {
                self.settings = next;
                editor.cancel();
                #[cfg(target_os = "macos")]
                crate::ui::app_menu::install(&self.settings.shortcuts, cx);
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
                self.refresh_clients(cx);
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

    pub(crate) fn toggle_hidden_directories(&mut self, cx: &mut Context<Self>) {
        self.settings.show_hidden_directories = !self.settings.show_hidden_directories;
        self.apply_hidden_filter(cx);
        self.save_settings(cx);
    }

    pub(super) fn apply_hidden_filter(&mut self, cx: &mut Context<Self>) {
        self.refresh_tree(cx);
        if let Some(picker) = &mut self.overlays.picker {
            picker.filter(self.settings.show_hidden_directories);
        }
    }

    pub(crate) fn choose_launch_default(
        &mut self,
        root: Option<&str>,
        value: Option<settings::LaunchDefault>,
        cx: &mut Context<Self>,
    ) {
        self.settings
            .set_launch_default(&self.host.name, root, value);
        self.save_settings(cx);
    }

    #[cfg(windows)]
    pub(crate) fn toggle_windows_system_path(&mut self, cx: &mut Context<Self>) {
        self.settings.append_windows_system_path = !self.settings.append_windows_system_path;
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

    pub(crate) fn toggle_system_notifications(&mut self, cx: &mut Context<Self>) {
        self.settings.system_notifications = !self.settings.system_notifications;
        self.save_settings(cx);
    }

    pub(crate) fn toggle_auto_allow(&mut self, agent: crate::Agent, cx: &mut Context<Self>) {
        if self.cli_state(agent) != super::CliState::Installed {
            return;
        }
        self.settings.toggle_auto_allow(agent);
        self.save_settings(cx);
    }

    fn shortcut_editor(&mut self) -> Option<&mut crate::ui::preferences::shortcuts::Editor> {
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
