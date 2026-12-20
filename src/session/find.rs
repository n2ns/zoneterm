//! Search logical lines outside the grid lock, retaining terminal cell coordinates.
use super::{Ordering, Proxy, Session, SessionIdentity};
use alacritty_terminal::{
    Term,
    grid::{Dimensions, Row, Scroll},
    index::{Column, Line, Point},
    term::{
        TermMode,
        cell::{Cell, Flags, LineLength},
        search::Match,
    },
};
use regex::RegexBuilder;
use std::collections::VecDeque;
use std::sync::atomic::AtomicU64;

// Bound highlights for broad patterns even in a full scrollback buffer.
const LIMIT: usize = 50_000;

#[derive(Default)]
pub struct Results {
    /// The output revision the scan started from.
    pub revision: u64,
    /// Rows dropped from history before the scan. Hit row zero follows them.
    pub base: u64,
    pub frame: Frame,
    pub matches: Vec<Match>,
    /// The cell text under each hit when it was found.
    pub texts: Vec<Box<str>>,
    pub truncated: bool,
    pub invalid: bool,
}

#[derive(Default)]
struct LogicalLine {
    text: String,
    // One u32 per UTF-8 byte. Repeated positions include combining marks.
    // Terminal dimensions are u16 and scrollback is capped at 10,000 rows.
    cells: Vec<u32>,
}

impl LogicalLine {
    fn append(&mut self, line: Line, row: &Row<Cell>) -> bool {
        for (col, cell) in row[..row.line_length()].iter().enumerate() {
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            self.text.push(cell.c);
            self.text.extend(cell.zerowidth().unwrap_or_default());
            let wide = cell.flags.contains(Flags::WIDE_CHAR) as u32;
            let offset = (line.0 as usize * row.len() + col) as u32;
            self.cells.resize(self.text.len(), offset * 2 + wide);
        }
        !row[Column(row.len() - 1)].flags.contains(Flags::WRAPLINE)
    }

    fn span(&self, hit: regex::Match<'_>, columns: usize) -> Match {
        let cell = |packed: u32| {
            let offset = (packed / 2) as usize;
            Point::new(Line((offset / columns) as i32), Column(offset % columns))
        };
        let last = self.cells[hit.end() - 1];
        let mut end = cell(last);
        end.column.0 += (last & 1) as usize;
        cell(self.cells[hit.start()])..=end
    }

    /// The text of the cells a hit touches, including a whole cell it only enters.
    fn cell_text(&self, hit: regex::Match<'_>) -> Box<str> {
        let (first, last) = (self.cells[hit.start()], self.cells[hit.end() - 1]);
        let mut start = hit.start();
        while start > 0 && self.cells[start - 1] == first {
            start -= 1;
        }
        let mut end = hit.end();
        while end < self.cells.len() && self.cells[end] == last {
            end += 1;
        }
        self.text[start..end].into()
    }
}

/// Find coordinates stay valid while the frame is unchanged. Output only appends
/// rows or drops the oldest ones, which `base` accounts for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    layout: u64,
    alternate: bool,
}

impl Frame {
    fn of(term: &Term<Proxy>, layout: &AtomicU64) -> Self {
        Self {
            layout: layout.load(Ordering::Relaxed),
            alternate: term.mode().contains(TermMode::ALT_SCREEN),
        }
    }
}

/// The row of a hit counted from the oldest retained row, or None once dropped.
fn row(line: Line, base: u64, dropped: u64) -> Option<i32> {
    i32::try_from((line.0 as i64 + base as i64).checked_sub(dropped as i64)?)
        .ok()
        .filter(|row| *row >= 0)
}

impl SessionIdentity {
    #[cfg(test)]
    fn find(&self, query: &str, regex: bool, case_sensitive: bool) -> Results {
        self.scan(query, regex, case_sensitive, || false).unwrap()
    }

