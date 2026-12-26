//! The hosts of one window, which the user sees as locations: its own WSL distribution or Mac,
//! Windows itself, and the SSH hosts used before.
use super::*;
use crate::{history::History, root};
use std::ops::{Deref, DerefMut};
use zoneterm_engine::host::{self, ssh, windows};

/// What the window keeps for one host: where new terminals start, and the directories,
/// conversations and clients that the pickers offer.
#[derive(Default)]
pub(crate) struct HostContext {
    pub name: String,
    /// The current directory of the active terminal, used for new terminals. While another
    /// host is current, the directory to start in.
    pub directory: String,
    pub recent: Vec<String>,
    pub pinned: Vec<String>,
    pub(crate) directory_revision: u64,
    pub(super) directory_pending: usize,
    /// AI clients detected on the host.
    pub agents: Vec<Agent>,
    pub(super) clients: clients::Clients,
    pub(crate) history: History,
    /// The rest has been read. For an SSH host this takes a login.
    pub loaded: bool,
    /// The window is logging in to this SSH host.
    pub connecting: bool,
}

impl HostContext {
    /// The recent folders that are not pinned.
    pub fn unpinned(&self) -> impl Iterator<Item = &String> {
        self.recent.iter().filter(|recent| {
            let same = |dir: &String| root::same_folder(&self.name, dir, recent);
            !self.pinned.iter().any(same)
        })
    }

    /// Whether its AI clients are being looked for the first time.
    pub(crate) fn detecting(&self) -> bool {
        self.clients.checking && !self.clients.probed()
    }

    /// Whether terminals can start now. If not, the window logs in to the host first.
    pub(super) fn ready(&self) -> bool {
        self.loaded
            && !self.connecting
            && (ssh::alias(&self.name).is_none() || ssh::connected(&self.name))
    }

    /// The name to show: an SSH host by its alias.
    pub fn label(&self) -> &str {
        if self.name == windows::NAME {
            return tr!("这台电脑", "This PC");
        }
        ssh::alias(&self.name).unwrap_or(&self.name)
    }

    /// The kind of location. On macOS the name of the own host already says it.
    pub fn kind(&self) -> &'static str {
        if self.name == windows::NAME {
            "Windows"
        } else if ssh::alias(&self.name).is_some() {
            "SSH"
        } else if cfg!(windows) {
            "WSL"
        } else {
            ""
        }
    }

    pub fn icon(&self) -> &'static str {
        match self.kind() {
            "SSH" => "server",
            "WSL" => "terminal",
            _ => "system",
        }
    }

    /// For an SSH host, whether its connection is open.
    pub fn connected(&self) -> Option<bool> {
        ssh::alias(&self.name).map(|_| self.ready())
    }

    /// Why a shell on this host did not start.
    pub(super) fn start_error(&self, error: impl std::fmt::Display) -> String {
        if self.kind() == "WSL" {
            tr_fmt!("WSL 启动失败 · {error}", "Could not start WSL · {error}")
        } else {
            tr_fmt!(
                "shell 启动失败 · {error}",
                "Could not start the shell · {error}"
            )
        }
    }

    /// Read what is saved for `name`, which can be reached now, and where terminals start on
    /// it: in `directory`, or else in the last used directory or the home directory.
    pub(super) fn load(name: String, directory: Option<String>) -> Option<Self> {
        let recent = settings::recent_dirs(&name);
        let directory = match directory.as_deref() {
            Some("~") => host::start_directory(&name, None),
            Some(_) => directory,
            None => host::start_directory(&name, recent.first().map(String::as_str)),
        }?;
        Some(Self {
            directory,
            recent,
            pinned: settings::pinned_dirs(&name),
            history: History::load(&name),
            loaded: true,
            name,
            ..Default::default()
        })
    }
}

/// The first host is the window's own, and the current one is that of the current workspace,
/// which this type stands for.
pub(crate) struct Hosts {
    items: Vec<HostContext>,
    current: usize,
}

impl Default for Hosts {
    fn default() -> Self {
        Self {
            items: vec![HostContext::default()],
            current: 0,
        }
    }
}

impl Deref for Hosts {
    type Target = HostContext;
    fn deref(&self) -> &HostContext {
        &self.items[self.current]
    }
}

impl DerefMut for Hosts {
    fn deref_mut(&mut self) -> &mut HostContext {
        &mut self.items[self.current]
    }
}

