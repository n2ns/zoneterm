//! macOS implementations.
use std::process::{Child, Command};

pub(crate) mod clipboard;
pub mod locale;
pub mod paths;

/// Start a program that keeps running after this process ends.
pub fn start_independent(command: &mut Command) -> std::io::Result<Child> {
    command.spawn()
}
