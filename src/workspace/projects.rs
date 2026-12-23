//! Directory workspaces share a terminal registry, never a pane layout.
//! A switch moves pane state without moving or restarting any PTY.
use super::{Context, Tab, Workspace};
use crate::{CloseTarget, panes::Panes, root};

#[derive(Default)]
pub(super) struct Projects {
    items: Vec<Project>,
    current: Option<usize>,
}

// While selected, the live fields reside in Workspace for the renderer and input
// handlers. Inactive projects own these fields here, including empty layouts.
pub(super) struct Project {
    pub(super) root: String,
    pub(super) cwd: String,
    pub(super) active: Option<usize>,
    pub(super) panes: Panes,
}

impl Projects {
    pub(super) fn index(&self, root: &str) -> Option<usize> {
        let (host, path) = (root::host(root), root::path(root));
        self.items.iter().position(|p| {
            root::host(&p.root) == host
                && root::same_folder(host.unwrap_or_default(), root::path(&p.root), path)
        })
    }

    /// The name of the open workspace for the folder of `root`, or `root` itself.
    pub(super) fn known(&self, root: String) -> String {
        match self.index(&root) {
            Some(index) => self.items[index].root.clone(),
            None => root,
        }
    }

    pub(super) fn ensure(&mut self, root: &str) -> usize {
        if let Some(index) = self.index(root) {
            return index;
        }
        // The sidebar groups workspaces by host.
        let last = self
            .items
            .iter()
            .rposition(|project| root::host(&project.root) == root::host(root));
        let index = last.map_or(self.items.len(), |last| last + 1);
        if let Some(current) = self.current.as_mut().filter(|current| **current >= index) {
            *current += 1;
        }
        let project = Project {
            root: root.into(),
            cwd: root::path(root).into(),
            active: None,
            panes: Panes::default(),
        };
        self.items.insert(index, project);
        index
    }
}

impl Workspace {
    pub(super) fn current_project_index(&self) -> Option<usize> {
        self.projects.current
    }

    // A background shell can change cwd after its workspace becomes inactive.
    pub(super) fn project_states(
        &self,
    ) -> impl Iterator<Item = (&str, &Panes, Option<usize>, &str)> {
        self.projects.items.iter().enumerate().map(|(i, project)| {
            let (panes, active, cwd) = if self.projects.current == Some(i) {
                (&self.panes, self.tabs.active, &self.host.directory)
            } else {
                (&project.panes, project.active, &project.cwd)
            };
            let cwd = active
                .and_then(|id| self.tabs.get(id))
                .map_or(cwd, |tab| &tab.cwd);
            (project.root.as_str(), panes, active, cwd.as_str())
        })
    }

    /// Pin or unpin a terminal without bringing a background project to the front.
    pub(crate) fn toggle_tab_pin(&mut self, id: usize) {
        self.tabs.toggle_pin(id);
        let index = self
            .tabs
            .get(id)
            .and_then(|t| self.projects.index(&t.directory));
        let panes = match index {
            Some(i) if self.projects.current != Some(i) => &mut self.projects.items[i].panes,
            _ => &mut self.panes,
        };
        panes.sort_pins(&self.tabs.pinned);
        self.reveal_tab(id);
    }

    pub(crate) fn project_roots(&self) -> impl Iterator<Item = &str> {
        self.projects.items.iter().map(|p| p.root.as_str())
    }

    pub(crate) fn project_root(&self) -> Option<&str> {
        Some(&self.projects.items[self.projects.current?].root)
    }

    pub(crate) fn project_tabs(&self, root: &str) -> &[Tab] {
        let Some(first) = self.tabs.iter().position(|tab| tab.directory == root) else {
            return &[];
        };
        let group = &self.tabs[first..];
        let end = group
            .iter()
            .position(|tab| tab.directory != root)
            .unwrap_or(group.len());
        &group[..end]
    }

    pub(crate) fn project_tab_count(&self) -> usize {
        self.project_root()
            .map_or(0, |root| self.project_tabs(root).len())
    }

    /// The start directory of a host is kept here while its workspace is the current one.
    pub(super) fn set_start_directory(&mut self, host: &str, directory: String) {
        match self.projects.current {
            Some(index) if self.host.name == host => self.projects.items[index].cwd = directory,
            _ => {
                if let Some(host) = self.host.named_mut(host) {
                    host.directory = directory;
                }
            }
        }
    }

