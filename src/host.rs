//! Where shells run. On Windows every shell runs in a WSL distribution.
mod wsl;

pub use wsl::{Query, command, default_distro as default_host, shell, start_directory};
pub(crate) use wsl::{check_command_size, query};
