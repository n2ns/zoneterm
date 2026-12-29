//! Terminal and history search: opening, filtering, keys and results.

pub(crate) mod entries;

use super::*;
use entries::{Entry, Search, Target};

use crate::{SessionId, root};
use gpui::{KeyDownEvent, Modifiers};

impl Workspace {
    fn terminal_search(&self) -> Search {
        Search {
            entries: self
                .tabs
                .iter()
                .map(Entry::session)
                .chain(self.hosts.iter().flat_map(|host| {
                    host.pinned
                        .iter()
                        .chain(host.unpinned())
                        .map(|path| Entry::directory(&root::join(&host.id, path)))
                }))
                .collect(),
            ..Default::default()
        }
    }
    pub(crate) fn open_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.show_search(self.terminal_search(), win, cx);
    }

    pub(super) fn refresh_search_tab(&mut self, id: usize) -> bool {
        let Some(search) = self.overlays.search.as_mut().filter(|s| !s.history) else {
            return false;
        };
        let Some(index) = search
            .entries
            .iter()
            .position(|e| matches!(e.target, Target::Tab(tab, _) if tab == id))
        else {
            return false;
        };
        self.tabs
            .get(id)
            .is_some_and(|tab| search.update_entry(index, Entry::session(tab)))
    }

    pub(super) fn record_history(&mut self, id: usize) {
        let Some(tab) = self.tabs.get(id) else {
            return;
        };
        let host = self.hosts.host_of(&tab.directory).to_owned();
        let limit = self.settings.history_limit();
        let host = self.hosts.get_mut(&host);
        let open = || self.tabs.iter().flat_map(Tab::sessions).collect();
        if host.is_some_and(|host| host.history.record(tab, limit, open)) {
            self.refresh_shared_search(false, true);
        }
    }

    fn history_search(&self) -> Search {
        Search::history(
            self.hosts.current().history.entries(),
            self.project_root().map_or(self.directory(), root::path),
        )
    }

    pub(super) fn refresh_shared_search(&mut self, directories: bool, history: bool) {
        let Some(old) = &self.overlays.search else {
            return;
        };
        let mut next = match old.history {
            true if history => self.history_search(),
            false if directories => self.terminal_search(),
            _ => return,
        };
        // Preserve the selected destination when a peer inserts a row above it.
        next.query.clone_from(&old.query);
        let selected = old.visible.get(old.selected).and_then(|&id| {
            let previous = &old.entries[id];
            next.entries
                .iter()
                .position(|current| match (&previous.target, &current.target) {
                    (Target::Tab(a, _), Target::Tab(b, _)) => a == b,
                    (Target::Directory, Target::Directory) => previous.path == current.path,
                    (Target::History(a, x), Target::History(b, y)) => a == b && x == y,
                    _ => false,
                })
        });
        next.refilter(selected);
        self.overlays.search = Some(next);
    }
    pub(crate) fn open_history(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let search = self.history_search();
        self.show_search(search, win, cx);
    }
    pub(crate) fn show_search(
        &mut self,
        mut search: Search,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        search.filter();
        self.overlays.search = Some(search);
        self.overlays.clicked = false;
        self.overlays.menu = None;
        self.text.cancel_composition();
        self.pointer.pressed.clear();
        self.focus.focus(win, cx);
        cx.notify();
    }
    pub(crate) fn finish_search(
        &mut self,
        i: Option<usize>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(search) = self.overlays.search.take() else {
            return;
        };
        self.text.cancel_composition();
        self.focus.focus(win, cx);
        if let Some(entry) = i.and_then(|i| search.entries.get(i)) {
            match entry.target {
                Target::Tab(id, _) => self.activate(id, cx),
                Target::Directory => self.new_in_workspace(entry.path.clone(), win, cx),
                Target::History(agent, ref id) => {
                    self.restore_history(entry.path.clone(), agent, id.clone(), cx)
                }
            }
        }
        cx.notify();
    }
    pub(crate) fn restore_history(
        &mut self,
        directory: String,
        agent: Agent,
        id: SessionId,
        cx: &mut Context<Self>,
    ) {
        // Resolve the target on confirmation because a terminal
        // may close or switch agents while search is open.
        let mut running = self
            .tabs
            .iter()
            .filter(|t| self.is_open(t, agent, &id))
            .map(|t| t.id);
        match (running.next(), running.next()) {
            (Some(tab), None) => {
                // An explicit history selection still works after auto-restore is turned off.
                if let Some(t) = self.tabs.get_mut(tab)
                    && t.idle.sleeping
                    && t.pending_resume().is_some()
                {
                    t.idle.manual_resume = true;
                }
                self.activate(tab, cx);
            }
            (Some(_), Some(_)) => {
                self.error = Some(
                    tr!(
                        "多个终端正在使用此会话，请直接选择对应终端",
                        "This session is open in multiple terminals. Choose a terminal directly."
                    )
                    .into(),
                )
            }
            _ if self.hosts.current().lacks(agent) => self.error = Some(self.missing_client(agent)),
            _ => {
                let root = self
                    .hosts
                    .current()
                    .history
                    .entries()
                    .iter()
                    .find(|entry| {
                        entry.agent == agent && entry.id == id && entry.directory == directory
                    })
                    .map_or(directory.as_str(), |entry| entry.project_root())
                    .to_owned();
                self.resume_ai(
                    root::join(&self.hosts.current().id, &root),
                    directory,
                    agent,
                    id,
                    cx,
                );
            }
        }
    }

    /// Whether `tab` holds this session of the current host.
    pub(super) fn is_open(&self, tab: &Tab, agent: Agent, id: &SessionId) -> bool {
        self.hosts.host_of(&tab.directory) == self.hosts.current().id
            && tab.matches_history(agent, id)
    }
    pub(crate) fn search_input(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(search) = &mut self.overlays.search {
            search
                .query
                .extend(text.chars().filter(|c| !c.is_control()));
            search.filter();
            cx.notify();
        }
    }
    pub(crate) fn search_key(
        &mut self,
        event: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.text.marked.is_empty() {
            return;
        }
        let Some(search) = &mut self.overlays.search else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let ctrl = mods == Modifiers::control();
        match key {
            "escape" => self.finish_search(None, win, cx),
            "enter" => {
                if let Some(i) = search.visible.get(search.selected).copied() {
                    self.finish_search(Some(i), win, cx);
                }
            }
            "down" | "up" if !search.visible.is_empty() => {
                let count = search.visible.len();
                search.selected =
                    (search.selected + if key == "down" { 1 } else { count - 1 }) % count;
                search.scroll.scroll_to_item(search.selected);
            }
            "backspace" => {
                search.query.pop();
                search.filter();
            }
            "u" if ctrl => {
                search.query.clear();
                search.filter();
            }
            "v" if mods == Modifiers::secondary_key(cx) => self.paste_clipboard(cx),
            "insert" if mods == Modifiers::shift() => self.paste_clipboard(cx),
            _ if !mods.platform && (!mods.control || mods.alt) => return,
            _ => {}
        }
        cx.stop_propagation();
        cx.notify();
    }
}
