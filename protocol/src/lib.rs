//! What ZoneTerm and n2n-server share. n2n-server is built for Linux musl and macOS, and ZoneTerm
//! for Windows too, so keep this portable and its dependencies few.
mod name;
pub use name::{APP_ID, APP_NAME};
pub mod files;
pub mod frames;
pub mod ignored;
pub mod reports;
pub mod usage;

/// The user's PATH first, then where AI clients are usually installed.
pub const CLIENT_PATH: &str = "$PATH:$HOME/.local/bin:$HOME/.opencode/bin";
