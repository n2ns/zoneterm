pub(crate) use crate::ai::status::{
    NoOwner as Owner, NoRules as State, default_display_title as display_title,
};
use crate::ai::{
    activity::Status,
    status::{Clear, PROMPT_DEPTH, StatusSpec, Turn, common_line, scan},
};
use alacritty_terminal::{
    grid::{Dimensions, Grid},
    index::Line,
    term::cell::{Cell, LineLength},
};
use n2n_protocol::reports::Event;

pub(crate) const STATUS: StatusSpec = StatusSpec {
    source: crate::ai::status::Source::Extension,
    title_events: true,
    turn: Turn::IdleCompletes,
    clear: Clear::DismissApproval,
    // Its status line carries the open conversation, also after /resume.
    ids: crate::ai::status::Ids::Current,
    hooks: false,
};

pub(crate) fn native_status(payload: &[u8]) -> Option<Event> {
    let body = std::str::from_utf8(payload.strip_prefix(b"9;4;")?).ok()?;
    super::osc::progress(body.split(';'))
}

pub(crate) fn footer(grid: &Grid<Cell>) -> Option<Status> {
    // In tall windows, blank lines can follow the shortcut hint.
    let mut end = grid.screen_lines();
    while end > 0 && grid[Line((end - 1) as i32)].line_length().0 == 0 {
        end -= 1;
    }
    let mut trust = false;
    let mut confirm = false;
    // The initial directory trust prompt may appear near the middle of the window.
    scan(grid, end, 32, |text, offset, prompt| {
        if offset == 0 {
            // Match only the left hint. The model name on the right can vary.
            match text.split_once("  ").map_or(text, |(hint, _)| hint) {
                "esc to cancel" => return Some(Status::Running),
                "? for shortcuts" => return Some(Status::Idle),
                _ => {}
            }
        }
        trust |= text.contains("trust");
        confirm |= text.contains("confirm");
        if trust && confirm {
            return Some(Status::Waiting);
        }
        if offset < PROMPT_DEPTH {
            return common_line(text, prompt, || false);
        }
        None
    })
}
