//! Where per-user application data lives.
use std::path::PathBuf;

/// The roaming application data folder.
pub fn config_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}
