pub(crate) use crate::ai::status::{
    NoOwner as Owner, default_display_title as display_title, no_native_status as native_status,
};
use crate::ai::{
    activity::Status,
    status::{Clear, PROMPT_DEPTH, StatusSpec, Turn, common_line, scan},
};
use alacritty_terminal::{
    grid::{Dimensions, Grid},
    term::cell::Cell,
};

pub(crate) const STATUS: StatusSpec = StatusSpec {
    source: crate::ai::status::Source::Extension,
    title_events: true,
    turn: Turn::IdleCompletes,
    clear: Clear::Reset,
    ids: crate::ai::status::Ids::Turn,
    submit: crate::ai::status::Submit::Enter,
};

pub(crate) fn footer(grid: &Grid<Cell>) -> Option<Status> {
    scan(
        grid,
        grid.screen_lines(),
        PROMPT_DEPTH,
        |text, _, prompt| {
            *prompt |= text.starts_with("────────");
            common_line(text, prompt, || {
                text.contains(" working")
                    && text.contains(['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'])
            })
        },
    )
}
