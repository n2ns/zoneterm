//! What the sidebar shows, and in which order.
use super::{HostContext, Workspace};
use crate::{Pixels, Tab, root};
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SidebarView {
    Workspace,
    Explorer,
    Activity,
}

#[cfg(any(test, feature = "window-test"))]
type RailBounds = std::rc::Rc<std::cell::Cell<Option<[gpui::Bounds<Pixels>; 6]>>>;

/// Sidebar presentation: visibility, width and collapsed directory groups.
#[derive(Default)]
pub(crate) struct SidebarState {
    #[cfg(any(test, feature = "window-test"))]
    pub rail_bounds: RailBounds,
    pub hidden: bool,
    pub peek_timer: Option<gpui::Task<()>>,
    pub peeking: bool,
    pub tree: Option<crate::workspace::tree::DirectoryTree>,
    pub activity: bool,
    pub activity_clock: Option<gpui::Task<()>>,
    /// All panels share the same width, including the activity rail.
    pub width: Option<f32>,
    /// Pointer offset from the edge while the divider is dragged.
    pub drag_offset: Option<Pixels>,
    /// Starting directories whose terminals are hidden in the sidebar.
    pub collapsed: HashSet<String>,
}

impl SidebarState {
    pub fn view(&self) -> SidebarView {
        if self.activity {
            SidebarView::Activity
        } else if self.tree.is_some() {
            SidebarView::Explorer
        } else {
            SidebarView::Workspace
        }
    }
}

pub(crate) enum SidebarRow<'a> {
    /// The workspaces below are on this host.
    Location(&'a HostContext),
    Folder(ProjectRow<'a>),
    Session(&'a Tab),
}

pub(crate) struct ProjectRow<'a> {
    pub index: usize,
    pub root: &'a str,
    pub tabs: &'a [Tab],
    pub collapsed: bool,
}

impl Workspace {
    // Keep render and scroll order aligned after pinning or collapsing a group.
    pub(crate) fn sidebar_rows(
        &self,
        include_collapsed: bool,
    ) -> impl Iterator<Item = SidebarRow<'_>> {
        // Workspaces of one host are next to each other. One location needs no heading.
        let mut previous = self.project_roots().next().map(root::host);
        let grouped = self
            .project_roots()
            .any(|root| Some(root::host(root)) != previous);
        if grouped {
            previous = None;
        }
        self.project_roots()
            .enumerate()
            .flat_map(move |(index, root)| {
                let host = root::host(root);
                let heading = (previous.as_ref() != Some(&host))
                    .then(|| SidebarRow::Location(self.hosts().of(root)));
                previous = Some(host);
                let tabs = self.project_tabs(root);
                let collapsed = !include_collapsed && self.sidebar_state().collapsed.contains(root);
                let folder = ProjectRow {
                    index,
                    root,
                    tabs,
                    collapsed,
                };
                let visible = if collapsed { &tabs[..0] } else { tabs };
                heading
                    .into_iter()
                    .chain(std::iter::once(SidebarRow::Folder(folder)))
                    .chain(self.pinned_first(visible).map(SidebarRow::Session))
            })
    }

    fn pinned_first<'a>(&'a self, tabs: &'a [Tab]) -> impl Iterator<Item = &'a Tab> {
        let pinned = move |tab: &&Tab| self.tabs().is_pinned(tab.id);
        tabs.iter()
            .filter(pinned)
            .chain(tabs.iter().filter(move |t| !pinned(t)))
    }

    pub(crate) fn ordered_sessions(&self) -> impl Iterator<Item = usize> {
        let tabs = self
            .project_root()
            .map_or(&[][..], |root| self.project_tabs(root));
        self.pinned_first(tabs).map(|tab| tab.id)
    }

    pub(crate) fn reveal_tab(&self, id: usize) {
        if let Some(index) = self.sidebar_rows(false).position(|item| match item {
            SidebarRow::Location(_) => false,
            SidebarRow::Session(t) => t.id == id,
            SidebarRow::Folder(folder) => {
                folder.collapsed && folder.tabs.iter().any(|t| t.id == id)
            }
        }) {
            self.scroll().scroll_to_item(index);
        }
    }
}
