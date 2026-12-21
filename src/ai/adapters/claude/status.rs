use crate::Status;
use crate::ai::status::{Clear, PROMPT_DEPTH, StatusSpec, Turn, scan};
pub(crate) use crate::ai::status::{
    NoOwner as Owner, common_footer as footer, default_display_title as display_title,
    no_native_status as native_status,
};
use alacritty_terminal::{
    grid::{Dimensions, Grid},
    term::cell::Cell,
};

pub(crate) const STATUS: StatusSpec = StatusSpec {
    source: crate::ai::status::Source::Extension,
    title_events: false,
    turn: Turn::IdleCompletes,
    clear: Clear::Reset,
    ids: crate::ai::status::Ids::Turn,
    submit: crate::ai::status::Submit::Event,
};

// A Stop hook can keep Claude working. Look for the live shortcut below the
// input, not a quoted instruction in the assistant's answer above the prompt.
pub(crate) fn claude_continuing(grid: &Grid<Cell>) -> bool {
    scan(grid, grid.screen_lines(), PROMPT_DEPTH, |text, _, _| {
        if text.starts_with('❯') {
            return Some(Status::Idle);
        }
        (text == "esc to interrupt" || text.contains("· esc to interrupt"))
            .then_some(Status::Running)
    }) == Some(Status::Running)
}
