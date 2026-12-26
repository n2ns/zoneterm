use super::*;
use crate::{Session, workspace::HostContext};

fn insert(tabs: &mut Tabs, root: &str) -> usize {
    tabs.insert(root.into(), Session::dormant(), Default::default())
}

#[test]
fn switching_hosts_preserves_each_layout_and_start_directory() {
    let mut hosts = Hosts::default();
    hosts.start(
        HostContext {
            id: Host::Wsl("local".into()),
            directory: "/home".into(),
            ..Default::default()
        },
        vec![],
    );
    let mut projects = Projects::default();
    let mut tabs = Tabs::default();
    let local = projects.ensure("/work");
    let first = insert(&mut tabs, "/work");
    let second = insert(&mut tabs, "/work");
    assert!(projects.select(local, &mut tabs, &mut hosts));
    projects.select_tab(&mut tabs, &mut hosts, 0);
    projects.split_cell(second, first, false);
    projects.select_tab(&mut tabs, &mut hosts, 1);
    projects.set_start_directory(&mut hosts, &Host::from_name("local"), "/last".into());
    let remote = projects.ensure("ssh:dev:/work");
    assert!(projects.select(remote, &mut tabs, &mut hosts));
    assert_eq!(hosts.own().directory, "/last");
    assert_eq!(hosts.current().id, Host::Ssh("dev".into()));
    assert!(projects.panes().is_empty() && tabs.active.is_none());
    // Adding a workspace on the first host shifts the index of the current one.
    projects.ensure("/another");
    assert_eq!(projects.root(), Some("ssh:dev:/work"));
    assert!(projects.select(local, &mut tabs, &mut hosts));
    assert_eq!(tabs.active, Some(second));
    assert_eq!(&projects.panes()[..], [first, second]);
    assert_eq!(hosts.current().directory, "/work");
    let (_, ids, after) = projects.close(local, &mut tabs, &mut hosts).unwrap();
    assert_eq!(ids, [first, second]);
    assert!(matches!(after, AfterClose::Select(0)));
    assert_eq!(hosts.current().directory, "/last");
}

#[test]
fn rebuilding_and_closing_background_tabs_keep_the_front_selection() {
    let mut hosts = Hosts::default();
    let mut projects = Projects::default();
    let mut tabs = Tabs::default();
    let first = insert(&mut tabs, "/back");
    let second = insert(&mut tabs, "/back");
    let front = insert(&mut tabs, "/front");
    tabs.toggle_pin(second);
    let index = projects.rebuild(&mut tabs, "/front").unwrap();
    projects.select(index, &mut tabs, &mut hosts);
    tabs.get_mut(first).unwrap().cwd = "/back/src".into();
    let closed = projects.remove_tab(&mut tabs, &mut hosts, second).unwrap();
    assert!(!closed.was_active && !tabs.is_pinned(second));
    assert_eq!(tabs.active, Some(front));
    assert_eq!(hosts.current().directory, "/front");
    let (root, panes, selected, cwd) = projects.states(&tabs, &hosts).next().unwrap();
    assert_eq!((root, selected, cwd), ("/back", Some(first), "/back/src"));
    assert_eq!(panes.visible(), [first]);
    projects.remove_tab(&mut tabs, &mut hosts, first).unwrap();
    let (_, _, after) = projects.close(0, &mut tabs, &mut hosts).unwrap();
    assert!(matches!(after, AfterClose::Background));
    assert_eq!(projects.current(), Some(0));
    assert_eq!(tabs.active, Some(front));
    let (_, _, after) = projects.close(0, &mut tabs, &mut hosts).unwrap();
    assert!(matches!(after, AfterClose::StartPage));
    assert!(projects.root().is_none() && tabs.is_empty() && tabs.active.is_none());
}
