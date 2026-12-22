//! Where per-user application data lives.
use std::path::PathBuf;

/// The roaming application data folder.
pub fn config_root() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

/// The OpenSSH client that comes with the system.
pub fn ssh() -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(root).join(r"System32\OpenSSH\ssh.exe")
}

/// Where the user's SSH key agent listens.
pub fn ssh_agent() -> Option<PathBuf> {
    Some(r"\\.\pipe\openssh-ssh-agent".into())
}
