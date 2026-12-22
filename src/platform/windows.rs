//! Windows implementations.
pub(crate) mod clipboard;
pub(crate) mod job;
pub mod locale;
pub mod memory;
pub mod paths;
pub mod watch;

pub use job::start_independent;
