//! One serial background reader per window. Only shared files can affect live
//! state; window placement, terminal processes and layouts belong to their slot.
use n2n_terminal::platform::watch;

use super::{HostContext, Workspace, settings};
use crate::{
    history::{self, Conversation, History},
    settings::Settings,
};
use gpui::{AppContext, Context, Window};
use std::{
    path::Path,
    time::{Duration, SystemTime},
};

#[derive(Default)]
struct Files {
    preferences: Stamp,
    recent: Stamp,
    pinned: Stamp,
    history: Stamp,
}

#[derive(Default)]
struct Stamp(Option<(SystemTime, u64)>);

impl Stamp {
    fn changed<T>(
        &mut self,
        dir: &Path,
        name: &str,
        read: impl FnOnce() -> Option<T>,
    ) -> Option<T> {
        let meta = dir.join(name).metadata().ok()?;
        let key = (meta.modified().ok()?, meta.len());
        if self.0 == Some(key) {
            return None;
        }
        let value = read()?;
        self.0 = Some(key);
        Some(value)
    }
}

/// The lists hold one entry for each host, in the order asked for.
struct Changes {
    preferences: Option<Settings>,
    recent: Option<Vec<Vec<String>>>,
    pinned: Option<Vec<Vec<String>>>,
    history: Option<Vec<Vec<Conversation>>>,
}

/// The state of a host before its files are read. Its own newer edits invalidate the result.
struct Before {
    host: String,
    /// `None` while an edit is being saved.
    directories: Option<u64>,
    history: u64,
}

impl Before {
    fn new(host: &HostContext) -> Self {
        Self {
            host: host.name.clone(),
            directories: (host.directory_pending == 0).then_some(host.directory_revision),
            history: host.history.revision(),
        }
    }
}

impl Files {
    fn read(&mut self, dir: &Path, hosts: &[Before]) -> Changes {
        let directories = |file| {
            hosts
                .iter()
                .map(|before| settings::shared_dirs(file, &before.host))
                .collect()
        };
        let conversations = |before: &Before| History::read_shared(&before.host);
        Changes {
            preferences: self.preferences.changed(dir, settings::SETTINGS, || {
                settings::read_shared(settings::SETTINGS)
            }),
            recent: self
                .recent
                .changed(dir, settings::RECENT, || directories(settings::RECENT)),
            pinned: self
                .pinned
                .changed(dir, settings::PINNED, || directories(settings::PINNED)),
            history: self.history.changed(dir, history::FILE, || {
                hosts.iter().map(conversations).collect()
            }),
        }
    }
}

impl Workspace {
    pub(super) fn start_shared_sync(&self, cx: &mut Context<Self>) {
        let Some(dir) = settings::config_dir() else {
            return;
        };
        let (stop, events) = match watch::start(dir.clone()) {
            Ok(pair) => pair,
            Err(e) => {
                eprintln!("Cannot start shared file listener: {e}");
                return;
            }
        };
        cx.on_release(move |_, _| drop(stop)).detach();
        cx.spawn(async move |view, cx| {
            let mut files = Files::default();
            let mut retry = false;
            while retry || events.recv().await.is_ok() {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let _ = events.try_recv();
                let Ok((revision, hosts)) = view.update(cx, |app, _| {
                    let writer = &app.settings_writer;
                    let loaded = app.host.iter().filter(|host| host.loaded);
                    (
                        (!writer.is_pending()).then(|| writer.revision()),
                        loaded.map(Before::new).collect::<Vec<_>>(),
                    )
                }) else {
                    break;
                };
                let path = dir.clone();
                let (mut next, mut changes, hosts) = cx
                    .background_spawn(async move {
                        let changes = files.read(&path, &hosts);
                        (files, changes, hosts)
                    })
                    .await;
                let Ok(again) = view.update_in(cx, |app, win, cx| {
                    let mut again = false;
                    if let Some(prefs) = changes.preferences {
                        if revision == Some(app.settings_writer.revision())
                            && !app.settings_writer.is_pending()
                        {
                            app.adopt_preferences(prefs, win, cx);
                        } else {
                            next.preferences = Stamp::default();
                            again = true;
                        }
                    }
                    let mut dirs_changed = false;
                    let mut history_changed = false;
                    for (index, before) in hosts.iter().enumerate() {
                        let Some(host) = app.host.named_mut(&before.host) else {
                            continue;
                        };
                        if before.directories == Some(host.directory_revision)
                            && host.directory_pending == 0
                        {
                            for (incoming, local) in [
                                (&mut changes.recent, &mut host.recent),
                                (&mut changes.pinned, &mut host.pinned),
                            ] {
                                if let Some(items) = incoming
                                    && items[index] != *local
                                {
                                    *local = std::mem::take(&mut items[index]);
                                    dirs_changed = true;
                                }
                            }
                        } else {
                            next.recent = Stamp::default();
                            next.pinned = Stamp::default();
                            again = true;
                        }
                        if let Some(entries) = &mut changes.history {
                            if before.history == host.history.revision() {
                                let entries = std::mem::take(&mut entries[index]);
                                history_changed |= host.history.apply_shared(entries);
                            } else {
                                next.history = Stamp::default();
                                again = true;
                            }
                        }
                    }
                    if dirs_changed || history_changed {
                        app.refresh_shared_search(dirs_changed, history_changed);
                        cx.notify();
                    }
                    again
                }) else {
                    break;
                };
                files = next;
                retry = again;
            }
        })
        .detach();
    }

    fn adopt_preferences(&mut self, mut prefs: Settings, win: &mut Window, cx: &mut Context<Self>) {
        if prefs == self.settings {
            return;
        }
        prefs.resolve_fonts(cx);
        if prefs == self.settings || !self.settings_writer.adopt(&prefs) {
            return;
        }
        let old = std::mem::replace(&mut self.settings, prefs);
        if old.unreadable().is_some() {
            self.settings_error = None;
        }
        if old.language != self.settings.language {
            crate::i18n::set_language(self.settings.language);
        }
        #[cfg(target_os = "macos")]
        if old.language != self.settings.language || old.shortcuts != self.settings.shortcuts {
            crate::ui::app_menu::install(&self.settings.shortcuts, cx);
        }
        if old.show_hidden_directories != self.settings.show_hidden_directories
            || old.show_ignored_files != self.settings.show_ignored_files
        {
            self.apply_entry_filter(cx);
        }
        self.sync_sidebar_visibility();
        if old.theme != self.settings.theme
            || old.terminal_theme != self.settings.terminal_theme
            || old.directory_themes != self.settings.directory_themes
        {
            self.apply_theme(win, cx);
        }
        if old.terminal_font != self.settings.terminal_font
            || old.terminal_size != self.settings.terminal_size
            || old.terminal_line_height != self.settings.terminal_line_height
        {
            self.refresh_terminal_metrics(cx);
        }
        cx.notify();
    }
}
