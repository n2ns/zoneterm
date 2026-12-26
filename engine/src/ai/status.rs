//! The foreground adapter selects how to interpret native and on-screen signals.
use super::activity::Status;
use alacritty_terminal::{
    grid::{Dimensions, Grid},
    index::Line,
    term::cell::{Cell, Flags, LineLength},
};
use n2n_protocol::reports::Event;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Owner,
    Extension,
    Signed,
}

pub(crate) struct StatusSpec {
    pub source: Source,
    pub title_events: bool,
    pub turn: Turn,
    pub clear: Clear,
    pub ids: Ids,
    /// Hooks report the prompt of a turn and each tool call. One of them can also keep the
    /// client working after it reports that the turn is done.
    pub hooks: bool,
}

/// A report of a client, split into its parts.
pub(crate) struct Report<'a> {
    pub event: Event,
    pub id: &'a str,
    /// A key of the prompt that started the turn.
    pub prompt: &'a str,
    /// An encoded excerpt. It is never a conversation ID or a title.
    pub preview: Option<&'a str>,
}

impl<'a> Report<'a> {
    pub fn new(event: Event, id: &'a str) -> Self {
        Self {
            event,
            id,
            prompt: "",
            preview: None,
        }
    }

    pub fn with_preview(event: Event, data: &'a str) -> Self {
        let (id, preview) = data
            .split_once(';')
            .map_or((data, None), |(id, text)| (id, Some(text)));
        Self {
            preview,
            ..Self::new(event, id)
        }
    }
}

/// What a tool event means for the turn.
pub(crate) enum Step {
    Ignore,
    /// Only the client's own state changed.
    Changed,
    /// The turn goes on as if the client had reported this.
    Report(Event),
    /// Approval is pending, for this question if it is known.
    Asked(Option<Arc<str>>),
}

/// State that only one client needs for its events and its screen. `Activity` owns the turn and
/// the conversation, and asks this where the client's rules differ.
pub(crate) trait Rules {
    /// Split the data of a report. `known` is the verified conversation, also after it ended.
    /// `None` drops the report.
    fn parse<'a>(&self, event: Event, data: &'a str, _known: Option<&str>) -> Option<Report<'a>> {
        Some(match event {
            Event::Done => Report::with_preview(event, data),
            _ => Report::new(event, data),
        })
    }

    /// Follow the turn that a report belongs to. `current` tells whether it can be about the
    /// tracked conversation. False drops the report.
    fn turn(&mut self, _report: &Report, _current: bool) -> bool {
        true
    }

    /// A signed event of the running turn. `native` is the last reported status.
    fn tool(&mut self, _native: Option<Status>, _event: Event, _detail: &str) -> Step {
        Step::Ignore
    }

    /// The same without a signature, which names only the conversation.
    fn unsigned_tool(&mut self, _native: Option<Status>, _event: Event, _id: &str) -> Step {
        Step::Ignore
    }

    /// The reported status changed.
    fn status_changed(&mut self) {}

    /// The status is unknown until the next report.
    fn reset(&mut self) {}

    /// The user interrupted the client.
    fn interrupt(&mut self) {
        self.reset();
    }

    /// Correct the status from the screen. Returns whether the footer tells nothing more.
    fn screen(&mut self, _turn: Shown, _status: &mut Status, _grid: &Grid<Cell>) -> bool {
        false
    }
}

/// What the reports say when the screen is read.
#[derive(Clone, Copy)]
pub(crate) struct Shown {
    pub native: Option<Status>,
    pub submitted: bool,
}

#[derive(Default)]
pub(crate) struct NoRules;

impl Rules for NoRules {}

/// Which events may replace a tracked conversation ID.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ids {
    /// Only a new session or turn: other events may still describe the old one.
    Turn,
    /// Also an idle report of another UUID: each report names the conversation the
    /// client shows, and it rests after switching.
    Current,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Turn {
    ExplicitDone,
    IdleCompletes,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Clear {
    Reset,
    DismissApproval,
}

/// A client's authenticated report of the conversation that it owns.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Owned {
    /// The report comes from another process than the last one.
    pub replaced: bool,
    /// Empty when the client shows no conversation.
    pub id: String,
}

#[derive(Default)]
pub(crate) struct NoOwner;

impl NoOwner {
    pub(crate) fn decode(&mut self, _: &[u8], _: &[u8]) -> Option<Owned> {
        None
    }
}

pub(crate) fn no_native_status(_: &[u8]) -> Option<Event> {
    None
}

pub(crate) fn default_display_title<'a>(title: &'a str, _: &str) -> &'a str {
    title
}

pub(crate) const PROMPT_DEPTH: usize = 10;

pub(crate) fn common_footer(grid: &Grid<Cell>) -> Option<Status> {
    scan(
        grid,
        grid.screen_lines(),
        PROMPT_DEPTH,
        |text, _, prompt| common_line(text, prompt, || false),
    )
}

// Scan a single live grid even when reading scrollback. A prompt is only a
// fallback: a busy or approval indicator above it takes precedence.
pub(crate) fn scan(
    grid: &Grid<Cell>,
    end: usize,
    depth: usize,
    mut read: impl FnMut(&str, usize, &mut bool) -> Option<Status>,
) -> Option<Status> {
    let mut line = String::with_capacity(grid.columns());
    let mut prompt = false;
    for (offset, row) in (end.saturating_sub(depth)..end).rev().enumerate() {
        line.clear();
        let cells = &grid[Line(row as i32)];
        for cell in &cells[..cells.line_length()] {
            if !cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::HIDDEN)
            {
                line.push(cell.c.to_ascii_lowercase());
            }
        }
        let text = line.trim();
        if !text.is_empty()
            && let Some(signal) = read(text, offset, &mut prompt)
        {
            return Some(signal);
        }
    }
    prompt.then_some(Status::Idle)
}

pub(crate) fn common_line(
    text: &str,
    prompt: &mut bool,
    working: impl FnOnce() -> bool,
) -> Option<Status> {
    if text.starts_with(['›', '❯']) {
        *prompt = true;
    } else if text.contains("enter to confirm")
        || text.contains("esc to cancel · tab to amend")
        || text.starts_with("would you like to run the following command")
        || text.starts_with("do you want to proceed?")
        || text.contains("按回车确认")
    {
        return Some(Status::Waiting);
    } else if text.contains("esc to interrupt") || text.contains("esc to abort") || working() {
        return Some(Status::Running);
    } else if text.starts_with("■ ")
        || text.starts_with("api error:")
        || text.starts_with("request failed:")
        || text.starts_with("error:")
    {
        return Some(Status::Failed);
    } else if text.starts_with("─ worked for ") || text.starts_with("✻ worked for ") {
        return Some(Status::Done);
    }
    None
}
