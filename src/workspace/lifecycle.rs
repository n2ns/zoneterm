//! Start and close terminals. Restoration registers sessions before installing any layout.
use super::*;
use crate::{root, session::Launch};

pub(super) enum PaneTarget {
    InsertAfter(usize),
    Split { target: usize, down: bool },
}

impl Workspace {
    pub(super) fn initial_grid(&self, area: Size<Pixels>) -> WindowSize {
        let area = if area.width > px(0.) && area.height > px(0.) {
            area
        } else {
            size(px(900.), px(630.))
        };
        grid_size(area, &self.metrics)
    }

    pub(crate) fn open(&mut self, root: String, cx: &mut Context<Self>) {
        if self.project_tabs(&root).is_empty() {
            self.new_in_project(&root, cx);
        } else {
            self.switch_project(&root, cx);
        }
    }

    pub(crate) fn split_current(&mut self, id: usize, win: &mut Window, cx: &mut Context<Self>) {
        if self.projects.panes().members(id).len() > 1 {
            self.projects.split_cell(id, id, false);
            self.activate(id, cx);
        } else {
            self.split_in_direction(id, false, win, cx);
        }
    }

    pub(crate) fn split_in_direction(
        &mut self,
        id: usize,
        down: bool,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.new_near(id, LaunchTarget::Split { id, down }, win, cx);
    }

    /// Start `launch`, or a shell, in a new pane beside or below terminal `id`.
    pub(super) fn split_with(
        &mut self,
        id: usize,
        down: bool,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) {
        if self.projects.panes().index(id).is_none() {
            return;
        }
        let Some(tab) = self.tabs.get(id) else {
            return;
        };
        self.launch_in_project(
            tab.directory.clone(),
            tab.cwd.clone(),
            Some(PaneTarget::Split { target: id, down }),
            launch,
            cx,
        );
    }

    pub(super) fn launch_at(
        &mut self,
        directory: String,
        beside: Option<usize>,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) {
        let root = match self.project_root() {
            Some(root) => root.to_owned(),
            None => root::join(&self.hosts.current().id, &directory),
        };
        self.launch_in_project(
            root,
            directory,
            beside.map(PaneTarget::InsertAfter),
            launch,
            cx,
        );
    }

    pub(crate) fn resume_ai(
        &mut self,
        root: String,
        directory: String,
        agent: Agent,
        id: crate::SessionId,
        cx: &mut Context<Self>,
    ) {
        self.launch_in_project(root, directory, None, Some(Launch::Resume(agent, id)), cx);
    }

    pub(super) fn launch_in_project(
        &mut self,
        root: String,
        directory: String,
        beside: Option<PaneTarget>,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) {
        let root = self.projects.known(root);
        let Some(id) = self.register_session(root, directory.clone(), launch, cx) else {
            return;
        };
        let index = self.projects.ensure(&self.tabs.get(id).unwrap().directory);
        self.load_project(index, cx);
        match beside {
            Some(PaneTarget::InsertAfter(target)) => self.split_right(id, target, cx),
            Some(PaneTarget::Split { target, down }) => {
                self.projects.split_cell(id, target, down);
                self.activate(id, cx);
            }
            None => self.activate(id, cx),
        }
        self.remember_dir(&directory, cx);
    }

    pub(super) fn register_session(
        &mut self,
        root: String,
        directory: String,
        launch: Option<Launch>,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let area = self
            .current()
            .map(|t| t.view.bounds.size)
            .unwrap_or_default();
        let size = self.initial_grid(area);
        match self.tabs.register(
            self.hosts.of(&root),
            &self.settings,
            root,
            directory,
            launch,
            size,
        ) {
            Ok((id, rx)) => {
                if let Some(rx) = rx {
                    self.watch_session(id, rx, cx);
                }
                Some(id)
            }
            Err(message) => {
                self.error = Some(message);
                cx.notify();
                None
            }
        }
    }

    pub(crate) fn close(&mut self, id: usize, cx: &mut Context<Self>) {
        if self.overlays.pending_close.is_some() {
            return;
        }
        if self.tabs.get(id).is_some_and(Tab::protected) {
            self.ask_close(crate::CloseTarget::Tab(id));
            cx.notify();
            return;
        }
        self.close_now(id, cx);
    }

    pub(super) fn close_now(&mut self, id: usize, cx: &mut Context<Self>) {
        let Some(closed) = self.projects.remove_tab(&mut self.tabs, id) else {
            return;
        };
        self.alerts.notifications.dismiss(id);
        self.overlays.context_menu = None;
        if self.project_tabs(&closed.root).is_empty() {
            self.sidebar.collapsed.remove(&closed.root);
        }
        if closed.was_active {
            self.clear_tab_input(cx);
            if let Some(next) = closed.next {
                // A shell that ends on its own does not interrupt an edit.
                let edited = self.overlays.preview.take_if(|preview| preview.unsaved());
                self.activate(next, cx);
                if edited.is_some() {
                    self.overlays.preview = edited;
                }
            }
        }
        // A choice for a pane that is gone would do nothing.
        if let Some((target, _)) = &self.overlays.launcher
            && match target {
                LaunchTarget::Split { id, .. } => !self.tabs.contains(*id),
                LaunchTarget::Arrange(_) => self.active().is_none(),
                LaunchTarget::Current(_) | LaunchTarget::Workspace(_) => false,
            }
        {
            self.overlays.launcher = None;
        }
        self.sync_visible_tabs(cx);
        cx.notify();
    }
}
