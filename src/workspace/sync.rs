//! One serial background reader per window. Only shared files can affect live
//! state; window placement, terminal processes and layouts belong to their slot.
use zoneterm_engine::host::Host;
use zoneterm_engine::platform::watch;

use super::{HostContext, Hosts, Workspace, preferences::SettingsState, settings};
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
#[derive(Default)]
struct Changes {
    preferences: Option<Settings>,
    recent: Option<Vec<Vec<String>>>,
    pinned: Option<Vec<Vec<String>>>,
    history: Option<Vec<Vec<Conversation>>>,
}

struct ReadPlan {
    preferences: Option<u64>,
    hosts: Vec<Before>,
}

impl ReadPlan {
    fn capture(settings: &SettingsState, hosts: &Hosts) -> Self {
        Self {
            preferences: settings.saved_revision(),
            hosts: hosts.iter().filter(|h| h.loaded).map(Before::new).collect(),
        }
    }
}

/// The state of a host before its files are read. Its own newer edits invalidate the result.
struct Before {
    host: Host,
    /// `None` while an edit is being saved.
    directories: Option<u64>,
    history: u64,
}

impl Before {
    fn new(host: &HostContext) -> Self {
        Self {
            host: host.id.clone(),
            directories: (host.directory_pending == 0).then_some(host.directory_revision),
            history: host.history.revision(),
        }
    }
}

#[derive(Default)]
struct Updates {
    preferences: Option<PreferenceChanges>,
    directories: bool,
    history: bool,
    retry: bool,
}

struct PreferenceChanges {
    language: bool,
    /// The macOS menu bar shows them. Everything else reads them from the settings.
    #[cfg(target_os = "macos")]
    shortcuts: bool,
    filter: bool,
    awake: bool,
    theme: bool,
    metrics: bool,
}

impl PreferenceChanges {
    fn between(old: &Settings, new: &Settings) -> Self {
        Self {
            language: old.language != new.language,
            #[cfg(target_os = "macos")]
            shortcuts: old.shortcuts != new.shortcuts,
            filter: old.show_hidden_directories != new.show_hidden_directories
                || old.show_ignored_files != new.show_ignored_files,
            awake: old.keep_awake != new.keep_awake,
            theme: old.theme != new.theme
                || old.terminal_theme != new.terminal_theme
                || old.directory_themes != new.directory_themes,
            metrics: old.terminal_font != new.terminal_font
                || old.terminal_size != new.terminal_size
                || old.terminal_line_height != new.terminal_line_height,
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

    /// Discard a read that raced a local edit. Reset only the stamps that need
    /// another read, even if no new filesystem event arrives.
    fn apply(
        &mut self,
        plan: ReadPlan,
        mut changes: Changes,
        settings: &mut SettingsState,
        hosts: &mut Hosts,
        resolve_fonts: impl FnOnce(&mut Settings),
    ) -> Updates {
        let mut updates = Updates::default();
        if let Some(prefs) = changes.preferences {
            if plan.preferences.is_none() || plan.preferences != settings.saved_revision() {
                self.preferences = Stamp::default();
                updates.retry = true;
            } else if let Some(old) = settings.adopt(prefs, resolve_fonts) {
                updates.preferences = Some(PreferenceChanges::between(&old, settings));
            }
        }
        for (index, before) in plan.hosts.iter().enumerate() {
            let Some(host) = hosts.get_mut(&before.host) else {
                continue;
            };
            if before.directories == Some(host.directory_revision) && host.directory_pending == 0 {
                for (incoming, local) in [
                    (&mut changes.recent, &mut host.recent),
                    (&mut changes.pinned, &mut host.pinned),
                ] {
                    if let Some(items) = incoming
                        && items[index] != *local
                    {
                        *local = std::mem::take(&mut items[index]);
                        updates.directories = true;
                    }
                }
            } else {
                self.recent = Stamp::default();
                self.pinned = Stamp::default();
                updates.retry = true;
            }
            if let Some(entries) = &mut changes.history {
                if before.history == host.history.revision() {
                    let entries = std::mem::take(&mut entries[index]);
                    updates.history |= host.history.apply_shared(entries);
                } else {
                    self.history = Stamp::default();
                    updates.retry = true;
                }
            }
        }
        updates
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
                let Ok(plan) =
                    view.update(cx, |app, _| ReadPlan::capture(&app.settings, &app.hosts))
                else {
                    break;
                };
                let path = dir.clone();
                let (mut next, changes, plan) = cx
                    .background_spawn(async move {
                        let changes = files.read(&path, &plan.hosts);
                        (files, changes, plan)
                    })
                    .await;
                let Ok(again) = view.update_in(cx, |app, win, cx| {
                    let updates = next.apply(
                        plan,
                        changes,
                        &mut app.settings,
                        &mut app.hosts,
                        |settings| settings.resolve_fonts(cx),
                    );
                    if let Some(prefs) = updates.preferences {
                        app.refresh_preferences(prefs, win, cx);
                    }
                    if updates.directories || updates.history {
                        app.refresh_shared_search(updates.directories, updates.history);
                        cx.notify();
                    }
                    updates.retry
                }) else {
                    break;
                };
                files = next;
                retry = again;
            }
        })
        .detach();
    }

    fn refresh_preferences(
        &mut self,
        changed: PreferenceChanges,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if changed.language {
            crate::i18n::set_language(self.settings.language);
        }
        #[cfg(target_os = "macos")]
        if changed.language || changed.shortcuts {
            crate::desktop::menu::install(&self.settings.shortcuts, cx);
        }
        if changed.filter {
            self.apply_entry_filter(cx);
        }
        if changed.awake {
            self.sync_awake(cx);
        }
        self.sync_sidebar_visibility();
        if changed.theme {
            self.apply_theme(win, cx);
        }
        if changed.metrics {
            self.refresh_terminal_metrics(cx);
        }
        cx.notify();
    }
}

#[test]
fn a_local_edit_during_a_read_only_invalidates_the_affected_files() {
    let (mut settings, _status) = SettingsState::new(Settings::default());
    let mut hosts = Hosts::default();
    hosts.start(
        HostContext {
            id: Host::Wsl("one".into()),
            loaded: true,
            ..Default::default()
        },
        Vec::new(),
    );
    let plan = ReadPlan::capture(&settings, &hosts);
    hosts.current_mut().directory_revision += 1;
    hosts.current_mut().recent = vec!["/local".into()];
    let mut prefs = Settings::default();
    prefs.show_hidden_directories = true;
    let changes = Changes {
        preferences: Some(prefs),
        recent: Some(vec![vec!["/peer".into()]]),
        ..Default::default()
    };
    let mut files = Files::default();
    let updates = files.apply(plan, changes, &mut settings, &mut hosts, |_| {});
    assert!(updates.retry && !updates.directories);
    assert_eq!(hosts.current().recent, ["/local"]);
    assert!(updates.preferences.unwrap().filter && settings.show_hidden_directories);
}
