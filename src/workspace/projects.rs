//! Project state transitions. No window, task scheduling or rendering is needed here.
use crate::{
    Tab,
    order::pane_insert_index,
    panes::{Area, Arrangement, Destination, PaneLayout, Panes},
    root,
    tabs::Tabs,
    workspace::Hosts,
};

#[derive(Default)]
pub(super) struct Projects {
    items: Vec<Project>,
    current: Option<usize>,
    /// What `panes` returns while no project is open.
    no_panes: Panes,
}

/// A project keeps its selection, layout and last directory, whether it is the current one or not.
pub(super) struct Project {
    pub(super) root: String,
    /// The directory of the active terminal, used for new terminals.
    pub(super) cwd: String,
    pub(super) active: Option<usize>,
    pub(super) panes: Panes,
}

impl Projects {
    pub(super) fn index(&self, root: &str) -> Option<usize> {
        let (host, path) = (root::host(root), root::path(root));
        let on = host.clone().unwrap_or_default();
        self.items.iter().position(|p| {
            root::host(&p.root) == host && root::same_folder(&on, root::path(&p.root), path)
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

pub(super) struct ClosedTab {
    pub root: String,
    pub was_active: bool,
    pub next: Option<usize>,
}

pub(super) enum AfterClose {
    Background,
    Select(usize),
    StartPage,
}

impl Projects {
    pub(super) fn contains(&self, index: usize) -> bool {
        index < self.items.len()
    }

    pub(super) fn current(&self) -> Option<usize> {
        self.current
    }

    fn front(&self) -> Option<&Project> {
        Some(&self.items[self.current?])
    }

    fn front_mut(&mut self) -> Option<&mut Project> {
        Some(&mut self.items[self.current?])
    }

    pub(super) fn root(&self) -> Option<&str> {
        self.front().map(|project| project.root.as_str())
    }

    /// The selected terminal of the current project.
    pub(super) fn active(&self) -> Option<usize> {
        self.front()?.active
    }

    /// The directory of the current project.
    pub(super) fn directory(&self) -> Option<&str> {
        self.front().map(|project| project.cwd.as_str())
    }

    /// Follow the active terminal to another directory. Returns whether it changed.
    pub(super) fn set_directory(&mut self, directory: &str) -> bool {
        let Some(project) = self.front_mut().filter(|p| p.cwd != directory) else {
            return false;
        };
        directory.clone_into(&mut project.cwd);
        true
    }

    pub(super) fn roots(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|p| p.root.as_str())
    }

    pub(super) fn adjacent(&self, forward: bool) -> Option<usize> {
        crate::order::cycle_index(self.current?, self.items.len(), forward)
    }

    pub(super) fn panes(&self) -> &Panes {
        self.front()
            .map_or(&self.no_panes, |project| &project.panes)
    }

    pub(super) fn layout_mut(&mut self) -> Option<&mut PaneLayout> {
        self.front_mut().map(|project| project.panes.layout_mut())
    }

    pub(super) fn cancel_resize(&mut self) -> bool {
        self.layout_mut().is_some_and(PaneLayout::cancel_resize)
    }

    pub(super) fn arrange(&mut self, mode: Arrangement, area: Area) {
        if let Some(project) = self.front_mut() {
            project.panes.arrange(mode, area);
        }
    }

    pub(super) fn split_cell(&mut self, id: usize, target: usize, down: bool) {
        if let Some(project) = self.front_mut() {
            project.panes.split_cell(id, target, down);
        }
    }

    pub(super) fn relocate(&mut self, tabs: &Tabs, id: usize, dest: Destination) -> bool {
        let Some(project) = self.front_mut() else {
            return false;
        };
        tabs.get(id)
            .is_some_and(|tab| project.root == tab.directory)
            && project.panes.relocate(id, dest, &tabs.pinned)
    }

    pub(super) fn collapse(&mut self, tabs: &Tabs, id: usize, area: Area) -> Option<usize> {
        let project = self.front_mut()?;
        let next = project.panes.collapse(id, area, &tabs.pinned)?;
        Some(
            project
                .active
                .filter(|active| *active != id)
                .unwrap_or(next),
        )
    }

    // A background shell can change cwd after its workspace becomes inactive.
    pub(super) fn states<'a>(
        &'a self,
        tabs: &'a Tabs,
    ) -> impl Iterator<Item = (&'a str, &'a Panes, Option<usize>, &'a str)> {
        self.items.iter().map(move |project| {
            let tab = project.active.and_then(|id| tabs.get(id));
            let cwd = tab.map_or(&project.cwd, |tab| &tab.cwd);
            let root = project.root.as_str();
            (root, &project.panes, project.active, cwd.as_str())
        })
    }

    pub(super) fn toggle_pin(&mut self, tabs: &mut Tabs, id: usize) {
        tabs.toggle_pin(id);
        let index = tabs.get(id).and_then(|t| self.index(&t.directory));
        if let Some(index) = index {
            self.items[index].panes.sort_pins(&tabs.pinned);
        }
    }

    /// Switch project and host together, before any UI callback can observe them.
    pub(super) fn select(&mut self, index: usize, hosts: &mut Hosts) -> bool {
        if self.current == Some(index) || index >= self.items.len() {
            return false;
        }
        self.cancel_resize();
        hosts.select(&self.items[index].root);
        self.current = Some(index);
        true
    }

    /// Select a tab after its project has been brought to the front.
    pub(super) fn select_tab(&mut self, tabs: &Tabs, index: usize) {
        let Some(project) = self.front_mut() else {
            return;
        };
        let tab = &tabs[index];
        project.panes.select(tab.id, project.active, |members| {
            let peers = tabs
                .iter()
                .filter(|t| t.directory == tab.directory && !tabs.is_pinned(t.id))
                .map(|t| (t.id, t.number));
            pane_insert_index(members, peers, tab.number)
        });
        project.cwd.clone_from(&tab.cwd);
        project.active = Some(tab.id);
    }

    pub(super) fn install(&mut self, items: Vec<Project>) {
        *self = Self {
            items,
            ..Self::default()
        };
    }

    /// Restore only the tabs whose sessions could be registered, in one pane per root.
    pub(super) fn rebuild(&mut self, tabs: &mut Tabs, current: &str) -> Option<usize> {
        if tabs.is_empty() {
            return None;
        }
        tabs.sort_unstable_by_key(|t| t.id);
        let mut projects = Projects::default();
        for tab in &*tabs {
            let index = projects.ensure(&tab.directory);
            let project = &mut projects.items[index];
            project
                .panes
                .select(tab.id, project.active, |group| group.len());
            project.active = Some(tab.id);
            project.cwd.clone_from(&tab.cwd);
        }
        for project in &mut projects.items {
            project.panes.sort_pins(&tabs.pinned);
        }
        let index = projects
            .items
            .iter()
            .position(|p| p.root == current)
            .unwrap_or(projects.items.len() - 1);
        self.install(projects.items);
        Some(index)
    }

    pub(super) fn close(
        &mut self,
        index: usize,
        tabs: &mut Tabs,
        hosts: &mut Hosts,
    ) -> Option<(String, Vec<usize>, AfterClose)> {
        let root = &self.items.get(index)?.root;
        let ids: Vec<_> = tabs.in_project(root).iter().map(|t| t.id).collect();
        for &id in &ids {
            tabs.remove(id);
        }
        let closed = self.items.remove(index);
        let after = match self.current {
            Some(current) if current == index => {
                self.current = None;
                if let Some(last) = self.items.len().checked_sub(1) {
                    AfterClose::Select(index.min(last))
                } else {
                    hosts.select("");
                    AfterClose::StartPage
                }
            }
            _ => {
                if let Some(current) = self.current.as_mut().filter(|i| **i > index) {
                    *current -= 1;
                }
                AfterClose::Background
            }
        };
        Some((closed.root, ids, after))
    }

    /// Background tabs have their own pane selection and do not take keyboard focus.
    pub(super) fn remove_tab(&mut self, tabs: &mut Tabs, id: usize) -> Option<ClosedTab> {
        let tab = tabs.remove(id)?;
        let Some(index) = self.index(&tab.directory) else {
            return Some(ClosedTab {
                root: tab.directory,
                was_active: false,
                next: None,
            });
        };
        let current = self.current == Some(index);
        let project = &mut self.items[index];
        let was_active = project.active == Some(id);
        let next = project.panes.remove(id);
        if was_active {
            // The window selects the next terminal of the current project.
            project.active = next.filter(|_| !current);
            if let Some(id) = project.active {
                project.panes.select(id, None, |_| 0);
            }
            if !current || next.is_none() {
                let next = next.and_then(|id| tabs.get(id));
                project
                    .cwd
                    .clone_from(next.map_or(&tab.cwd, |tab| &tab.cwd));
            }
        }
        Some(ClosedTab {
            root: tab.directory,
            was_active: was_active && current,
            next,
        })
    }
}

impl Tabs {
    pub(super) fn in_project(&self, root: &str) -> &[Tab] {
        let Some(first) = self.iter().position(|tab| tab.directory == root) else {
            return &[];
        };
        let group = &self[first..];
        let end = group
            .iter()
            .position(|tab| tab.directory != root)
            .unwrap_or(group.len());
        &group[..end]
    }
}

#[cfg(test)]
mod tests;
