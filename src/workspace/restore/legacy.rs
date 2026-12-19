//! Convert the single mixed pane layout on read, without touching other distributions.
use super::{Groups, HashSet, MAX_TERMINALS, PaneLayout, ProjectLayout, Snapshot, Terminal};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Legacy {
    tabs: Vec<Terminal>,
    columns: Groups,
    layout: PaneLayout,
    active: usize,
    sidebar_width: Option<f32>,
    collapsed: HashSet<String>,
}

impl Legacy {
    pub(super) fn split(mut self) -> Option<Snapshot> {
        if self.tabs.len() > MAX_TERMINALS || !self.columns.contains(&self.active) {
            return None;
        }
        let ids = self.tabs.iter().map(|t| (t.id, t.id)).collect();
        if !self.columns.rebind(&ids) {
            return None;
        }

        // Keep each pane's selection and ordering wherever possible. A pane which
        // mixed projects contributes a group to each of those projects.
        let mut projects = Vec::new();
        let mut roots = HashSet::new();
        for tab in &self.tabs {
            if !roots.insert(&tab.directory) {
                continue;
            }
            let mut columns = self.columns.clone();
            for other in self.tabs.iter().filter(|t| t.directory != tab.directory) {
                columns.remove(other.id);
            }
            let active = if columns.contains(&self.active) {
                self.active
            } else {
                *columns.first()?
            };
            projects.push(ProjectLayout {
                root: tab.directory.clone(),
                cwd: self.tabs.iter().find(|t| t.id == active)?.cwd.clone(),
                active: Some(active),
                columns,
                layout: self.layout.clone(),
            });
        }
        Some(Snapshot {
            current: Some(
                projects
                    .iter()
                    .position(|p| p.active == Some(self.active))?,
            ),
            projects,
            tabs: self.tabs,
            sidebar_width: self.sidebar_width,
            tree_selected: false,
            activity_selected: false,
            collapsed: self.collapsed,
        })
    }
}
