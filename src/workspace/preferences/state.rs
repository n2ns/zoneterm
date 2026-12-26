//! The live settings and the writer that owns their last accepted snapshot.
use crate::{
    settings::{SaveError, Settings, Writer},
    shortcuts::Shortcuts,
};
use std::ops::{Deref, DerefMut};

pub(in crate::workspace) struct SettingsState {
    current: Settings,
    writer: Writer,
    error: Option<String>,
}

// Settings fields remain directly editable by the actions that own them.
impl Deref for SettingsState {
    type Target = Settings;
    fn deref(&self) -> &Settings {
        &self.current
    }
}

impl DerefMut for SettingsState {
    fn deref_mut(&mut self) -> &mut Settings {
        &mut self.current
    }
}

pub(super) struct SaveChanges {
    pub shortcuts: bool,
    pub error: bool,
}

fn not_saved(e: std::io::Error) -> String {
    tr_fmt!("无法保存设置 · {e}", "Could not save settings · {e}")
}

impl SettingsState {
    pub(in crate::workspace) fn new(
        current: Settings,
    ) -> (Self, async_channel::Receiver<Result<(), SaveError>>) {
        let error = current.unreadable().map(|e| {
            tr_fmt!(
                "无法读取设置，已禁用 AI 自动允许和设置保存 · {e}",
                "Could not read settings. Auto-approval and saving are disabled · {e}"
            )
        });
        let (tx, rx) = async_channel::bounded(1);
        let writer = Writer::new(&current, tx);
        (
            Self {
                current,
                writer,
                error,
            },
            rx,
        )
    }

    pub(in crate::workspace) fn error(&self) -> &Option<String> {
        &self.error
    }

    pub(super) fn save(&mut self) -> Result<(), String> {
        self.writer.save(&self.current).map_err(not_saved)
    }

    /// Only a valid edit accepted by the queue changes the live bindings.
    pub(super) fn change_shortcut(
        &mut self,
        edit: impl FnOnce(&mut Shortcuts) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut next = self.current.clone();
        edit(&mut next.shortcuts)?;
        self.writer
            .save(&next)
            .map_err(|e| tr_fmt!("保存失败 · {e}", "Save failed · {e}"))?;
        self.current = next;
        Ok(())
    }

    /// A rejected snapshot cannot undo an edit made while the write was in flight.
    pub(super) fn saved(&mut self, result: Result<(), SaveError>) -> SaveChanges {
        let mut shortcuts = false;
        let error = result.err().map(|failure| {
            if let Some((rejected, previous)) = failure.shortcuts
                && self.current.shortcuts == rejected
            {
                self.current.shortcuts = previous;
                shortcuts = true;
            }
            not_saved(failure.error)
        });
        let changed = self.error != error;
        self.error = error;
        SaveChanges {
            shortcuts,
            error: changed,
        }
    }

    #[cfg(not(target_os = "macos"))]
    pub(in crate::workspace) fn saved_revision(&self) -> Option<u64> {
        (!self.writer.is_pending()).then(|| self.writer.revision())
    }

    /// The accepted settings also become the baseline for subsequent local saves.
    #[cfg(not(target_os = "macos"))]
    pub(in crate::workspace) fn adopt(
        &mut self,
        mut next: Settings,
        resolve_fonts: impl FnOnce(&mut Settings),
    ) -> Option<Settings> {
        if next == self.current {
            return None;
        }
        resolve_fonts(&mut next);
        if next == self.current || !self.writer.adopt(&next) {
            return None;
        }
        let old = std::mem::replace(&mut self.current, next);
        if old.unreadable().is_some() {
            self.error = None;
        }
        Some(old)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::Action;

    #[test]
    fn a_rejected_save_only_reverts_the_shortcuts_it_tried_to_save() {
        let (mut settings, _status) = SettingsState::new(Settings::default());
        let mut rejected = Shortcuts::default();
        rejected.clear(Action::Next);
        let failure = || {
            Err(SaveError {
                error: std::io::Error::other("unavailable"),
                shortcuts: Some((rejected.clone(), Shortcuts::default())),
            })
        };
        settings.shortcuts = rejected.clone();
        settings.shortcuts.clear(Action::New);
        let newer = settings.shortcuts.clone();
        let change = settings.saved(failure());
        assert!(change.error && !change.shortcuts);
        assert_eq!(settings.shortcuts, newer);
        settings.shortcuts = rejected.clone();
        assert!(settings.saved(failure()).shortcuts);
        assert_eq!(settings.shortcuts, Shortcuts::default());
        assert!(settings.saved(Ok(())).error);
        assert!(settings.error().is_none());
    }
}
