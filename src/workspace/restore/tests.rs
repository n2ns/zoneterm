use super::*;

#[test]
fn invalid_or_duplicate_conversations_do_not_break_sibling_panes() {
    let mut layout = sample();
    let record = |id: u128| {
        serde_json::json!({
            "agent": "Pi", "id": uuid::Uuid::from_u128(id), "auto_approve": false
        })
    };
    layout["tabs"][0]["resume"] = record(11);
    layout["tabs"][1]["resume"] = record(12);
    layout["tabs"][2]["resume"] = record(11);
    let saved = Snapshot::decode(layout.clone())
        .unwrap()
        .prepare(10)
        .unwrap();
    assert!(saved.tabs[0].resume.is_none() && saved.tabs[2].resume.is_none());
    assert!(saved.tabs[1].resume.is_some());
    layout["tabs"][0]["resume"]["agent"] = serde_json::json!("Claude");
    let saved = Snapshot::decode(layout.clone())
        .unwrap()
        .prepare(10)
        .unwrap();
    assert!(saved.tabs.iter().all(|tab| tab.resume.is_some()));
    for invalid in [
        record(0),
        serde_json::json!({"agent":"Pi","id":"ses_example","auto_approve":false}),
        serde_json::json!({"agent": "Pi","id": "last"}),
        serde_json::json!("--continue"),
    ] {
        layout["tabs"][0]["resume"] = invalid;
        let saved = Snapshot::decode(layout.clone())
            .unwrap()
            .prepare(10)
            .unwrap();
        assert!(saved.tabs[0].resume.is_none());
        assert!(saved.tabs[1].resume.is_some() && saved.tabs[2].resume.is_some());
        assert_eq!(saved.projects[0].columns.members(10), [10, 11]);
    }
}

#[test]
fn refuse_unreadable_layouts_without_rewriting_and_allow_stale_paths_to_recover() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("layouts.json");
    let save = || {
        settings::update_file(&file, |layouts| {
            Snapshot::replace(
                layouts,
                Host::from_name("Ubuntu"),
                Snapshot::decode(sample()).unwrap(),
            )
        })
    };
    let mut old = serde_json::to_value(Snapshot::decode(sample()).unwrap()).unwrap();
    old["tabs"] = vec![old["tabs"][0].clone(); MAX_TERMINALS + 1].into();
    for data in [old, serde_json::json!({"unknown": 3})] {
        let bytes = format!(" {{ \"Ubuntu\" : {data} }}\n");
        std::fs::write(&file, &bytes).unwrap();
        assert_eq!(save().unwrap_err().kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(std::fs::read(&file).unwrap(), bytes.as_bytes());
    }
    let mut stale = Snapshot::decode(sample()).unwrap();
    stale.projects[0].root = "~".into();
    std::fs::write(&file, serde_json::json!({"Ubuntu": stale}).to_string()).unwrap();
    save().unwrap();
    let mut saved: Layouts = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert!(
        Snapshot::decode(saved.remove("Ubuntu").unwrap())
            .unwrap()
            .prepare(1)
            .is_some()
    );
}

#[test]
fn every_allowed_launch_count_can_be_restored() {
    let mut data = sample();
    let mut snapshot = Snapshot::decode(data.clone()).unwrap();
    for i in 3..MAX_TERMINALS {
        assert!(can_launch(i));
        let id = i + 10;
        data["tabs"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": id, "number": id, "directory": "/work", "cwd": "/work", "pinned": false
            }));
        data["columns"]["tabs"][1]
            .as_array_mut()
            .unwrap()
            .push(id.into());
    }
    assert!(!can_launch(MAX_TERMINALS));
    let saved = Snapshot::decode(data).unwrap().prepare(1).unwrap();
    assert_eq!(saved.tabs.len(), MAX_TERMINALS);
    snapshot.tabs.extend(saved.tabs);
    assert!(snapshot.prepare(1).is_none());
}

fn sample() -> serde_json::Value {
    serde_json::json!({
        "active": 8, "sidebar_width": 215.0, "collapsed": ["/other"],
        "tabs": [
            {"id": 8, "number": 2, "directory": "/work", "cwd": "/work/项目 A", "pinned": true, "name": "项目"},
            {"id": 4, "number": 1, "directory": "/work", "cwd": "/", "pinned": false},
            {"id": 5, "number": 3, "directory": "/other", "cwd": "/other", "pinned": false}
        ],
        "columns": {"tabs": [[5],[8,4]], "selected": [5,8]},
        "layout": {"zoomed": 8, "mode": "Columns", "x": [0.,0.4,1.], "y": []}
    })
}

#[test]
fn restores_identity_and_independent_group_selections() {
    let snapshot = Snapshot::decode(sample()).unwrap();
    let saved = snapshot.prepare(10).unwrap();
    assert_eq!(saved.current, Some(0));
    let work = &saved.projects[0];
    assert_eq!(work.active, Some(10));
    assert_eq!(work.layout.zoomed(), Some(10));
    assert_eq!(&*work.columns, [10]);
    assert_eq!(&*saved.projects[1].columns, [12]);
    assert_eq!(work.columns.members(10), [10, 11]);
    assert_eq!(saved.tabs[0].number, 2);
    assert_eq!(saved.tabs[0].cwd, "/work/项目 A");
    assert!(saved.tabs[0].pinned && saved.collapsed.contains("/other"));
    assert_eq!(saved.sidebar_width, Some(215.));
}

