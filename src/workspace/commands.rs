//! Shortcut and menu commands.

use super::*;
use super::{LaunchTarget, Menu};
use crate::Status;
use crate::panes::Arrangement;
use alacritty_terminal::grid::Scroll;

impl Workspace {
    pub(crate) fn next_pending(&self) -> Option<usize> {
        crate::tabs::activity::next_task(&self.tabs, self.active(), Status::Waiting)
    }

    pub(crate) fn next_completed(&self) -> Option<usize> {
        crate::tabs::activity::next_task(&self.tabs, self.active(), Status::Done)
    }

    // Menus and shortcuts share one handler for consistent
    // close confirmation, directory inheritance and focus.
    pub(crate) fn run_shortcut(
        &mut self,
        action: Action,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Every other command takes the input away from the rename field.
        if action != Action::Paste {
            self.save_edit(cx);
        }
        if self.overlays.preview.is_some() {
            match action {
                Action::Close => return self.close_preview(win, cx),
                Action::Paste
                | Action::Rename
                | Action::Find
                | Action::Handoff
                | Action::PageUp
                | Action::PageDown => return,
                _ => {}
            }
        }
        match action {
            // There is no folder to start in.
            Action::New if self.project_root().is_none() => self.choose_terminal_folder(win, cx),
            Action::New => {
                let anchor = self.current().map_or_else(
                    || {
                        gpui::point(
                            win.viewport_size().width / 2.,
                            win.viewport_size().height / 2.,
                        )
                    },
                    |tab| tab.view.bounds.top_right(),
                );
                self.new_terminal(
                    LaunchTarget::Current(self.directory().to_owned()),
                    gpui::Bounds::new(anchor, Default::default()),
                    win,
                    cx,
                )
            }
            Action::Open => self.choose_folder(win, cx),
            Action::Connect => self.choose_host(win, cx),
            Action::Search => self.open_search(win, cx),
            Action::Find => self.open_find(win, cx),
            Action::Next | Action::Previous => self.cycle_terminal(action == Action::Next, win, cx),
            Action::ToggleSidebar => self.toggle_sidebar(win, cx),
            Action::Terminals => {
                if !self.tabs.is_empty() {
                    self.toggle_menu(Menu::Terminals, win, cx);
                }
            }
            Action::Rename => self.begin_edit(cx),
            Action::Close => {
                if let Some(id) = self.active() {
                    self.close(id, cx);
                }
            }
            Action::Settings => self.open_settings(win, cx),
            Action::Fullscreen => self.toggle_fullscreen(win, cx),
            Action::Paste => self.paste_clipboard(cx),
            // The output stays readable after the shell exits.
            Action::PageUp | Action::PageDown => {
                if let Some(tab) = self.current() {
                    let page = if action == Action::PageUp {
                        Scroll::PageUp
                    } else {
                        Scroll::PageDown
                    };
                    tab.session.scroll_display(page);
                    cx.notify();
                }
            }
            Action::Split => {
                if let Some(id) = self.active() {
                    self.split_current(id, win, cx);
                }
            }
            Action::Collapse => {
                if let Some(id) = self.active()
                    && self.projects.panes().len() > 1
                {
                    self.collapse(id, win, cx);
                }
            }
            Action::Columns => self.arrange(Arrangement::Columns, win, cx),
            Action::Rows => self.arrange(Arrangement::Rows, win, cx),
            Action::Grid => self.arrange(Arrangement::Grid, win, cx),
            Action::History => self.open_history(win, cx),
            Action::NextPending | Action::NextCompleted => {
                let target = if action == Action::NextPending {
                    self.next_pending()
                } else {
                    self.next_completed()
                };
                if let Some(id) = target {
                    self.switch_from_menu(id, win, cx);
                }
            }
            Action::Handoff => self.open_handoff(win, cx),
            Action::ZoomIn => self.zoom_terminal(1, cx),
            Action::ZoomOut => self.zoom_terminal(-1, cx),
            Action::Workspace1 => self.switch_project_index(0, cx),
            Action::Workspace2 => self.switch_project_index(1, cx),
            Action::Workspace3 => self.switch_project_index(2, cx),
            Action::Workspace4 => self.switch_project_index(3, cx),
            Action::Workspace5 => self.switch_project_index(4, cx),
            Action::Workspace6 => self.switch_project_index(5, cx),
            Action::Workspace7 => self.switch_project_index(6, cx),
            Action::Workspace8 => self.switch_project_index(7, cx),
            Action::Workspace9 => self.switch_project_index(8, cx),
        }
    }
}