    fn swap_project(&mut self, index: usize) {
        let project = &mut self.projects.items[index];
        std::mem::swap(&mut project.panes, &mut self.panes);
        std::mem::swap(&mut project.active, &mut self.tabs.active);
        std::mem::swap(&mut project.cwd, &mut self.host.directory);
    }

    pub(super) fn load_project(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.projects.current == Some(index) {
            return;
        }
        self.text.cancel_composition();
        self.text.edit = None;
        self.pointer.pressed.clear();
        self.overlays.context_menu = None;
        self.overlays.preview = None;
        self.overlays.menu = None;
        self.overlays.launcher = None;
        self.panes.layout_mut().cancel_resize();
        if let Some(old) = self.projects.current {
            self.swap_project(old);
        }
        self.host.select(&self.projects.items[index].root);
        self.swap_project(index);
        self.projects.current = Some(index);
        if self.sidebar.tree.is_some() {
            self.open_project_tree(cx);
        }
        self.error = None;
    }

    pub(super) fn install_projects(
        &mut self,
        items: Vec<Project>,
        current: usize,
        cx: &mut Context<Self>,
    ) {
        self.projects = Projects {
            items,
            current: None,
        };
        self.tabs.active = None;
        self.panes = Panes::default();
        self.switch_project_index(current, cx);
    }

    // On a failed restore, keep only registered terminals in one pane per root. The workspace of
    // `current` is shown if it has any.
    pub(super) fn rebuild_projects(&mut self, current: &str, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        self.tabs.sort_unstable_by_key(|t| t.id);
        let mut projects = Projects::default();
        for tab in &self.tabs {
            let index = projects.ensure(&tab.directory);
            let project = &mut projects.items[index];
            project
                .panes
                .select(tab.id, project.active, |group| group.len());
            project.active = Some(tab.id);
            project.cwd.clone_from(&tab.cwd);
        }
        for project in &mut projects.items {
            project.panes.sort_pins(&self.tabs.pinned);
        }
        let current = projects.items.iter().position(|p| p.root == current);
        let current = current.unwrap_or(projects.items.len() - 1);
        self.install_projects(projects.items, current, cx);
    }

    pub(crate) fn adjacent_project(&self, forward: bool) -> Option<usize> {
        crate::order::cycle_index(self.projects.current?, self.projects.items.len(), forward)
    }

    pub(crate) fn switch_project_index(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.projects.items.len() || self.overlays.pending_close.is_some() {
            return;
        }
        self.load_project(index, cx);
        if let Some(id) = self.tabs.active {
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
        let Some(project) = self.projects.items.get(index) else {
            return;
        };
        let ids: Vec<_> = self
            .project_tabs(&project.root)
            .iter()
            .map(|t| t.id)
            .collect();
        self.sidebar.collapsed.remove(&project.root);
        for id in ids {
            self.alerts.notifications.dismiss(id);
            self.tabs.remove(id);
        }
        let closed = self.projects.items.remove(index);
        match self.projects.current {
            Some(current) if current == index => {
                self.overlays.preview = None;
                self.projects.current = None;
                // The host starts in the last opened folder again, not where a shell went.
                self.host.directory = closed.cwd;
                self.panes = Panes::default();
                self.tabs.active = None;
                self.text.cancel_composition();
                self.text.edit = None;
                self.pointer.pressed.clear();
                if let Some(last) = self.projects.items.len().checked_sub(1) {
                    self.switch_project_index(index.min(last), cx);
                } else {
                    // The start page offers the folders of the window's own host.
                    self.host.select("");
                    self.close_find(cx);
                    if self.sidebar.tree.is_some() {
                        self.open_project_tree(cx);
                    }
                }
            }
            Some(current) if current > index => self.projects.current = Some(current - 1),
            _ => {}
        }
        cx.notify();
    }

    // Middle-click also closes tabs in background projects. Their selection and
    // last working directory must change without taking focus from the front.
    pub(super) fn remove_from_project(&mut self, tab: &Tab) -> Option<usize> {
        let index = self.projects.index(&tab.directory)?;
        if self.projects.current == Some(index) {
            return self.panes.remove(tab.id);
        }
        let project = &mut self.projects.items[index];
        let next = project.panes.remove(tab.id);
        if project.active == Some(tab.id) {
            project.active = next;
            if let Some(id) = next {
                project.panes.select(id, None, |_| 0);
            }
            project.cwd.clone_from(
                next.and_then(|id| self.tabs.get(id))
                    .map_or(&tab.cwd, |t| &t.cwd),
            );
        }
        None
    }
}
