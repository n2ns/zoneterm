use gpui::{Context, ScrollStrategy, Task, UniformListScrollHandle, Window, prelude::*};

use crate::{Workspace, dirs::Entry, root, settings::Settings};
use zoneterm_engine::host::Host;

pub(super) fn parent_path(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .filter(|p| !p.is_empty())
        .unwrap_or("/")
}

pub(crate) struct FolderPicker {
    pub(crate) host: Host,
    /// Waits for the login to the host. An error means that it failed.
    pub(crate) connecting: bool,
    /// The list of hosts is open.
    pub(crate) choosing_host: bool,
    /// Always start a terminal in the chosen folder, even if it has some.
    pub(super) new_terminal: bool,
    pub(crate) path: String,
    entries: Vec<Entry>,
    pub(crate) visible: Vec<usize>,
    pub(crate) selected: Option<usize>,
    pub(crate) scroll: UniformListScrollHandle,
    pub(crate) loading: bool,
    pub(crate) error: Option<String>,
    // Cancel pending callbacks on navigation or close so late results cannot replace the new listing.
    pub(crate) _load: Task<()>,
}

impl FolderPicker {
    fn loading(host: Host, path: String, load: Task<()>) -> Self {
        Self {
            host,
            connecting: false,
            choosing_host: false,
            new_terminal: false,
            path,
            entries: Vec::new(),
            visible: Vec::new(),
            selected: None,
            scroll: Default::default(),
            loading: true,
            error: None,
            _load: load,
        }
    }

    pub(super) fn filter(&mut self, settings: &Settings) {
        self.visible.clear();
        self.visible.extend(
            self.entries
                .iter()
                .enumerate()
                .filter_map(|(i, entry)| settings.shows(entry).then_some(i)),
        );
        self.selected = None;
        self.scroll = Default::default();
    }

    pub(crate) fn entry(&self, index: usize) -> Option<&str> {
        self.visible
            .get(index)
            .map(|&i| self.entries[i].name.as_str())
    }

    fn child(&self, index: usize) -> Option<String> {
        let name = self.entry(index)?;
        Some(format!("{}/{name}", self.path.trim_end_matches('/')))
    }
}