#[test]
fn sidebar_width_survives_view_changes() {
    let mut saved = Snapshot::decode(sample()).unwrap();
    saved.sidebar_width = Some(337.);
    for (tree, activity) in [(true, false), (false, true), (false, false)] {
        saved.tree_selected = tree;
        saved.activity_selected = activity;
        saved = Snapshot::decode(serde_json::to_value(saved).unwrap())
            .unwrap()
            .prepare(1)
            .unwrap();
        assert_eq!(saved.tree_selected, tree);
        assert_eq!(saved.activity_selected, activity);
        assert_eq!(saved.sidebar_width, Some(337.));
    }
    saved.sidebar_width = Some(-1.);
    assert_eq!(saved.prepare(1).unwrap().sidebar_width, None);
}

#[test]
fn tab_theme_stays_with_its_terminal_when_ids_change() {
    use crate::theme::Theme;
    let mut snapshot = Snapshot::decode(sample()).unwrap();
    assert!(snapshot.tabs.iter().all(|tab| tab.theme.is_none()));
    snapshot.tabs[1].theme = Some(Theme::SolarizedLight);
    let json = serde_json::to_value(snapshot).unwrap();
    assert!(json["tabs"][0].get("theme").is_none());
    let saved: Snapshot = serde_json::from_value(json).unwrap();
    let restored = saved.prepare(20).unwrap();
    let [first, second, _] = &restored.tabs[..] else {
        panic!("Expected three restored terminals");
    };
    assert_eq!(restored.projects[0].columns.members(first.id), [20, 21]);
    assert_eq!(first.directory, second.directory);
    assert_eq!((first.id, first.theme), (20, None));
    assert_eq!((second.id, second.theme), (21, Some(Theme::SolarizedLight)));
}

#[test]
fn restores_legacy_home_alias_without_merging_projects() {
    let mut saved = Snapshot::decode(sample()).unwrap();
    saved.projects[0].root = "~".into();
    saved.projects[0].cwd = "~".into();
    saved.tabs[0].directory = "~".into();
    saved.tabs[1].directory = "~".into();
    saved.tabs[1].cwd = "~".into();
    saved.collapsed.insert("~".into());
    let restored = saved.prepare(20).unwrap();
    assert_eq!(restored.projects[0].columns.members(20), [20, 21]);
    assert_eq!(restored.tabs[0].cwd, "/work/项目 A");
    assert_eq!(restored.tabs[1].cwd, "~");
    assert!(restored.collapsed.contains("~"));
    assert_eq!(restored.projects[1].active, Some(22));
}

#[test]
fn rejects_invalid_layout_before_starting_shells() {
    for (field, value) in [
        ("/active", serde_json::json!(4)),
        ("/columns/tabs/1/1", serde_json::json!(5)),
        ("/columns/tabs/0", serde_json::json!([])),
        ("/columns/selected", serde_json::json!([8])),
        ("/tabs/0/cwd", serde_json::json!("--shutdown")),
        ("/tabs/0/cwd", serde_json::json!("~other")),
        ("/tabs/1/directory", serde_json::json!("//server/share")),
        ("/tabs/0/id", serde_json::json!(4)),
        ("/tabs/0/number", serde_json::json!(1)),
    ] {
        let mut data = sample();
        *data.pointer_mut(field).unwrap() = value;
        assert!(
            Snapshot::decode(data).and_then(|s| s.prepare(1)).is_none(),
            "{field}"
        );
    }
}

#[test]
fn rejects_fields_outside_the_current_format() {
    for object in ["", "/tabs/0", "/columns", "/layout"] {
        let mut data = sample();
        data.pointer_mut(object)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("stale".into(), serde_json::json!(1));
        assert!(Snapshot::decode(data).is_none(), "{object}");
    }
}

#[test]
fn split_mixed_panes_and_regroup_scattered_sidebar_entries() {
    let mut data = sample();
    data["tabs"].as_array_mut().unwrap().swap(1, 2);
    data["columns"] = serde_json::json!({"tabs": [[5,4],[8]], "selected": [5,8]});
    data["active"] = serde_json::json!(5);
    data["layout"]["zoomed"] = serde_json::json!(5);
    let saved = Snapshot::decode(data).unwrap().prepare(11).unwrap();
    assert_eq!(saved.current, Some(1));
    assert_eq!(saved.projects[1].active, Some(13));
    assert_eq!(saved.projects[1].layout.zoomed(), Some(13));
    assert_eq!(&*saved.projects[0].columns, [12, 11]);
    assert_eq!(saved.projects[0].layout.splits(false), [0., 0.4, 1.]);
    assert_eq!(saved.projects[0].layout.zoomed(), None);
    assert_eq!(saved.tabs[1].directory, "/work");
}

