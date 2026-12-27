//! The hosts of one window, which the user sees as locations: its own WSL distribution or Mac,
//! Windows itself, and the SSH hosts used before.
use super::*;
use crate::{history::History, root};
use zoneterm_engine::host::{self, Host};

/// What the window keeps for one host: where new terminals start, and the directories,
/// conversations and clients that the pickers offer.
#[derive(Default)]
pub(crate) struct HostContext {
    pub id: Host,
    /// Where the first terminal starts. `Workspace::directory_on` prefers the directory of the
    /// active terminal.
    pub start_directory: String,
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
            let same = |dir: &String| root::same_folder(&self.id, dir, recent);
            !self.pinned.iter().any(same)
        })
    }

    /// Whether its AI clients are being looked for the first time.
    pub(crate) fn detecting(&self) -> bool {
        self.clients.checking && !self.clients.probed()
    }

    /// Whether detection has shown that this client is not installed.
    pub(super) fn lacks(&self, agent: Agent) -> bool {
        self.clients.probed() && !self.agents.contains(&agent)
    }

    /// Whether terminals can start now. If not, the window logs in to the host first.
    pub(super) fn ready(&self) -> bool {
        self.loaded && !self.connecting && self.id.is_reachable()
    }

    /// The name to show: an SSH host by its alias.
    pub fn label(&self) -> &str {
        match &self.id {
            Host::Windows => tr!("这台电脑", "This PC"),
            Host::Ssh(name) | Host::Wsl(name) => name,
            Host::Local => host::LOCAL,
        }
    }

    /// The kind of location. On macOS the name of the own host already says it.
    pub fn kind(&self) -> &'static str {
        match &self.id {
            Host::Windows => "Windows",
            Host::Ssh(_) => "SSH",
            Host::Wsl(_) if cfg!(windows) => "WSL",
            _ => "",
        }
    }

    pub fn icon(&self) -> &'static str {
        match &self.id {
            Host::Ssh(_) => "server",
            Host::Wsl(_) if cfg!(windows) => "terminal",
            _ => "system",
        }
    }

    /// For an SSH host, whether its connection is open.
    pub fn connected(&self) -> Option<bool> {
        self.id.is_ssh().then(|| self.ready())
    }

    /// Why a shell on this host did not start.
    pub(super) fn start_error(&self, error: impl std::fmt::Display) -> String {
        if cfg!(windows) && matches!(self.id, Host::Wsl(_)) {
            tr_fmt!("WSL 启动失败 · {error}", "Could not start WSL · {error}")
        } else {
            tr_fmt!(
                "shell 启动失败 · {error}",
                "Could not start the shell · {error}"
            )
        }
    }

    /// Read what is saved for `id`, which can be reached now, and where terminals start on
    /// it: in `directory`, or else in the last used directory or the home directory.
    pub(super) fn load(id: Host, directory: Option<String>) -> Option<Self> {
        let recent = settings::recent_dirs(&id);
        let directory = match directory.as_deref() {
            Some("~") => host::start_directory(&id, None),
            Some(_) => directory,
            None => host::start_directory(&id, recent.first().map(String::as_str)),
        }?;
        Some(Self {
            start_directory: directory,
            recent,
            pinned: settings::pinned_dirs(&id),
            history: History::load(&id),
            loaded: true,
            id,
            ..Default::default()
        })
    }
}

/// The first host is the window's own, and the current one is that of the current workspace.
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

impl Hosts {
    /// The host of the current workspace.
    pub fn current(&self) -> &HostContext {
        &self.items[self.current]
    }

