// Declaration order determines discovery, menu and launch policy order.
super::registry::register! {
    Codex => codex,
    Claude => claude,
    Pi => pi,
    Antigravity => agy,
    OpenCode => opencode,
}

pub(super) use claude::status::{claude_continuing, claude_dialog};
