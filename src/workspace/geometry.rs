//! Where the parts of the window are, which decides the size of the terminals.
use super::Workspace;
use crate::{panes::Area, settings::FontTarget};
use gpui::{Window, px};

/// The height of the title bar.
pub(crate) const TITLE: f32 = 38.;
/// The height of the status bar.
pub(crate) const FOOT: f32 = 22.;
/// The height of the title of a pane.
pub(crate) const HEAD: f32 = 32.;
/// The width of the buttons beside the sidebar, which stay when it is hidden.
pub(crate) const RAIL_WIDTH: f32 = 48.;

/// The least space beside the message over the panes.
const ERROR_MARGIN: f32 = 16.;
/// The room for the button that closes the message.
pub(crate) const ERROR_CLOSE: f32 = 38.;
/// The space beside the text of the message, with the button.
pub(crate) const ERROR_PADDING: f32 = 12. + ERROR_CLOSE;

impl Workspace {
    pub(crate) fn rail_width(&self, width: f32, count: usize) -> f32 {
        if self.fullscreen() {
            0.
        } else if self.sidebar_state().hidden {
            RAIL_WIDTH
        } else {
            self.sidebar_width(width, self.sidebar_state().width, count)
        }
    }

    /// The lines of the message over the panes have this height.
    pub(crate) fn error_line(&self) -> gpui::Pixels {
        self.settings().ui_px(20.)
    }

    /// The size of the message over panes of `width`. One that would cover half of the window
    /// scrolls.
    pub(crate) fn error_size(&self, width: f32, window: &Window) -> gpui::Size<f32> {
        let Some(text) = self.error().clone() else {
            return Default::default();
        };
        let run = gpui::TextRun {
            len: text.len(),
            font: FontTarget::Interface.font(self.settings()),
            color: Default::default(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let size = px(self.settings().ui_size as f32);
        let limit = (width - 2. * ERROR_MARGIN)
            .min(self.settings().ui_extent(640.).into())
            .max(ERROR_PADDING + 1.);
        let wrap = Some(px(limit - ERROR_PADDING));
        let (lines, text_width) = window
            .text_system()
            .shape_text(text.into(), size, &[run], wrap, None)
            .map_or((1, limit), |lines| {
                lines.iter().fold((0, 0.), |(count, width), line| {
                    let line_width = f32::from(line.width());
                    (
                        count + 1 + line.wrap_boundaries().len(),
                        line_width.max(width),
                    )
                })
            });
        let height = 16. + lines as f32 * f32::from(self.error_line());
        gpui::size(
            // A rounded width must not wrap the last word.
            (text_width.ceil() + 1. + ERROR_PADDING).min(limit),
            height.min(f32::from(window.viewport_size().height) / 2.),
        )
    }

    pub(crate) fn pane_area(&self, window: &Window) -> Area {
        let width = f32::from(window.viewport_size().width);
        let sidebar = self.rail_width(width, self.panes().layout().outer_count(self.panes().len()));
        let top = if self.fullscreen() { 0. } else { TITLE };
        Area {
            left: sidebar,
            top,
            width: width - sidebar,
            height: (f32::from(window.viewport_size().height) - top - FOOT).max(0.),
        }
    }

    fn sidebar_extra(&self) -> f32 {
        self.settings()
            .sidebar_size
            .saturating_sub(FontTarget::Sidebar.defaults().1) as f32
    }

    pub(crate) fn expanded_sidebar_width(&self, width: f32) -> f32 {
        self.sidebar_width(
            width,
            self.sidebar_state().width,
            self.panes().layout().outer_count(self.panes().len()),
        )
    }

    pub(crate) fn sidebar_width(&self, width: f32, preferred: Option<f32>, columns: usize) -> f32 {
        let default = if width < 900. {
            184.
        } else if width < 1080. {
            232.
        } else {
            256.
        };
        let extra = self.sidebar_extra() * 6.;
        // Leave room for both compact settings controls and the terminal columns.
        let reserve = (144. * self.panes().layout().shape(columns).0 as f32).max(420.);
        let minimum = 168.;
        let limit = (width - reserve).max(minimum);
        preferred
            .unwrap_or(default + extra)
            .clamp((minimum + extra).min(limit), limit)
    }
}
