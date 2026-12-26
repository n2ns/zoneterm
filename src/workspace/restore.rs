//! Persist project layouts with optional, per-tab conversation references.

mod ai;
mod legacy;
#[cfg(test)]
mod tests;

use super::projects::Project;
use crate::{
    Workspace,
    panes::{Groups, PaneLayout, Panes},
    placement, root, settings,
};
use ai::SavedAi;
use gpui::Context;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use zoneterm_engine::host::Host;

// Decode only this distribution. Unknown or older entries in the same file must survive a save.
type Layouts = BTreeMap<String, serde_json::Value>;
pub(super) const MAX_TERMINALS: usize = 128;

pub(super) fn can_launch(open: usize) -> bool {
    open < MAX_TERMINALS
}

// Never persist commands, process state or conversation content.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Terminal {
    id: usize,
    number: usize,
    directory: String,
    cwd: String,
    name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    theme: Option<crate::theme::Theme>,
    pinned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    cmd: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "ai::decode"
    )]
    resume: Option<SavedAi>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectLayout {
    root: String,
    cwd: String,
    active: Option<usize>,
    columns: Groups,
    layout: PaneLayout,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Snapshot {
    tabs: Vec<Terminal>,
    projects: Vec<ProjectLayout>,
    current: Option<usize>,
    sidebar_width: Option<f32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    tree_selected: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    activity_selected: bool,
    collapsed: HashSet<String>,
}

impl Snapshot {
    fn replace(layouts: &mut Layouts, host: Host, next: Self) -> std::io::Result<()> {
        if let Some(data) = layouts.get(&*host.name()) {
            // Preserve unknown formats and oversized layouts. A recognized layout
            // with a stale path must still be replaceable by the next valid one.
            let previous = Self::decode(data.clone()).ok_or(std::io::ErrorKind::InvalidData)?;
            if previous.tabs.len() > MAX_TERMINALS {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
        }
        layouts.insert(host.name().into_owned(), serde_json::to_value(next)?);
        Ok(())
    }

    pub(super) fn load(host: &Host) -> Option<Self> {
        settings::read::<Layouts>(&placement::slot()?.layouts)
            .remove(&*host.name())
            .and_then(Self::decode)
    }

    pub(super) fn capture(app: &Workspace) -> Self {
        let projects = app
            .projects
            .states(&app.tabs, &app.hosts)
            .map(|(root, panes, active, cwd)| ProjectLayout {
                root: root.into(),
                cwd: cwd.into(),
                active,
                columns: panes.groups().clone(),
                layout: panes.layout().clone(),
            })
            .collect();
        Self {
            projects,
            current: app.current_project_index(),
            tabs: app
                .tabs
                .iter()
                .map(|tab| {
                    let resume = SavedAi::capture(tab, app.settings.restore_ai);
                    let lost = tab
                        .lost_cwd()
                        .filter(|_| tab.disconnected && resume.is_some());
                    Terminal {
                        id: tab.id,
                        number: tab.number,
                        directory: tab.directory.clone(),
                        cwd: lost.unwrap_or(&tab.cwd).to_owned(),
                        name: tab.name.clone(),
                        theme: tab.theme,
                        pinned: app.tabs.is_pinned(tab.id),
                        cmd: tab.cmd,
                        resume,
                    }
                })
                .collect(),
            sidebar_width: app.sidebar.width,
            tree_selected: app.sidebar.tree.is_some(),
            activity_selected: app.sidebar.activity,
            collapsed: app.sidebar.collapsed.clone(),
        }
    }

    fn decode(data: serde_json::Value) -> Option<Self> {
        if data.get("projects").is_some() {
            serde_json::from_value(data).ok()
        } else {
            serde_json::from_value::<legacy::Legacy>(data).ok()?.split()
        }
    }

    fn prepare(mut self, first_id: usize) -> Option<Self> {
        // Older windows stored WSL's exact home alias as a root or cwd. Keep
        // it distinct from an absolute home project if both were saved.
        let path =
            |s: &str| s == "~" || (s.starts_with('/') && !s.starts_with("//") && !s.contains('\0'));
        // Validate all projects and remap every tab before starting the first shell.
        if self.tabs.len() > MAX_TERMINALS
            || match self.current {
                Some(i) => i >= self.projects.len(),
                None => !self.projects.is_empty(),
            }
        {
            return None;
        }
        let mut roots = HashMap::new();
        for (index, project) in self.projects.iter().enumerate() {
            if !path(root::path(&project.root))
                || !path(&project.cwd)
                || roots.insert(project.root.as_str(), index).is_some()
            {
                return None;
            }
        }
        self.collapsed
            .retain(|dir| roots.contains_key(dir.as_str()));
        if self
            .tabs
            .iter()
            .any(|t| !roots.contains_key(t.directory.as_str()))
        {
            return None;
        }
        // Stable grouping keeps manual sidebar order within each project.
        self.tabs.sort_by_key(|tab| roots[tab.directory.as_str()]);
        ai::reject_duplicates(&mut self.tabs);
        let mut mappings = vec![HashMap::new(); self.projects.len()];
        let mut numbers = HashSet::new();
        let mut ids = HashSet::new();
        for (i, tab) in self.tabs.iter_mut().enumerate() {
            if !path(&tab.cwd)
                || tab.id == 0
                || tab.number == 0
                || !numbers.insert(tab.number)
                || !ids.insert(tab.id)
            {
                return None;
            }
            let new = first_id.checked_add(i)?;
            mappings[roots[tab.directory.as_str()]].insert(tab.id, new);
            tab.id = new;
        }
        for (project, mapping) in self.projects.iter_mut().zip(mappings) {
            if !project.columns.rebind(&mapping) {
                return None;
            }
            match project.active {
                Some(old) => {
                    let active = *mapping.get(&old)?;
                    if !project.columns.contains(&active) {
                        return None;
                    }
                    project.layout.restore(project.columns.len(), old, active);
                    project.active = Some(active);
                }
                None if mapping.is_empty() => project.layout = PaneLayout::default(),
                None => return None,
            }
        }
        self.sidebar_width = self.sidebar_width.filter(|w| w.is_finite() && *w > 0.);
        Some(self)
    }
}

impl Workspace {
    pub(crate) fn save_layout(&self) {
        if self.hosts.own().id.is_unknown() {
            return;
        }
        let Some(slot) = placement::slot() else {
            return;
        };
        let snapshot = Snapshot::capture(self);
        let host = self.hosts.own().id.clone();
        self.storage.submit(move || {
            if let Err(e) = settings::update(&slot.layouts, |layouts| {
                Snapshot::replace(layouts, host, snapshot)
            }) {
                eprintln!("Could not save layout: {e}");
            }
        });
    }

    pub(super) fn restore_layout(
        &mut self,
        snapshot: Option<Snapshot>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.tabs.is_empty() {
            return false;
        }
        let Some(saved) = snapshot.and_then(|snapshot| snapshot.prepare(self.tabs.next_id()))
        else {
            return false;
        };

        // Window preferences outlive the final project. Preserve the regular
        // startup directory when there is no project layout to restore.
        self.sidebar.tree = None;
        self.sidebar.activity = saved.activity_selected && !saved.tree_selected;
        self.sidebar.width = saved.sidebar_width;
        let Some(current) = saved.current else {
            self.open(
                root::join(&self.hosts.current().id, &self.hosts.current().directory),
                cx,
            );
            if saved.tree_selected {
                self.open_project_tree(cx);
            }
            return true;
        };
        for project in &saved.projects {
            if let Some(host) = root::host(&project.root) {
                self.hosts.ensure(&host);
            }
        }
        // Read the final project's directory only after all shells have been installed.
        for t in saved.tabs {
            let id = match t.resume.filter(|_| self.settings.restore_ai) {
                Some(resume) => Some(resume.defer(
                    &mut self.tabs,
                    t.directory,
                    t.cwd,
                    self.settings.launch_policy(),
                )),
                None => {
                    let launch = t.cmd.then_some(crate::session::Launch::Cmd);
                    self.register_session(t.directory, t.cwd, launch, cx)
                }
            };
            let Some(id) = id else {
                // Keep successful launches but never install a partial pane mapping.
                let error = self.error.take();
                self.rebuild_projects(&saved.projects[current].root, cx);
                self.error = error;
                return !self.tabs.is_empty();
            };
            debug_assert_eq!(id, t.id);
            let tab = self.tabs.get_mut(id).unwrap();
            // Idle starts hidden. The final selection only wakes visible panes.
            tab.session.set_visible(false);
            tab.name = t.name;
            tab.theme = t.theme;
            tab.number = t.number;
            if t.pinned {
                self.tabs.pinned.insert(t.id);
            }
        }
        self.tabs.sort_unstable_by_key(|t| t.id);
        let items = saved
            .projects
            .into_iter()
            .map(|project| Project {
                root: project.root,
                cwd: project.cwd,
                active: project.active,
                panes: Panes::new(project.columns, project.layout),
            })
            .collect();
        self.sidebar.collapsed = saved.collapsed;
        self.projects.install(items, &mut self.tabs);
        self.switch_project_index(current, cx);
        if saved.tree_selected {
            self.open_project_tree(cx);
        }
        true
    }
}
