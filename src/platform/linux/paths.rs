//! Where per-user application data lives.
use std::path::PathBuf;

/// `$XDG_CONFIG_HOME`, or `~/.config`. The specification ignores a relative path.
pub fn config_root() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".config")))
}

/// The OpenSSH client on `PATH`. Its location depends on the distribution.
pub fn ssh() -> PathBuf {
    "ssh".into()
}

/// Where the user's SSH key agent listens.
pub fn ssh_agent() -> Option<PathBuf> {
    std::env::var_os("SSH_AUTH_SOCK").map(PathBuf::from)
}
