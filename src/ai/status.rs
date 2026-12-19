//! The foreground adapter selects how to interpret native and on-screen signals.
use super::activity::Status;
use alacritty_terminal::{
    grid::{Dimensions, Grid},
    index::Line,
    term::cell::{Cell, Flags, LineLength},
};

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
    pub submit: Submit,
    pub ids: Ids,
}

/// Which events may replace a tracked conversation ID.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ids {
    /// Only a new session or turn: other events may still describe the old one.
    Turn,
    /// Also an idle report of another UUID: each report names the conversation the
    /// client shows, and it rests after switching.
    Current,
}

/// What starts a turn once native events arrive.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Submit {
    /// Enter starts a turn.
    Enter,
    /// Only the native running event does. Enter may submit nothing or pick a menu item.
    Event,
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

#[derive(Default)]
pub(crate) struct NoOwner;

impl NoOwner {
    pub(crate) fn decode(&mut self, _: &[u8], _: &[u8]) -> Option<(&'static str, String)> {
        None
    }
}

pub(crate) fn no_native_status(_: &[u8]) -> Option<&'static str> {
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
