//! Project state transitions. No window, task scheduling or rendering is needed here.
use crate::{
    Tab,
    order::pane_insert_index,
    panes::{Area, Arrangement, Destination, PaneLayout, Panes},
    root,
    tabs::Tabs,
    workspace::Hosts,
};
use zoneterm_engine::host::Host;

#[derive(Default)]
pub(super) struct Projects {
    items: Vec<Project>,
    current: Option<usize>,
    panes: Panes,
}

/// Inactive projects keep their selection, layout and last directory here.
/// Selecting one exchanges them for the active slots in Tabs, Projects and Hosts.
/// Its cwd then holds the host's start directory until the project is left.
pub(super) struct Project {
    pub(super) root: String,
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

    pub(super) fn root(&self) -> Option<&str> {
        Some(&self.items[self.current?].root)
    }

    pub(super) fn roots(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|p| p.root.as_str())
    }

    pub(super) fn adjacent(&self, forward: bool) -> Option<usize> {
        crate::order::cycle_index(self.current?, self.items.len(), forward)
    }

    pub(super) fn panes(&self) -> &Panes {
        &self.panes
    }

    pub(super) fn layout_mut(&mut self) -> &mut PaneLayout {
        self.panes.layout_mut()
    }

    pub(super) fn arrange(&mut self, mode: Arrangement, area: Area) {
        self.panes.arrange(mode, area);
    }

    pub(super) fn split_cell(&mut self, id: usize, target: usize, down: bool) {
        self.panes.split_cell(id, target, down);
    }

    pub(super) fn relocate(&mut self, tabs: &Tabs, id: usize, dest: Destination) -> bool {
        tabs.get(id)
            .is_some_and(|tab| self.root() == Some(&tab.directory))
            && self.panes.relocate(id, dest, &tabs.pinned)
    }

    pub(super) fn collapse(&mut self, tabs: &Tabs, id: usize, area: Area) -> Option<usize> {
        let next = self.panes.collapse(id, area, &tabs.pinned)?;
        Some(tabs.active.filter(|active| *active != id).unwrap_or(next))
    }

    // A background shell can change cwd after its workspace becomes inactive.
    pub(super) fn states<'a>(
        &'a self,
        tabs: &'a Tabs,
        hosts: &'a Hosts,
    ) -> impl Iterator<Item = (&'a str, &'a Panes, Option<usize>, &'a str)> {
        self.items.iter().enumerate().map(move |(i, project)| {
            let (panes, active, cwd) = if self.current == Some(i) {
                (&self.panes, tabs.active, &hosts.current().directory)
            } else {
                (&project.panes, project.active, &project.cwd)
            };
            let cwd = active
                .and_then(|id| tabs.get(id))
                .map_or(cwd, |tab| &tab.cwd);
            (project.root.as_str(), panes, active, cwd.as_str())
        })
    }

    pub(super) fn toggle_pin(&mut self, tabs: &mut Tabs, id: usize) {
        tabs.toggle_pin(id);
        let index = tabs.get(id).and_then(|t| self.index(&t.directory));
        let panes = match index {
            Some(i) if self.current != Some(i) => &mut self.items[i].panes,
            _ => &mut self.panes,
        };
        panes.sort_pins(&tabs.pinned);
    }

    pub(super) fn set_start_directory(
        &mut self,
        hosts: &mut Hosts,
        host: &Host,
        directory: String,
    ) {
        if let Some(index) = self.current.filter(|_| hosts.current().id == *host) {
            self.items[index].cwd = directory;
        } else if let Some(host) = hosts.get_mut(host) {
            host.directory = directory;
        }
    }

    fn swap(&mut self, index: usize, tabs: &mut Tabs, hosts: &mut Hosts) {
        let project = &mut self.items[index];
        std::mem::swap(&mut project.panes, &mut self.panes);
        std::mem::swap(&mut project.active, &mut tabs.active);
        std::mem::swap(&mut project.cwd, &mut hosts.current_mut().directory);
    }

    /// Switch layout, selection and host together, before any UI callback can observe them.
    pub(super) fn select(&mut self, index: usize, tabs: &mut Tabs, hosts: &mut Hosts) -> bool {
        if self.current == Some(index) || index >= self.items.len() {
            return false;
        }
        self.panes.layout_mut().cancel_resize();
        if let Some(old) = self.current {
            self.swap(old, tabs, hosts);
        }
        hosts.select(&self.items[index].root);
        self.swap(index, tabs, hosts);
        self.current = Some(index);
        true
    }

    /// Select a tab after its project has been brought to the front.
    pub(super) fn select_tab(&mut self, tabs: &mut Tabs, hosts: &mut Hosts, index: usize) {
        let tab = &tabs[index];
        self.panes.select(tab.id, tabs.active, |members| {
            let peers = tabs
                .iter()
                .filter(|t| t.directory == tab.directory && !tabs.is_pinned(t.id))
                .map(|t| (t.id, t.number));
            pane_insert_index(members, peers, tab.number)
        });
        hosts.current_mut().directory.clone_from(&tab.cwd);
        tabs.active = Some(tab.id);
    }

    pub(super) fn install(&mut self, items: Vec<Project>, tabs: &mut Tabs) {
        *self = Self {
            items,
            ..Self::default()
        };
        tabs.active = None;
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
        self.install(projects.items, tabs);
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
                hosts.current_mut().directory = closed.cwd;
                self.panes = Panes::default();
                tabs.active = None;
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
    pub(super) fn remove_tab(
        &mut self,
        tabs: &mut Tabs,
        hosts: &mut Hosts,
        id: usize,
    ) -> Option<ClosedTab> {
        let tab = tabs.remove(id)?;
        let active = tabs.active == Some(id);
        let mut next = None;
        if let Some(index) = self.index(&tab.directory) {
            if self.current == Some(index) {
                next = self.panes.remove(id);
            } else {
                let project = &mut self.items[index];
                let replacement = project.panes.remove(id);
                if project.active == Some(id) {
                    project.active = replacement;
                    if let Some(id) = replacement {
                        project.panes.select(id, None, |_| 0);
                    }
                    project.cwd.clone_from(
                        replacement
                            .and_then(|id| tabs.get(id))
                            .map_or(&tab.cwd, |t| &t.cwd),
                    );
                }
            }
        }
        if active {
            tabs.active = None;
            if next.is_none() {
                hosts.current_mut().directory = tab.cwd;
            }
        }
        Some(ClosedTab {
            root: tab.directory,
            was_active: active,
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