impl Hosts {
    /// The window's own host.
    pub fn own(&self) -> &HostContext {
        &self.items[0]
    }

    pub(super) fn start(&mut self, own: HostContext, others: Vec<HostContext>) {
        self.items[0] = own;
        self.items.extend(others);
    }

    /// The hosts in the order the user sees them.
    pub fn locations(&self) -> impl Iterator<Item = &HostContext> {
        let windows = |host: &&HostContext| host.name == windows::NAME;
        let others = self.items.iter().filter(move |host| !windows(host));
        // The own host has no name if it could not start.
        let others = others.filter(|host| !host.name.is_empty());
        self.items.iter().filter(windows).chain(others)
    }

    pub fn iter(&self) -> impl Iterator<Item = &HostContext> {
        self.items.iter()
    }

    pub(super) fn named(&self, name: &str) -> Option<&HostContext> {
        self.items.iter().find(|host| host.name == name)
    }

    pub(super) fn named_mut(&mut self, name: &str) -> Option<&mut HostContext> {
        self.items.iter_mut().find(|host| host.name == name)
    }

    /// Add the SSH host `name` unless the window already has it.
    pub(super) fn ensure(&mut self, name: &str) -> usize {
        if let Some(index) = self.items.iter().position(|host| host.name == name) {
            return index;
        }
        self.items.push(HostContext {
            name: name.to_owned(),
            ..Default::default()
        });
        self.items.len() - 1
    }

    /// Drop the SSH host `name`, which has no workspaces.
    pub(super) fn remove(&mut self, name: &str) {
        let Some(index) = self.items.iter().position(|host| host.name == name) else {
            return;
        };
        self.items.remove(index);
        match self.current.cmp(&index) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => self.current = 0,
            std::cmp::Ordering::Greater => self.current -= 1,
        }
    }

    /// The name of the host that `root` is on.
    pub fn name_of<'a>(&'a self, root: &'a str) -> &'a str {
        root::host(root).unwrap_or(&self.own().name)
    }

    /// The host that `root` is on.
    pub fn of(&self, root: &str) -> &HostContext {
        match root::host(root) {
            Some(name) => self.named(name).expect("the host of a workspace is listed"),
            None => self.own(),
        }
    }

    /// Make the host of `root` the current one.
    pub(super) fn select(&mut self, root: &str) {
        self.current = root::host(root).map_or(0, |name| self.ensure(name));
    }
}

impl Workspace {
    /// The SSH configuration entry of the current workspace's host.
    pub fn ssh_alias(&self) -> Option<&str> {
        ssh::alias(&self.host.name)
    }
}

#[test]
fn each_root_belongs_to_its_own_host() {
    let mut hosts = Hosts::default();
    hosts.start(
        HostContext {
            name: "Ubuntu".into(),
            directory: "/home/me".into(),
            ..Default::default()
        },
        Vec::new(),
    );
    let remote = root::join("ssh:dev", "/work");
    assert_eq!(hosts.name_of("/work"), "Ubuntu");
    assert_eq!(hosts.name_of(&remote), "ssh:dev");
    hosts.select(&remote);
    assert_eq!(hosts.name, "ssh:dev");
    hosts.directory = "/work/src".into();
    assert_eq!(hosts.of("/work").directory, "/home/me");
    assert_eq!(hosts.of(&remote).directory, "/work/src");
    hosts.select("/work");
    assert_eq!(hosts.name, "Ubuntu");
    assert_eq!(hosts.ensure("ssh:dev"), 1);
    assert_eq!(hosts.iter().count(), 2);
    // Removing a host keeps the current one.
    hosts.select("ssh:last:/");
    hosts.remove("ssh:dev");
    assert_eq!((hosts.name.as_str(), hosts.iter().count()), ("ssh:last", 2));
    hosts.remove("ssh:last");
    assert_eq!(hosts.name, "Ubuntu");
}

#[cfg(windows)]
#[test]
fn windows_itself_can_be_the_own_host() {
    let mut hosts = Hosts::default();
    let own = HostContext::load(windows::NAME.into(), None).unwrap();
    let home = root::join(&own.name, &own.directory);
    hosts.start(own, Vec::new());
    assert_eq!(hosts.name_of(&home), windows::NAME);
    hosts.select(&home);
    assert_eq!(hosts.iter().count(), 1);
    assert!(hosts.of(&home).ready() && hosts.connected().is_none());
    assert_eq!(hosts.locations().count(), 1);
}