#[test]
fn empty_selected_project_survives_with_last_directory() {
    let mut saved = Snapshot::decode(sample()).unwrap();
    saved.projects.push(ProjectLayout {
        root: "/empty".into(),
        cwd: "/empty/sub".into(),
        active: None,
        columns: Groups::default(),
        layout: PaneLayout::default(),
    });
    saved.current = Some(2);
    let encoded = serde_json::to_value(saved).unwrap();
    let mut restored = Snapshot::decode(encoded).unwrap().prepare(23).unwrap();
    assert_eq!(restored.current, Some(2));
    assert_eq!(restored.projects[2].active, None);
    assert_eq!(restored.projects[2].cwd, "/empty/sub");
    restored.tabs.clear();
    restored.projects.drain(..2);
    restored.current = Some(0);
    assert!(restored.prepare(1).is_some());
}

#[test]
fn zero_projects_keeps_only_window_preferences() {
    let mut snapshot = Snapshot::decode(sample()).unwrap();
    snapshot.tabs.clear();
    snapshot.projects.clear();
    snapshot.current = None;
    snapshot.tree_selected = true;
    let mut layouts = Layouts::new();
    Snapshot::replace(&mut layouts, Host::from_name("Ubuntu"), snapshot).unwrap();
    let restored = Snapshot::decode(layouts.remove("Ubuntu").unwrap())
        .unwrap()
        .prepare(1)
        .unwrap();
    assert_eq!(restored.current, None);
    assert_eq!(restored.sidebar_width, Some(215.));
    assert!(restored.tree_selected && restored.collapsed.is_empty());
    assert!(restored.tabs.is_empty() && restored.projects.is_empty());
}

#[test]
fn project_scope_rejects_invalid_or_cross_project_references() {
    let snapshot = Snapshot::decode(sample()).unwrap();
    for (field, value) in [
        ("/current", serde_json::json!(2)),
        ("/current", serde_json::Value::Null),
        ("/projects/0/root", serde_json::json!("/other")),
        ("/projects/0/cwd", serde_json::json!("--shutdown")),
        ("/projects/0/active", serde_json::json!(5)),
        ("/projects/0/active", serde_json::Value::Null),
        ("/projects/1/columns/tabs/0/0", serde_json::json!(8)),
        ("/tabs/0/directory", serde_json::json!("/other")),
        ("/tabs/1/directory", serde_json::json!("/unknown")),
    ] {
        let mut data = serde_json::to_value(&snapshot).unwrap();
        *data.pointer_mut(field).unwrap() = value;
        assert!(
            Snapshot::decode(data).and_then(|s| s.prepare(1)).is_none(),
            "{field}"
        );
    }
}

#[test]
fn one_layout_keeps_the_same_folder_on_several_hosts_apart() {
    let mut layout = sample();
    let record = serde_json::json!({
        "agent": "Pi", "id": uuid::Uuid::from_u128(11), "auto_approve": false
    });
    let layout_of = |ids: &[usize]| {
        serde_json::json!({
            "columns": {"tabs": [ids], "selected": [ids[0]]},
            "layout": {"zoomed": null, "mode": "Columns", "x": [0., 1.], "y": []}
        })
    };
    let roots = ["/work", "ssh:dev:/work", "ssh:mac:/work"];
    let project = |(index, root): (usize, &str)| {
        let mut project = layout_of(&[index + 1]);
        project["root"] = root.into();
        project["cwd"] = "/work".into();
        project["active"] = (index + 1).into();
        project
    };
    let tab = |(index, root): (usize, &str)| {
        serde_json::json!({
            "id": index + 1, "number": index + 1, "directory": root, "cwd": "/work/src",
            "name": null, "pinned": false, "resume": record
        })
    };
    layout = serde_json::json!({
        "tabs": roots.into_iter().enumerate().map(tab).collect::<Vec<_>>(),
        "projects": roots.into_iter().enumerate().map(project).collect::<Vec<_>>(),
        "current": 1, "sidebar_width": layout["sidebar_width"], "collapsed": ["ssh:mac:/work"]
    });
    let saved = Snapshot::decode(layout.clone())
        .unwrap()
        .prepare(10)
        .unwrap();
    assert_eq!(
        saved
            .projects
            .iter()
            .map(|p| &p.root[..])
            .collect::<Vec<_>>(),
        roots
    );
    assert_eq!(
        saved
            .tabs
            .iter()
            .map(|t| &t.directory[..])
            .collect::<Vec<_>>(),
        roots
    );
    // The same ID on another host is another session.
    assert!(saved.tabs.iter().all(|tab| tab.resume.is_some()));
    assert_eq!(saved.current, Some(1));
    assert_eq!(saved.collapsed.len(), 1);
    // A root needs a folder.
    layout["projects"][1]["root"] = "ssh:dev".into();
    layout["tabs"][1]["directory"] = "ssh:dev".into();
    assert!(Snapshot::decode(layout).unwrap().prepare(10).is_none());
}