impl Workspace {
    pub(crate) fn choose_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // The window's own host is unknown if it could not start.
        let host = Some(&self.hosts.current().id).filter(|host| !host.is_unknown());
        let first = || self.hosts.locations().next().map(|host| &host.id);
        let Some(host) = host.or_else(first).cloned() else {
            return self.choose_host(window, cx);
        };
        self.overlays.menu = None;
        self.focus.focus(window, cx);
        self.pointer.pressed.clear();
        self.text.cancel_composition();
        self.pick_folder(host, cx);
    }

    /// Choose a folder and start a terminal in it, whatever it has already.
    pub(super) fn choose_terminal_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.choose_folder(window, cx);
        if let Some(picker) = &mut self.overlays.picker {
            picker.new_terminal = true;
        } else if let Some(picker) = &mut self.overlays.hosts {
            picker.new_terminal = true;
        }
    }

    /// Choose a folder on `host` and start a terminal in it, whatever it has already.
    pub(crate) fn pick_terminal_folder(&mut self, host: Host, cx: &mut Context<Self>) {
        self.pick_folder(host, cx);
        if let Some(picker) = &mut self.overlays.picker {
            picker.new_terminal = true;
        }
    }

    /// Choose a folder on `host`, after logging in to it if it is an SSH host.
    pub(crate) fn pick_folder(&mut self, host: Host, cx: &mut Context<Self>) {
        self.overlays.launcher = None;
        self.overlays.search = None;
        self.overlays.resize = None;
        self.overlays.clicked = false;
        self.choose_picker_host(false, cx);
        let ready = |host: &Host| self.hosts.get(host).is_some_and(|host| host.ready());
        if !host.is_ssh() || ready(&host) {
            return self.browse_host(host, cx);
        }
        let new_terminal = self
            .overlays
            .picker
            .as_ref()
            .is_some_and(|p| p.new_terminal);
        self.overlays.picker = Some(FolderPicker {
            connecting: true,
            new_terminal,
            ..FolderPicker::loading(host.clone(), String::new(), Task::ready(()))
        });
        self.connect_host(&host, cx);
    }

    /// Open or close the list of hosts in the folder picker.
    pub(crate) fn choose_picker_host(&mut self, open: bool, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.overlays.picker {
            picker.choosing_host = open;
            cx.notify();
        }
    }

    /// The mouse is pressed on a dialog or beside it, before anything reacts.
    pub(crate) fn press_dialog(&mut self, click_count: usize, cx: &mut Context<Self>) {
        self.overlays.clicked |= click_count <= 1;
        if !self.overlays.clicked {
            cx.stop_propagation();
        }
    }

    /// Browse `host` from where its terminals start.
    pub(super) fn browse_host(&mut self, host: Host, cx: &mut Context<Self>) {
        let start = self
            .hosts
            .get(&host)
            .map_or("", |host| self.directory_on(host));
        let path = if start.starts_with('/') && !start.starts_with("//") {
            start.to_owned()
        } else {
            "/".into()
        };
        self.list_folder(host, path, cx);
    }

    /// Show another folder of the same host.
    pub(crate) fn browse(&mut self, path: String, cx: &mut Context<Self>) {
        // The folders of an SSH host cannot be listed before the login.
        if let Some(picker) = self.overlays.picker.as_ref().filter(|p| !p.connecting) {
            self.list_folder(picker.host.clone(), path, cx);
        }
    }

    /// Whether the folder that the picker shows can be opened. An SSH host that cannot run
    /// n2n-server lists no folders, but terminals still start in those it is known to have.
    pub(crate) fn picker_ready(&self) -> bool {
        self.overlays.picker.as_ref().is_some_and(|picker| {
            let known = || {
                let host = self.hosts.get(&picker.host);
                picker.host.is_ssh()
                    && host.is_some_and(|host| {
                        self.directory_on(host) == picker.path || host.recent.contains(&picker.path)
                    })
            };
            // The list of drives is not a folder.
            let drives = picker.host == Host::Windows && picker.path == "/";
            !picker.loading
                && !picker.connecting
                && (picker.error.is_none() || known())
                && (!drives || picker.selected.is_some())
        })
    }

    fn list_folder(&mut self, host: Host, path: String, cx: &mut Context<Self>) {
        let name = host.clone();
        let directory = path.clone();
        let (owner, query) = zoneterm_engine::host::Query::cancellable();
        let read = cx.background_spawn(async move { query.list(&name, &directory) });
        let load = cx.spawn(async move |view, cx| {
            let result = read.await;
            drop(owner);
            let _ = view.update(cx, |this, cx| {
                if let Some(picker) = &mut this.overlays.picker {
                    picker.loading = false;
                    match result {
                        Ok(entries) => {
                            picker.entries = entries;
                            picker.filter(&this.settings);
                        }
                        Err(message) => picker.error = Some(message),
                    }
                    cx.notify();
                }
            });
        });
        // A login may finish while the list of hosts is open.
        let picker = self.overlays.picker.as_ref();
        let (choosing_host, new_terminal) =
            picker.map_or((false, false), |p| (p.choosing_host, p.new_terminal));
        self.overlays.picker = Some(FolderPicker {
            choosing_host,
            new_terminal,
            ..FolderPicker::loading(host, path, load)
        });
        cx.notify();
    }

    pub(crate) fn enter_folder(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(path) = self.overlays.picker.as_ref().and_then(|p| p.child(index)) {
            self.browse(path, cx);
        }
    }

    pub(crate) fn folder_key(&mut self, key: &str, win: &mut Window, cx: &mut Context<Self>) {
        let ready = self.picker_ready();
        let Some(picker) = &mut self.overlays.picker else {
            return;
        };
        match key {
            "escape" if picker.choosing_host => picker.choosing_host = false,
            _ if picker.choosing_host => return,
            "escape" => self.overlays.picker = None,
            "enter" if picker.connecting => {
                if picker.error.is_some() {
                    let host = picker.host.clone();
                    self.pick_folder(host, cx);
                }
            }
            _ if picker.connecting => return,
            "backspace" | "left" if picker.path != "/" => {
                let path = parent_path(&picker.path).to_owned();
                self.browse(path, cx);
            }
            "down" | "up" if !picker.visible.is_empty() => {
                let last = picker.visible.len() - 1;
                let i = if key == "down" {
                    picker.selected.map_or(0, |i| (i + 1).min(last))
                } else {
                    picker.selected.map_or(last, |i| i.saturating_sub(1))
                };
                picker.selected = Some(i);
                picker.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
            }
            "right" => {
                if let Some(index) = picker.selected {
                    self.enter_folder(index, cx);
                }
            }
            "enter" if ready => {
                let path = picker
                    .selected
                    .and_then(|i| picker.child(i))
                    .unwrap_or_else(|| picker.path.clone());
                let root = root::join(&picker.host, &path);
                let new_terminal = picker.new_terminal;
                self.overlays.picker = None;
                if new_terminal {
                    self.new_in_workspace(root, win, cx);
                } else {
                    self.open_recent(root, win, cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }
}