    pub fn scan(
        &self,
        query: &str,
        regex: bool,
        case_sensitive: bool,
        cancelled: impl Fn() -> bool,
    ) -> Option<Results> {
        let pattern = if regex {
            query.to_owned()
        } else {
            regex::escape(query)
        };
        let Ok(pattern) = RegexBuilder::new(&pattern)
            .case_insensitive(!case_sensitive)
            .build()
        else {
            return Some(Results {
                invalid: true,
                ..Default::default()
            });
        };
        let term = self.0.upgrade()?;
        let (columns, end, base, frame, revision) = {
            let grid = term.lock();
            let base = grid.grid().dropped();
            (
                grid.columns(),
                base + grid.total_lines() as u64,
                base,
                Frame::of(&grid, &self.2),
                self.1.load(Ordering::Relaxed),
            )
        };
        // Rows are numbered from `base`. Output during the scan appends rows after
        // `end` or drops old ones, so only a frame change discards the scan.
        let mut next = base;
        let mut matches = VecDeque::new();
        let mut texts = VecDeque::new();
        let mut truncated = false;
        const BATCH: usize = 32;
        let mut lines: [LogicalLine; BATCH] = std::array::from_fn(|_| LogicalLine::default());
        while next < end {
            let mut count = 0;
            {
                let grid = term.lock();
                if cancelled() || Frame::of(&grid, &self.2) != frame {
                    return None;
                }
                let dropped = grid.grid().dropped();
                if next < dropped {
                    // The rows of a carried logical line may be gone as well. Rows past
                    // `end` are newer than the scan.
                    next = dropped.min(end);
                    lines[0].text.clear();
                    lines[0].cells.clear();
                }
                for _ in 0..BATCH {
                    if next == end {
                        break;
                    }
                    let y = (next - dropped) as i32 - grid.history_size() as i32;
                    let row = &grid.grid()[Line(y)];
                    let line = Line((next - base) as i32);
                    next += 1;
                    if lines[count].append(line, row) || next == end {
                        count += 1;
                    }
                }
            }
            for line in &mut lines[..count] {
                for hit in pattern.find_iter(&line.text).filter(|m| !m.is_empty()) {
                    if matches.len() == LIMIT {
                        matches.pop_front();
                        texts.pop_front();
                        truncated = true;
                    }
                    if cancelled() {
                        return None;
                    }
                    matches.push_back(line.span(hit, columns));
                    texts.push_back(line.cell_text(hit));
                }
                line.text.clear();
                line.cells.clear();
            }
            // Carry a soft-wrapped logical line into the next batch.
            if count < BATCH {
                lines.swap(0, count);
            }
        }
        (!cancelled()).then(|| Results {
            revision,
            base,
            frame,
            matches: matches.into(),
            texts: texts.into(),
            truncated,
            invalid: false,
        })
    }
}

/// Hits of one scan, with what `scan` recorded about them.
#[derive(Clone, Copy)]
pub struct Hits<'a> {
    pub matches: &'a [Match],
    pub texts: &'a [Box<str>],
    pub base: u64,
    pub frame: Frame,
}

impl Hits<'_> {
    /// The current rows of hit `i` while its cells still hold the text it matched.
    /// In-place redraws and rows moved inside a scroll region fail this check.
    fn live(&self, term: &Term<Proxy>, i: usize) -> Option<(i32, i32)> {
        let (hit, dropped) = (&self.matches[i], term.grid().dropped());
        let start = row(hit.start().line, self.base, dropped)?;
        let end = row(hit.end().line, self.base, dropped)?;
        let (history, columns) = (term.history_size() as i32, term.columns());
        if end >= history + term.screen_lines() as i32 {
            return None;
        }
        let mut text = String::new();
        for y in start..=end {
            let line = &term.grid()[Line(y - history)];
            let from = if y == start { hit.start().column.0 } else { 0 };
            let to = if y == end {
                hit.end().column.0
            } else {
                columns - 1
            };
            for cell in &line[Column(from)..Column(to.min(columns - 1) + 1)] {
                if !cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    text.push(cell.c);
                    text.extend(cell.zerowidth().unwrap_or_default());
                }
            }
        }
        (text == *self.texts[i]).then_some((start, end))
    }
}

impl Session {
    pub fn grid_revision(&self) -> u64 {
        self.proxy.revision.load(Ordering::Relaxed)
    }

    pub fn find_frame(&self) -> Frame {
        Frame::of(&self.term.lock(), &self.proxy.layout)
    }

    #[cfg(test)]
    fn visible_hits(&self, hits: Hits<'_>) -> Vec<usize> {
        self.visible_in(&self.term.lock(), hits)
    }

    /// Indices of the hits on screen in `grid` that still hold their text.
    pub fn visible_in(&self, grid: &Term<Proxy>, hits: Hits<'_>) -> Vec<usize> {
        if Frame::of(grid, &self.proxy.layout) != hits.frame {
            return Vec::new();
        }
        let shift = (grid.grid().dropped() as i64 - hits.base as i64) as i32;
        let first = (grid.history_size() - grid.grid().display_offset()) as i32 + shift;
        let last = first + grid.screen_lines() as i32 - 1;
        let start = hits.matches.partition_point(|m| m.end().line.0 < first);
        (start..hits.matches.len())
            .take_while(|&i| hits.matches[i].start().line.0 <= last)
            .filter(|&i| hits.live(grid, i).is_some())
            .collect()
    }

    /// The nearest hit after or before `from` that still holds its text.
    pub fn next_hit(&self, hits: Hits<'_>, from: usize, forward: bool) -> Option<usize> {
        let grid = self.term.lock();
        let count = hits.matches.len();
        if count == 0 || Frame::of(&grid, &self.proxy.layout) != hits.frame {
            return None;
        }
        (1..=count)
            .map(|step| {
                if forward {
                    (from + step) % count
                } else {
                    (from + count - step % count) % count
                }
            })
            .find(|&i| hits.live(&grid, i).is_some())
    }

