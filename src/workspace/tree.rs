//! Switching workspaces drops the old directory tree and its pending callbacks.
use super::{Workspace, folder::parent_path, tree_model::Tree};
use crate::{
    root,
    ui::overlays::{FullscreenPanel, SidebarView},
};
use gpui::{Context, Task, Window, prelude::*};
use std::collections::HashMap;

pub(crate) struct DirectoryTree {
    pub(crate) model: Tree,
    loads: HashMap<String, Task<()>>,
}

impl Workspace {
    pub(crate) fn hover_workspace(&mut self, over: &bool, _: &mut Window, cx: &mut Context<Self>) {
        self.sidebar.peek_timer = None;
        if *over && self.sidebar.hidden && !self.sidebar.peeking && !cx.has_active_drag() {
            self.sidebar.peek_timer = Some(cx.spawn(async move |view, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(300))
                    .await;
                let _ = view.update(cx, |app, cx| {
                    app.sidebar.peeking = true;
                    if let Some(id) = app.tabs.active {
                        app.reveal_tab(id);
                    }
                    cx.notify();
                });
            }));
        }
    }

    pub(crate) fn dismiss_workspace_peek(&mut self, cx: &mut Context<Self>) {
        if self.sidebar.peeking {
            self.sidebar.peeking = false;
            cx.notify();
        }
    }

    pub(crate) fn select_sidebar(
        &mut self,
        view: SidebarView,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from_settings = self.overlays.preferences.is_some();
        self.focus_workspace(win, cx);
        self.overlays.menu = None;
        let same = self.sidebar.view() == view;
        if !same {
            self.sidebar.activity = view == SidebarView::Activity;
            if view == SidebarView::Explorer {
                self.open_project_tree(cx);
            } else {
                self.sidebar.tree = None;
                if view == SidebarView::Workspace
                    && let Some(id) = self.tabs.active
                {
                    self.reveal_tab(id);
                }
            }
        }
        // The view behind Settings is not active until the user selects it again.
        if self.fullscreen() && from_settings {
            self.reveal_panel(Some(FullscreenPanel::Sidebar), cx);
        } else if (same && !from_settings)
            || (self.sidebar.hidden && !self.fullscreen_sidebar_visible())
        {
            self.toggle_sidebar(win, cx);
        }
        cx.notify();
    }

    /// Without a workspace the panel is open but lists nothing.
    pub(super) fn open_project_tree(&mut self, cx: &mut Context<Self>) {
        let root = self.project_root().map_or("", root::path);
        self.tree_root(root.to_owned(), cx);
    }

    fn tree_root(&mut self, path: String, cx: &mut Context<Self>) {
        let empty = path.is_empty();
        self.sidebar.tree = Some(DirectoryTree {
            model: Tree::new(path),
            loads: HashMap::new(),
        });
        if !empty {
            self.toggle_branch(0, cx);
        }
    }

    pub(crate) fn tree_up(&mut self, cx: &mut Context<Self>) {
        if let Some(tree) = &self.sidebar.tree {
            self.tree_root(parent_path(&tree.model.rows[0].path).to_owned(), cx);
        }
    }

    pub(crate) fn refresh_tree(&mut self, cx: &mut Context<Self>) {
        if let Some(tree) = &self.sidebar.tree {
            self.tree_root(tree.model.rows[0].path.clone(), cx);
        }
    }

    pub(crate) fn collapse_branches(&mut self, cx: &mut Context<Self>) {
        if let Some(tree) = &mut self.sidebar.tree {
            tree.loads
                .retain(|path, _| path == &tree.model.rows[0].path);
            tree.model.collapse_all();
            cx.notify();
        }
    }

    pub(crate) fn toggle_branch(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tree) = &mut self.sidebar.tree else {
            return;
        };
        cx.notify();
        let Some(path) = tree.model.toggle(index) else {
            if let Some(node) = tree.model.rows.get(index) {
                let prefix = format!("{}/", node.path.trim_end_matches('/'));
                tree.loads
                    .retain(|path, _| path != &node.path && !path.starts_with(&prefix));
            }
            return;
        };
        let host = self.hosts.current().id.clone();
        let dir = path.clone();
        let (owner, query) = zoneterm_engine::host::Query::cancellable();
        let read = cx.background_spawn(async move { query.entries(&host, &dir) });
        tree.loads.insert(
            path.clone(),
            cx.spawn(async move |view, cx| {
                let result = read.await;
                drop(owner);
                let _ = view.update(cx, |app, cx| {
                    if let Some(tree) = &mut app.sidebar.tree {
                        tree.loads.remove(&path);
                        let settings = &app.settings;
                        tree.model.finish(
                            &path,
                            result.map(|mut entries| {
                                entries.retain(|entry| settings.shows(entry));
                                entries
                            }),
                        );
                        cx.notify();
                    }
                });
            }),
        );
    }
}
