//! Which host a shell runs on, and the names that saved settings and workspace roots use for it.
use super::{ssh, windows};
use std::borrow::Cow;
use std::fmt;

/// The name of this Mac or Linux system.
pub const LOCAL: &str = if cfg!(target_os = "macos") {
    "macOS"
} else {
    "Linux"
};

/// A place that shells run on. Match on it only in `host/` where the choice is how to reach the
/// host, so that a caller never repeats that choice.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Host {
    /// This Mac or Linux system.
    Local,
    /// Windows itself.
    Windows,
    /// A WSL distribution. Any other name that no variant claims also ends here, and cannot run
    /// a command.
    Wsl(String),
    /// An entry of the user's SSH configuration.
    Ssh(String),
}

/// The window's own host before it is found. Nothing can run on it.
impl Default for Host {
    fn default() -> Self {
        Self::Wsl(String::new())
    }
}

impl Host {
    /// The host that `name` stands for in saved settings, workspace roots and on the command line.
    pub fn from_name(name: &str) -> Self {
        if let Some(alias) = name.strip_prefix(ssh::PREFIX) {
            Self::Ssh(alias.to_owned())
        } else if name == windows::NAME {
            Self::Windows
        } else if cfg!(not(windows)) && name == LOCAL {
            Self::Local
        } else {
            Self::Wsl(name.to_owned())
        }
    }

    /// The name to save. `from_name` reads it back.
    pub fn name(&self) -> Cow<'_, str> {
        match self {
            Self::Local => LOCAL.into(),
            Self::Windows => windows::NAME.into(),
            Self::Wsl(name) => name.into(),
            Self::Ssh(alias) => format!("{}{alias}", ssh::PREFIX).into(),
        }
    }

    /// Whether the window's own host is still to be found, or could not be.
    pub fn is_unknown(&self) -> bool {
        matches!(self, Self::Wsl(name) if name.is_empty())
    }

    pub fn is_ssh(&self) -> bool {
        matches!(self, Self::Ssh(_))
    }

    /// Whether work on the host can start now, without a login.
    pub fn is_reachable(&self) -> bool {
        self.alias().is_none_or(ssh::connected)
    }

    /// The configuration entry of an SSH host.
    pub fn alias(&self) -> Option<&str> {
        match self {
            Self::Ssh(alias) => Some(alias),
            _ => None,
        }
    }
}

impl fmt::Display for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name())
    }
}

#[test]
fn saved_names_are_read_back() {
    let host = Host::from_name;
    assert_eq!(host("ssh:dev"), Host::Ssh("dev".into()));
    assert_eq!(host("windows:local"), Host::Windows);
    assert_eq!(host("Ubuntu_26"), Host::Wsl("Ubuntu_26".into()));
    assert_eq!(host(LOCAL) == Host::Local, cfg!(not(windows)));
    assert!(host("").is_unknown() && Host::default().is_unknown());
    for name in [
        "ssh:dev",
        "ssh:",
        "ssh:::1",
        "windows:local",
        "Ubuntu_26",
        "macOS",
        "Linux",
        "",
    ] {
        assert_eq!(host(name).name(), name);
    }
}