    pub fn reveal_match(&self, hits: Hits<'_>, i: usize) {
        let mut grid = self.term.lock();
        if Frame::of(&grid, &self.proxy.layout) != hits.frame {
            return;
        }
        let Some((start, end)) = hits.live(&grid, i) else {
            return;
        };
        let first = (grid.history_size() - grid.grid().display_offset()) as i32;
        let lines = grid.screen_lines() as i32;
        if start < first || end >= first + lines {
            self.anchor.take();
            grid.scroll_display(Scroll::Delta(first + lines / 2 - start));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::{
        event::{Event, EventListener, WindowSize},
        vte::ansi::Processor,
    };

    fn hits(r: &Results) -> Hits<'_> {
        Hits {
            matches: &r.matches,
            texts: &r.texts,
            base: r.base,
            frame: r.frame,
        }
    }

    fn terminal(text: &str) -> Session {
        let (s, _) = Session::pending(WindowSize {
            num_cols: 8,
            num_lines: 3,
            cell_width: 8,
            cell_height: 16,
        });
        let mut p: Processor = Processor::new();
        p.advance(&mut *s.term.lock(), text.as_bytes());
        s
    }

    #[test]
    fn wrapped_history_tracks_wide_and_combining_cells_across_batches() {
        let s = terminal(&format!(
            "{}abcde中xy中e\u{301}\r\nend\r\n",
            "\r\n".repeat(31)
        ));
        let results = s.identity().find("中xy中", false, false);
        assert_eq!(results.matches.len(), 1);
        let hit = &results.matches[0];
        assert_eq!(hit.start().column.0, 5);
        assert_eq!(hit.end().column.0, 2);
        assert_eq!(hit.end().line.0, hit.start().line.0 + 1);
        assert_eq!(hit.start().line.0, 31);
        s.reveal_match(hits(&results), 0);
        assert!(s.grid_lock().grid().display_offset() > 0);
        assert_eq!(s.visible_hits(hits(&results)), vec![0]);
        let accent = s.identity().find("\u{301}", false, false);
        assert_eq!(accent.matches[0].start().column.0, 3);
        assert_eq!(&*accent.texts[0], "e\u{301}");
        assert_eq!(s.next_hit(hits(&accent), 0, true), Some(0));
    }

    #[test]
    fn growing_history_keeps_the_same_hit_under_the_highlight() {
        let s = terminal("start\r\nnext");
        let first = s.identity().find("start", false, false);
        let mut p: Processor = Processor::new();
        p.advance(&mut *s.term.lock(), b"\r\n1\r\n2\r\n3");
        assert_eq!(
            s.identity().find("start", false, false).matches[0],
            first.matches[0]
        );
        s.reveal_match(hits(&first), 0);
        let grid = s.grid_lock();
        assert_eq!(grid.grid().display_offset(), grid.history_size());
    }

    #[test]
    fn dropped_history_shifts_old_hits_and_only_frame_changes_invalidate_them() {
        let s = terminal("start\r\nsecond\r\nthird\r\nfourth");
        s.grid_lock().grid_mut().update_history(1);
        let id = s.identity();
        let start = id.find("start", false, false);
        let third = id.find("third", false, false);
        assert_eq!((start.matches.len(), third.matches.len()), (1, 1));
        let frame = s.find_frame();
        let mut p: Processor = Processor::new();
        p.advance(&mut *s.term.lock(), b"\r\nfifth");
        s.proxy.send_event(Event::Wakeup);
        assert_eq!(s.grid_lock().history_size(), 1);
        // Output drops "start" but leaves the frame and the position of "third" intact.
        assert_eq!(s.find_frame(), frame);
        assert!(id.find("start", false, false).matches.is_empty());
        let moved = id.find("third", false, false);
        let line = |r: &Results| r.matches[0].start().line.0 as i64 + r.base as i64;
        assert_eq!(line(&moved), line(&third));
        assert_eq!(
            row(start.matches[0].start().line, start.base, moved.base),
            None
        );
        s.reveal_match(hits(&start), 0);
        assert_eq!(s.grid_lock().grid().display_offset(), 0);
        p.advance(&mut *s.term.lock(), b"\x1b[?1049h");
        assert_ne!(s.find_frame(), frame);
        p.advance(&mut *s.term.lock(), b"\x1b[?1049l");
        assert_eq!(s.find_frame(), frame);
        s.resize(WindowSize {
            num_cols: 9,
            num_lines: 3,
            cell_width: 8,
            cell_height: 16,
        });
        assert_ne!(s.find_frame(), frame);
    }

    #[test]
    fn output_during_a_scan_is_kept_but_reflow_or_cancel_discards_it() {
        let s = terminal(&"abc\r\n".repeat(65));
        let id = s.identity();
        let checks = std::cell::Cell::new(0);
        let wrote = std::cell::Cell::new(false);
        let results = id
            .scan("abc", false, false, || {
                checks.set(checks.get() + 1);
                // Hit checks run outside the grid lock.
                if checks.get() >= 34
                    && !wrote.get()
                    && let Some(mut term) = s.term.try_lock_unfair()
                {
                    wrote.set(true);
                    let mut p: Processor = Processor::new();
                    p.advance(&mut *term, "abc\r\n".repeat(3).as_bytes());
                    drop(term);
                    s.proxy.send_event(Event::Wakeup);
                }
                false
            })
            .unwrap();
        assert!(wrote.get());
        // The rows the scan started from keep their hits, and the cursor row among them has
        // the first new line. The rows after it wait for a rescan.
        assert_eq!(results.matches.len(), 66);
        assert_ne!(results.revision, s.grid_revision());
        assert_eq!(s.identity().find("abc", false, false).matches.len(), 68);
        checks.set(0);
        assert!(
            id.scan("abc", false, false, || {
                checks.set(checks.get() + 1);
                if checks.get() == 34 {
                    s.proxy.layout.fetch_add(1, Ordering::Relaxed);
                }
                false
            })
            .is_none()
        );
        assert!(id.scan("abc", false, false, || true).is_none());
    }

    #[test]
    fn history_cleared_past_the_scan_end_stops_the_scan() {
        let s = terminal(&"abc\r\n".repeat(65));
        let id = s.identity();
        let done = std::cell::Cell::new(false);
        let results = id
            .scan("abc", false, false, || {
                // Hit checks run outside the grid lock.
                if !done.get()
                    && let Some(mut term) = s.term.try_lock_unfair()
                {
                    done.set(true);
                    let mut p: Processor = Processor::new();
                    p.advance(&mut *term, b"\x1b[3J");
                    p.advance(&mut *term, "\r\n".repeat(10).as_bytes());
                    p.advance(&mut *term, b"\x1b[3J");
                }
                false
            })
            .unwrap();
        assert!(done.get());
        assert!(results.matches.len() <= 32);
    }

    #[test]
    fn hits_whose_cells_changed_are_neither_drawn_nor_selected() {
        // Rows 1-2 scroll; row 3 stays, like an input box below a scroll region.
        let s = terminal("\x1b[1;2r\x1b[3;1Hfixed\x1b[2;1Hx");
        let old = s.identity().find("fixed", false, false);
        assert_eq!(s.visible_hits(hits(&old)), vec![0]);
        let mut p: Processor = Processor::new();
        p.advance(&mut *s.term.lock(), b"\r\nnew");
        // The fixed row did not enter history, so its old row now holds other text.
        assert_eq!(s.find_frame(), old.frame);
        assert!(s.visible_hits(hits(&old)).is_empty());
        assert_eq!(s.next_hit(hits(&old), 0, true), None);
        let new = s.identity().find("fixed", false, false);
        assert_eq!(s.visible_hits(hits(&new)), vec![0]);
        // An in-place redraw of the same row.
        p.advance(&mut *s.term.lock(), b"\x1b[3;1Hfixes");
        assert!(s.visible_hits(hits(&new)).is_empty());
    }

    #[test]
    fn hits_are_checked_against_the_grid_the_frame_shows() {
        let s = terminal("a\r\nb\r\nhit");
        let found = s.identity().find("hit", false, false);
        let line = found.matches[0].start().line.0;
        let mut p: Processor = Processor::new();
        for (output, shown) in [(b"".as_slice(), true), (b"\r\nx\r\ny\r\nz", false)] {
            p.advance(&mut *s.term.lock(), output);
            // The painter reads the frame and checks hits under one lock.
            let grid = s.term.lock();
            let first = (grid.history_size() - grid.grid().display_offset()) as i32;
            let on_screen = line >= first && line < first + 3;
            let visible = s.visible_in(&grid, hits(&found));
            assert_eq!((on_screen, visible == [0]), (shown, shown));
        }
    }

    #[test]
    fn literal_regex_case_and_invalid_queries() {
        let s = terminal("a.b\r\nA.B\r\na-b");
        let id = s.identity();
        assert_eq!(id.find("a.b", false, false).matches.len(), 2);
        assert_eq!(id.find("a.b", false, true).matches.len(), 1);
        assert_eq!(id.find("a.b", true, false).matches.len(), 3);
        assert!(id.find("bA", false, false).matches.is_empty());
        assert!(id.find("[", true, false).invalid);
        assert!(id.find("^", true, false).matches.is_empty());
    }
}
