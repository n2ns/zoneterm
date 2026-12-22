//! Visual surfaces shared by modal dialogs. Actions live in the workspace.

mod about;
mod close;
mod handoff;
mod ssh;

use super::*;

fn backdrop() -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x06080e85))
}

fn panel(ink: Ink, border: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(12.))
        .shadow_lg()
        .border_1()
        .border_color(ink.rgb(border))
        .bg(ink.rgb(PANEL))
}
