//! ZoneTerm's terminal engine: shell hosts, PTY sessions, AI client detection and the pane
//! model. Nothing in this crate depends on GPUI, so it can be tested without a window.

#[macro_use]
pub mod i18n;
pub mod ai;
pub mod cli;
pub mod colors;
pub mod dirs;
pub mod host;
pub mod order;
pub mod panes;
pub mod platform;
pub mod session;

pub use ai::{Agent, SessionId, activity, activity::Status};
pub use n2n_protocol::{APP_ID, APP_NAME, app_id, app_name};
