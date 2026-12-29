pub(crate) use super::rules::State;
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
    hooks: true,
};

// A Stop hook can keep Claude working. Look for the live shortcut below the
// input, not a quoted instruction in the assistant's answer above the prompt.
pub(super) fn claude_continuing(grid: &Grid<Cell>) -> bool {
    scan(grid, grid.screen_lines(), PROMPT_DEPTH, |text, _, _| {
        if text.starts_with('❯') {
            return Some(Status::Idle);
        }
        (text == "esc to interrupt" || text.contains("· esc to interrupt"))
            .then_some(Status::Running)
    }) == Some(Status::Running)
}

/// Whether an approval dialog replaced the input prompt. Its first option is always Yes. A
/// numbered draft in the prompt has a horizontal rule directly above it.
pub(super) fn claude_dialog(grid: &Grid<Cell>) -> bool {
    let (mut option, mut yes) = (false, false);
    let rows = grid.screen_lines();
    let found = scan(grid, rows, rows, |text, _, _| {
        if yes || (option && text.starts_with('─')) {
            return Some(if text.starts_with('─') {
                Status::Idle
            } else {
                Status::Waiting
            });
        }
        let selected = text.strip_prefix('❯').map(str::trim_start);
        let line = selected.unwrap_or(text);
        option |= selected.is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()));
        yes = option && line.starts_with("1. yes");
        let other = selected.is_some() && !option || line.starts_with("1.") && !yes;
        other.then_some(Status::Idle)
    });
    // The question can lie above a short pane.
    found.map_or(yes, |status| status == Status::Waiting)
}

#[test]
fn only_an_approval_dialog_waits() {
    use alacritty_terminal::index::{Column, Line};
    for (lines, expected) in [
        (&["Do you want to proceed?", "❯ 1. Yes", "2. No"][..], true),
        (
            &["Make this edit?", "1. Yes", "2. Yes, all", "❯ 3. No"],
            true,
        ),
        (&["❯ 1. Yes", "2. No"], true),
        (
            &["1. Yes", "Select model", "❯ 1. Default", "2. Opus"],
            false,
        ),
        (
            &["1. Yes", "────", "❯ 1. yes please", "2. no", "────"],
            false,
        ),
        (&["1. Yes", "────", "❯ 2. draft", "────"], false),
        (&["1. Yes", "────", "❯ ", "────"], false),
    ] {
        let mut grid: Grid<Cell> = Grid::new(lines.len(), 40, 0);
        for (row, line) in lines.iter().enumerate() {
            for (column, c) in line.chars().enumerate() {
                grid[Line(row as i32)][Column(column)].c = c;
            }
        }
        assert_eq!(claude_dialog(&grid), expected, "{lines:?}");
    }
}
