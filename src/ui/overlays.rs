//! Presentation state for the sidebar and launcher.

use gpui::Pixels;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FullscreenPanel {
    TitleBar,
    Sidebar,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SidebarView {
    Workspace,
    Explorer,
    Activity,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LaunchTarget {
    /// Keep the current workspace, even if the shell has changed directories.
    Current(String),
    /// Use the selected workspace root for both grouping and the shell directory.
    Workspace(String),
    /// Open beside or below this terminal, in its working directory.
    Split { id: usize, down: bool },
    /// Fill the panes missing from this arrangement.
    Arrange(crate::panes::Arrangement),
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