    pub(super) fn current_mut(&mut self) -> &mut HostContext {
        &mut self.items[self.current]
    }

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
        let windows = |host: &&HostContext| host.id == Host::Windows;
        let others = self.items.iter().filter(move |host| !windows(host));
        // The own host is unknown if it could not start.
        let others = others.filter(|host| !host.id.is_unknown());
        self.items.iter().filter(windows).chain(others)
    }

    pub fn iter(&self) -> impl Iterator<Item = &HostContext> {
        self.items.iter()
    }

    pub(super) fn get(&self, id: &Host) -> Option<&HostContext> {
        self.items.iter().find(|host| host.id == *id)
    }

    pub(super) fn get_mut(&mut self, id: &Host) -> Option<&mut HostContext> {
        self.items.iter_mut().find(|host| host.id == *id)
    }

    /// Add the SSH host `id` unless the window already has it.
    pub(super) fn ensure(&mut self, id: &Host) -> usize {
        if let Some(index) = self.items.iter().position(|host| host.id == *id) {
            return index;
        }
        self.items.push(HostContext {
            id: id.clone(),
            ..Default::default()
        });
        self.items.len() - 1
    }

    /// Drop the SSH host `id`, which has no workspaces.
    pub(super) fn remove(&mut self, id: &Host) {
        let Some(index) = self.items.iter().position(|host| host.id == *id) else {
            return;
        };
        self.items.remove(index);
        match self.current.cmp(&index) {
            std::cmp::Ordering::Less => {}
            std::cmp::Ordering::Equal => self.current = 0,
            std::cmp::Ordering::Greater => self.current -= 1,
        }
    }

    /// The host that `root` is on.
    pub fn host_of(&self, root: &str) -> Host {
        root::host(root).unwrap_or_else(|| self.own().id.clone())
    }

    /// What the window keeps for the host that `root` is on.
    pub fn of(&self, root: &str) -> &HostContext {
        match root::host(root) {
            Some(id) => self.get(&id).expect("the host of a workspace is listed"),
            None => self.own(),
        }
    }

    /// Make the host of `root` the current one.
    pub(super) fn select(&mut self, root: &str) {
        self.current = root::host(root).map_or(0, |id| self.ensure(&id));
    }
}

impl Workspace {
    /// The SSH configuration entry of the current workspace's host.
    pub fn ssh_alias(&self) -> Option<&str> {
        self.hosts.current().id.alias()
    }
}

#[test]
fn each_root_belongs_to_its_own_host() {
    let mut hosts = Hosts::default();
    hosts.start(
        HostContext {
            id: Host::Wsl("Ubuntu".into()),
            start_directory: "/home/me".into(),
            ..Default::default()
        },
        Vec::new(),
    );
    let (ubuntu, dev) = (Host::Wsl("Ubuntu".into()), Host::Ssh("dev".into()));
    let remote = root::join(&dev, "/work");
    assert_eq!(hosts.host_of("/work"), ubuntu);
    assert_eq!(hosts.host_of(&remote), dev);
    hosts.select(&remote);
    assert_eq!(hosts.current().id, dev);
    hosts.current_mut().start_directory = "/work/src".into();
    assert_eq!(hosts.of("/work").start_directory, "/home/me");
    assert_eq!(hosts.of(&remote).start_directory, "/work/src");
    hosts.select("/work");
    assert_eq!(hosts.current().id, ubuntu);
    assert_eq!(hosts.ensure(&dev), 1);
    assert_eq!(hosts.iter().count(), 2);
    // Removing a host keeps the current one.
    hosts.select("ssh:last:/");
    hosts.remove(&dev);
    let last = Host::Ssh("last".into());
    assert_eq!((&hosts.current().id, hosts.iter().count()), (&last, 2));
    hosts.remove(&last);
    assert_eq!(hosts.current().id, ubuntu);
}

#[cfg(windows)]
#[test]
fn windows_itself_can_be_the_own_host() {
    let mut hosts = Hosts::default();
    let own = HostContext::load(Host::Windows, None).unwrap();
    let home = root::join(&own.id, &own.start_directory);
    hosts.start(own, Vec::new());
    assert_eq!(hosts.host_of(&home), Host::Windows);
    hosts.select(&home);
    assert_eq!(hosts.iter().count(), 1);
    assert!(hosts.of(&home).ready() && hosts.current().connected().is_none());
    assert_eq!(hosts.locations().count(), 1);
}
