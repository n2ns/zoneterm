//! Where per-user application data lives.
use std::path::PathBuf;

/// `~/Library/Application Support`.
pub fn config_root() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join("Library/Application Support"))
}

/// The OpenSSH client that comes with the system.
pub fn ssh() -> PathBuf {
    "/usr/bin/ssh".into()
}

/// Where the user's SSH key agent listens.
pub fn ssh_agent() -> Option<PathBuf> {
    std::env::var_os("SSH_AUTH_SOCK").map(PathBuf::from)
}
