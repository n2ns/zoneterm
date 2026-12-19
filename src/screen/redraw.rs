use super::{
    Cell, Color, CursorShape, Dimensions, EventListener, Flags, FrameCache, Line, NamedColor,
    Snapshot, Term,
};
use std::time::{Duration, Instant};

// Allow for debounced TUI resizes. Repeated drags must not postpone a real clear forever.
const AFTER_RESIZE: Duration = Duration::from_millis(240);
const MAX_HOLD: Duration = Duration::from_millis(480);

// Some TUIs erase and repaint in separate PTY writes after receiving SIGWINCH.
// Bound both the resize window and the time a single erase may be hidden.
#[derive(Default)]
pub(super) struct ResizeRedraw {
    pub(super) restoring: bool,
    resized: Option<Instant>,
    blank_since: Option<Instant>,
}

impl ResizeRedraw {
    pub(super) fn holding(&self) -> bool {
        self.blank_since.is_some()
    }

    fn update(&mut self, resized: bool, incomplete: impl FnOnce() -> bool) -> bool {
        if resized {
            self.resized = Some(Instant::now());
        }
        let Some(last) = self.resized else {
            return false;
        };
        let now = Instant::now();
        if now.duration_since(last) >= AFTER_RESIZE
            || self
                .blank_since
                .is_some_and(|t| now.duration_since(t) >= MAX_HOLD)
        {
            *self = Self::default();
            return false;
        }
        if incomplete() {
            self.blank_since.get_or_insert(now);
        } else {
            self.blank_since = None;
        }
        self.holding()
    }
}

impl FrameCache {
    pub(super) fn hold_resize_redraw<T: EventListener>(
        &mut self,
        term: &Term<T>,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(old) = self.view.as_ref() else {
            return false;
        };
        let resized = old.columns != snapshot.columns || old.lines != snapshot.lines;
        let was_held = self.redraw.holding();
        let restoring = self.redraw.restoring;
        if !self.redraw.update(resized, || {
            !snapshot.composing
                && snapshot.offset == 0
                && snapshot.selection.is_none()
                && old.selection.is_none()
                && old.alternate == snapshot.alternate
                && (restoring || (old.offset == 0 && incomplete(term, &self.cells)))
        }) {
            return false;
        }
        // Re-layout the previous text within the new pane, never in the PTY.
        snapshot.cursor.shape = CursorShape::Hidden;
        snapshot.position = None;
        self.dirty.clear();
        if !was_held || !snapshot.compatible(old) {
            self.cells.resize_with(snapshot.lines, Vec::new);
            for row in &mut self.cells {
                row.truncate(snapshot.columns);
                if row
                    .last()
                    .is_some_and(|c| c.flags.contains(Flags::WIDE_CHAR))
                {
                    row.pop();
                }
            }
            self.dirty.extend(0..snapshot.lines);
        }
        true
    }
}

// A resize may briefly move the footer and a few trailing rows to the top.
// Compare against the part of the previous frame that still fits the new grid.
// A normal one-line prompt only needs protection against a completely empty frame.
fn incomplete<T: EventListener>(term: &Term<T>, previous: &[Vec<Cell>]) -> bool {
    let Some(last) = previous
        .iter()
        .rposition(|line| line.iter().any(|cell| cell.c != ' '))
    else {
        return false;
    };
    let height = (last + 1).min(term.screen_lines());
    let lower = (height - 1) / 2;
    (lower..term.screen_lines()).rev().all(|row| {
        term.grid()[Line(row as i32)][..]
            .iter()
            .all(|cell| cell.c == ' ' && cell.bg == Color::Named(NamedColor::Background))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::Metrics;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::{Config, test::TermSize};
    use alacritty_terminal::vte::ansi::Processor;

    #[test]
    fn resize_protection_expires_without_additional_output() {
        let mut redraw = ResizeRedraw::default();
        assert!(!redraw.update(false, || panic!("idle screens should not be scanned")));
        assert!(redraw.update(true, || true));
        redraw.resized = Some(Instant::now() - AFTER_RESIZE);
        assert!(!redraw.update(false, || true));
        assert!(!redraw.holding());
    }

    #[test]
    fn partial_footer_redraw_keeps_previous_content_until_the_body_returns() {
        let mut term = Term::new(Config::default(), &TermSize::new(20, 12), VoidListener);
        let mut parser: Processor = Processor::new();
        let mut frame = FrameCache::default();
        let metrics = Metrics::default();
        parser.advance(&mut term, b"body\x1b[12;1Hfooter");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        term.resize(TermSize::new(16, 12));
        parser.advance(&mut term, b"\x1b[2J\x1b[Htail\r\nmore\r\nfooter");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.painted_char(0, 0), Some('b'));
        parser.advance(&mut term, b"\x1b[2J\x1b[Hnew\x1b[12;1Hfooter");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.painted_char(0, 0), Some('n'));
        assert!(!frame.redraw.holding());
    }

    #[test]
    fn resize_erase_waits_for_repaint_but_regular_clear_is_immediate() {
        let mut term = Term::new(Config::default(), &TermSize::new(16, 4), VoidListener);
        let mut parser: Processor = Processor::new();
        let mut frame = FrameCache::default();
        let metrics = Metrics::default();
        let capture = |frame: &mut FrameCache, term: &mut Term<VoidListener>| {
            frame.capture(term, &metrics, metrics.palette, 1., true, false);
        };
        parser.advance(&mut term, b"first");
        capture(&mut frame, &mut term);
        parser.advance(&mut term, b"\x1b[2J");
        capture(&mut frame, &mut term);
        assert_eq!(frame.painted_char(0, 0), Some(' '));

        parser.advance(&mut term, b"\x1b[Hold text\x1b[2;1Hmore\x1b[3;1Hlast");
        capture(&mut frame, &mut term);
        term.resize(TermSize::new(12, 4));
        capture(&mut frame, &mut term);
        parser.advance(&mut term, b"\x1b[H\x1b[2J");
        capture(&mut frame, &mut term);
        assert_eq!(frame.painted_char(0, 0), Some('o'));
        assert!(frame.redraw.holding());
        assert!(frame.link_cells().is_none());
        parser.advance(&mut term, b"last");
        capture(&mut frame, &mut term);
        assert!(frame.redraw.holding());
        assert_eq!(frame.painted_char(0, 0), Some('o'));
        parser.advance(&mut term, b"\x1b[Hnew\x1b[2;1Hnext");
        capture(&mut frame, &mut term);
        assert!(!frame.redraw.holding());
        assert_eq!(frame.painted_char(0, 0), Some('n'));
        assert_eq!(frame.painted_char(2, 0), Some(' '));

        term.resize(TermSize::new(10, 4));
        parser.advance(&mut term, b"\x1b[2J");
        capture(&mut frame, &mut term);
        assert!(frame.redraw.holding());
        frame.redraw.blank_since = Some(Instant::now() - MAX_HOLD);
        term.resize(TermSize::new(11, 4));
        capture(&mut frame, &mut term);
        assert_eq!(frame.painted_char(0, 0), Some(' '));
        assert!(!frame.redraw.holding());
    }
}
