//! Where per-user application data lives.
use std::path::PathBuf;

/// `~/Library/Application Support`.
pub fn config_root() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join("Library/Application Support"))
}
