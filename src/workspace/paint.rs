//! Painting a terminal grid, which also updates the terminal size and the IME caret.

use super::geometry::TITLE;
use super::*;
use gpui::{Bounds, point, px, size};

impl Workspace {
    /// Paint terminal `id` into `bounds`, resizing its PTY to fit. `active` means it
    /// owns keyboard input, so it shows the caret and IME composition.
    pub(crate) fn paint_terminal(
        &mut self,
        id: usize,
        bounds: Bounds<Pixels>,
        active: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let palette = self.terminal_palette(id);
        let mut refresh = false;
        let find = self.overlays.find.as_ref().filter(|f| f.id == id);
        if let Some(tab) = self.tabs.get_mut(id) {
            tab.view.bounds = bounds;
            if bounds.size.width > px(0.) && bounds.size.height > px(0.) {
                tab.session
                    .resize_grid(grid_size(bounds.size, &self.metrics), !tab.exited);
            }
            let caret = crate::screen::paint(
                (
                    &tab.session,
                    &mut tab.view.frame,
                    find.map(|f| (f.hits(), f.selected)),
                ),
                bounds,
                if active {
                    input::marked_text(&self.text.marked, self.text.marked_selection.end)
                } else {
                    ("", 0)
                },
                active && self.text.edit.is_none(),
                (&self.metrics, palette),
                window,
                cx,
            );
            if active && self.text.edit.is_none() && self.text.caret != caret {
                self.text.caret = caret;
                // Input methods on Linux can show their own window before, or without, telling the
                // application about a composition.
                if cfg!(target_os = "linux") || !self.text.marked.is_empty() {
                    window.invalidate_character_coordinates();
                }
            }
            if let Some(find) = find {
                // Old hits stay highlighted until the rescan while their text is unchanged.
                refresh = find.revision != tab.session.grid_revision();
                tab.view
                    .frame
                    .highlight_matches(bounds, &self.metrics, window);
            }
        }
        if refresh {
            self.refresh_find(id, cx);
        }
        if self.text.edit.is_some() && Some(id) == self.projects.panes().visible().first().copied()
        {
            self.text.caret = Bounds::new(
                point(
                    bounds.left() + px(32.),
                    px(if self.fullscreen() { 13. } else { TITLE + 13. }),
                ),
                size(px(2.), px(22.)),
            );
        }
    }
}
