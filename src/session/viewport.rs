//! Recover the reading position when a TUI clears and replays scrollback on resize.
use super::{Proxy, Session};
use alacritty_terminal::{
    Term,
    grid::{Dimensions, Grid, Scroll},
    index::Line,
    term::{TermMode, cell::Cell},
};
use std::time::{Duration, Instant};

pub(super) struct Anchor {
    since: Instant,
    row: usize,
    text: Vec<char>,
    from_start: usize,
    scanned: Option<usize>,
}

fn content(row: &[Cell]) -> impl Iterator<Item = char> + '_ {
    row.iter().map(|cell| cell.c).filter(|c| !c.is_whitespace())
}

impl Anchor {
    fn capture(grid: &Grid<Cell>) -> Option<Self> {
        let offset = grid.display_offset();
        // The first historical line can be blank with the identifying text
        // already on the live screen, especially after a one-line scroll.
        for row in 0..grid.screen_lines().min(6) {
            let cells = &grid[Line(row as i32 - offset as i32)][..];
            let text: Vec<_> = content(cells).take(16).collect();
            if text.len() >= 5 {
                return Some(Self {
                    since: Instant::now(),
                    row,
                    text,
                    from_start: grid.history_size() - offset,
                    scanned: None,
                });
            }
        }
        None
    }

    fn find(&mut self, grid: &Grid<Cell>) -> Option<usize> {
        let history = grid.history_size();
        if self.scanned == Some(history) || self.row >= grid.screen_lines() {
            return None;
        }
        self.scanned = Some(history);
        // Prefer the nearest occurrence when multiple blocks start alike.
        let expected = history.saturating_sub(self.from_start).max(1);
        let matches = |i: usize| {
            let cells = &grid[Line(self.row as i32 - i as i32)][..];
            content(cells)
                .take(self.text.len())
                .eq(self.text.iter().copied())
        };
        for distance in 0..history {
            if distance < expected && matches(expected - distance) {
                return Some(expected - distance);
            }
            if distance != 0 && expected + distance <= history && matches(expected + distance) {
                return Some(expected + distance);
            }
        }
        None
    }
}

impl Session {
    pub(super) fn remember_viewport(&self, term: &Term<Proxy>) {
        if term.grid().display_offset() > 0 && !term.mode().contains(TermMode::ALT_SCREEN) {
            self.anchor.replace(Anchor::capture(term.grid()));
        }
    }

    /// Called under the existing paint lock. A normal reflow preserves a nonzero
    /// offset and never needs a history search. Never suppress an actual erase.
    pub fn restore_viewport(&self, term: &mut Term<Proxy>) -> bool {
        let mut pending = self.anchor.borrow_mut();
        let Some(anchor) = pending.as_mut() else {
            return false;
        };
        if term.mode().contains(TermMode::ALT_SCREEN)
            || anchor.since.elapsed() > Duration::from_millis(480)
        {
            *pending = None;
            return false;
        }
        if term.grid().display_offset() > 0 {
            anchor.scanned = None;
            return false;
        }
        if let Some(offset) = anchor.find(term.grid()) {
            term.scroll_display(Scroll::Delta(offset as i32));
            anchor.scanned = None;
            return false;
        }
        true
    }

    pub fn scroll_display(&self, scroll: Scroll) {
        self.anchor.take();
        self.term.lock().scroll_display(scroll);
    }

    /// Show the lines that are `offset` lines back.
    pub fn scroll_to(&self, offset: usize) {
        self.anchor.take();
        let mut term = self.term.lock();
        let lines = offset as i32 - term.grid().display_offset() as i32;
        term.scroll_display(Scroll::Delta(lines));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::event::WindowSize;
    use alacritty_terminal::vte::ansi::Processor;

    #[test]
    fn one_line_scroll_can_anchor_below_a_blank_row() {
        let size = WindowSize {
            num_lines: 4,
            num_cols: 30,
            cell_width: 8,
            cell_height: 16,
        };
        let (session, _rx) = Session::pending(size);
        let mut parser: Processor = Processor::new();
        let rows = b"start\r\n\r\nrow 002\r\nrow 003\r\nrow 004\r\n";
        parser.advance(&mut *session.term.lock(), rows);
        session.scroll(1);
        session.resize(WindowSize {
            num_cols: 26,
            ..size
        });
        let mut term = session.term.lock();
        parser.advance(&mut *term, b"\x1b[2J\x1b[3J\x1b[H");
        parser.advance(&mut *term, rows);
        assert!(!session.restore_viewport(&mut term));
        assert_eq!(term.grid().display_offset(), 1);
    }

    #[test]
    fn resize_replay_tracks_text_but_explicit_navigation_wins() {
        let size = WindowSize {
            num_lines: 4,
            num_cols: 30,
            cell_width: 8,
            cell_height: 16,
        };
        let (session, _rx) = Session::pending(size);
        let mut parser: Processor = Processor::new();
        let rows = b"row 000\r\nrow 001\r\nrow 002\r\nrow 003\r\nrow 004\r\nrow 005\r\nrow 006\r\n";
        parser.advance(&mut *session.term.lock(), rows);
        session.scroll_display(Scroll::Delta(3));
        session.resize(WindowSize {
            num_cols: 24,
            ..size
        });
        {
            let mut term = session.term.lock();
            parser.advance(&mut *term, b"\x1b[2J\x1b[3J\x1b[H");
            assert_eq!(term.history_size(), 0);
            assert!(session.restore_viewport(&mut term));
            parser.advance(&mut *term, rows);
            parser.advance(&mut *term, b"row 007\r\n");
            assert!(!session.restore_viewport(&mut term));
            assert_eq!(term.grid().display_offset(), 4);
        }
        session.scroll_display(Scroll::Bottom);
        assert!(!session.restore_viewport(&mut session.term.lock()));
        assert_eq!(session.term.lock().grid().display_offset(), 0);
        session.scroll_display(Scroll::Top);
        session.resize(size);
        session.input(b"x".to_vec());
        assert!(!session.restore_viewport(&mut session.term.lock()));
        assert_eq!(session.term.lock().grid().display_offset(), 0);
    }
}
