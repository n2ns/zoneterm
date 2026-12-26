//! Project actions coordinate the model with the sidebar, focus and overlays.
use super::projects::AfterClose;
use super::{Context, Tab, Workspace};
use crate::{CloseTarget, root};
use zoneterm_engine::host::Host;

impl Workspace {
    pub(super) fn current_project_index(&self) -> Option<usize> {
        self.projects.current()
    }

    pub(crate) fn toggle_tab_pin(&mut self, id: usize) {
        self.projects.toggle_pin(&mut self.tabs, id);
        self.reveal_tab(id);
    }

    pub(crate) fn project_roots(&self) -> impl Iterator<Item = &str> {
        self.projects.roots()
    }

    pub(crate) fn project_root(&self) -> Option<&str> {
        self.projects.root()
    }

    pub(crate) fn project_tabs(&self, root: &str) -> &[Tab] {
        self.tabs.in_project(root)
    }

    pub(crate) fn project_tab_count(&self) -> usize {
        self.project_root()
            .map_or(0, |root| self.project_tabs(root).len())
    }

    pub(super) fn set_start_directory(&mut self, host: &Host, directory: String) {
        if let Some(host) = self.hosts.get_mut(host) {
            host.start_directory = directory;
        }
    }

    pub(super) fn load_project(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.projects.select(index, &mut self.hosts) {
            return;
        }
        self.clear_tab_input();
        self.overlays.context_menu = None;
        self.overlays.preview = None;
        self.overlays.menu = None;
        self.overlays.launcher = None;
        if self.sidebar.tree.is_some() {
            self.open_project_tree(cx);
        }
        self.error = None;
    }

    pub(super) fn rebuild_projects(&mut self, current: &str, cx: &mut Context<Self>) {
        if let Some(index) = self.projects.rebuild(&mut self.tabs, current) {
            self.switch_project_index(index, cx);
        }
    }

    pub(crate) fn adjacent_project(&self, forward: bool) -> Option<usize> {
        self.projects.adjacent(forward)
    }

    pub(crate) fn switch_project_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if !self.projects.contains(index) || self.overlays.pending_close.is_some() {
            return;
        }
        self.load_project(index, cx);
        if let Some(id) = self.active() {
            self.select_terminal(id, false, cx);
        } else {
            self.sync_visible_tabs(cx);
            cx.notify();
        }
    }

    pub(crate) fn switch_project(&mut self, root: &str, cx: &mut Context<Self>) {
        if let Some(index) = self.projects.index(root) {
            self.switch_project_index(index, cx);
        }
    }

    pub(crate) fn new_in_project(&mut self, root: &str, cx: &mut Context<Self>) {
        self.launch_in_project(root.to_owned(), root::path(root).to_owned(), None, None, cx);
    }

    pub(crate) fn request_close_project(&mut self, root: &str, cx: &mut Context<Self>) {
        if self.overlays.pending_close.is_some() {
            return;
        }
        if let Some(index) = self.projects.index(root) {
            if self.project_tabs(root).is_empty() {
                self.close_project(index, cx);
            } else {
                self.ask_close(CloseTarget::Project(index));
                cx.notify();
            }
        }
    }

    pub(super) fn close_project(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((root, ids, after)) = self.projects.close(index, &mut self.tabs, &mut self.hosts)
        else {
            return;
        };
        self.sidebar.collapsed.remove(&root);
        for id in ids {
            self.alerts.notifications.dismiss(id);
        }
        if !matches!(after, AfterClose::Background) {
            self.overlays.preview = None;
            self.clear_tab_input();
        }
        match after {
            AfterClose::Background => {}
            AfterClose::Select(next) => self.switch_project_index(next, cx),
            AfterClose::StartPage => {
                self.close_find(cx);
                if self.sidebar.tree.is_some() {
                    self.open_project_tree(cx);
                }
            }
        }
        cx.notify();
    }
}
