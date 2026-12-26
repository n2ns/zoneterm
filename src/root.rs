//! The root of a workspace: a folder and the host it is on, kept as one string. `/path` is
//! on the window's own host, `ssh:<alias>:/path` is on an SSH host, and `windows:local:/C:/path`
//! is on Windows itself.
use zoneterm_engine::host::{Host, windows};

/// The root for the folder `path` on `host`.
pub(crate) fn join(host: &Host, path: &str) -> String {
    match host {
        Host::Ssh(_) | Host::Windows => format!("{host}:{path}"),
        _ => path.to_owned(),
    }
}

fn split(root: &str) -> (Option<Host>, &str) {
    // Only the colon before the absolute path ends the host. An IPv6 alias
    // can start with two colons, and the folder can itself contain ":/".
    if let Some(end) = root.find(":/") {
        let host = Host::from_name(&root[..end]);
        if host == Host::Windows || host.alias().is_some_and(|alias| !alias.is_empty()) {
            return (Some(host), &root[end + 1..]);
        }
    }
    (None, root)
}

/// The host that `root` names, or `None` on the window's own host.
pub(crate) fn host(root: &str) -> Option<Host> {
    split(root).0
}

/// The folder on its host.
pub(crate) fn path(root: &str) -> &str {
    split(root).1
}

/// Whether both paths are the same folder on `host`. Windows ignores case, and a shell reports a
/// folder as the user typed it.
pub(crate) fn same_folder(host: &Host, a: &str, b: &str) -> bool {
    a == b || *host == Host::Windows && a.to_lowercase() == b.to_lowercase()
}

/// `root` as the user reads it, with the alias of an SSH host before the folder.
pub(crate) fn label(root: &str) -> String {
    match split(root) {
        (Some(Host::Windows), path) => folder(&Host::Windows, path),
        (Some(Host::Ssh(alias)), path) => format!("{alias}:{path}"),
        _ => root.to_owned(),
    }
}

/// The folder or file `path` as `host` writes it.
pub(crate) fn folder(host: &Host, path: &str) -> String {
    if *host != Host::Windows {
        path.to_owned()
    } else if path == "/" {
        tr!("所有驱动器", "All Drives").to_owned()
    } else {
        windows::native(path)
    }
}

#[test]
fn a_root_keeps_its_host_and_folder_apart() {
    let (dev, ubuntu) = (Host::Ssh("dev".into()), Host::Wsl("Ubuntu".into()));
    for folder in ["/", "/srv/a:/b", "/home/user/it's 目录"] {
        let remote = join(&dev, folder);
        assert_eq!((host(&remote), path(&remote)), (Some(dev.clone()), folder));
        assert_eq!(label(&remote), format!("dev:{folder}"));
        let local = join(&ubuntu, folder);
        assert_eq!((host(&local), path(&local)), (None, folder));
        assert_eq!((local.as_str(), label(&local).as_str()), (folder, folder));
        assert_ne!(remote, local);
    }
    for alias in ["fe80::1", "::1"] {
        let name = Host::Ssh(alias.into());
        let address = join(&name, "/srv/a:/b");
        assert_eq!((host(&address), path(&address)), (Some(name), "/srv/a:/b"));
    }
    let windows = join(&Host::Windows, "/D:/a b");
    assert_eq!(
        (host(&windows), path(&windows)),
        (Some(Host::Windows), "/D:/a b")
    );
    assert_eq!(label(&windows), r"D:\a b");
    assert_eq!(path(&join(&Host::Windows, "/")), "/");
    // Not a root: neither names a folder on a host.
    for text in ["ssh:dev", "ssh::/srv", "~"] {
        assert_eq!((host(text), path(text)), (None, text));
    }
}
