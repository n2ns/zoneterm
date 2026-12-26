use super::*;

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    // Clicking the former tab-local close position only selects the tab.
    t.click(679., 55., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.active, Some(6));
            assert_eq!(app.panes().members(6), [3, 6]);
        })
        .unwrap();
    let close_current = point(px(834.), px(55.));
    t.gesture(close_current, close_current, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.active, Some(3));
            assert_eq!(app.panes().members(3), [3]);
            assert!(!app.tabs.contains(6));
        })
        .unwrap();
    t.new_shell(cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.tabs[0].label(), tr!("终端 1", "Terminal 1"));
            assert_eq!(app.current().unwrap().label(), tr!("终端 2", "Terminal 2"));
            assert_eq!(app.tabs.active, Some(7));
        })
        .unwrap();
    t.gesture(close_current, close_current, cx);
    let split = point(px(806.), px(55.));
    t.gesture(split, split, cx);
    t.select_shell(cx);
    let label = point(px(310.), px(63.));
    let content = point(px(310.), px(186.));
    t.mouse_gesture(MouseButton::Right, label, label, cx);
    t.press("escape", cx);
    t.mouse_gesture(MouseButton::Middle, content, content, cx);
    t.mouse_gesture(MouseButton::Middle, content, label, cx);
    t.mouse_gesture(MouseButton::Middle, label, content, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [3, 8]);
            assert_eq!(app.tabs.active, Some(8));
            assert_eq!(app.tabs[0].label(), tr!("终端 1", "Terminal 1"));
            assert_eq!(app.current().unwrap().label(), tr!("终端 2", "Terminal 2"));
            assert_eq!(app.current().unwrap().agent, None);
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.tabs[0].directory, app.tabs[1].directory);
        })
        .unwrap();
    t.mouse_gesture(MouseButton::Middle, label, label, cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(&app.panes()[..], [8]);
            assert_eq!(app.tabs.active, Some(8));
            assert_eq!(app.tabs.len(), 1);
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    t.open_explorer(cx);
    let previous_label = explorer::search_pixels(window, cx);
    let previous_path = explorer::status_pixels(window, cx);
    handle
        .update(cx, |app, _, _| {
            app.active_session()
                .unwrap()
                .input(format!(" cd {TMP}\r").into_bytes())
        })
        .unwrap();
    let start = Instant::now();
    while handle
        .update(cx, |app, _, _| app.hosts.current().directory != TMP)
        .unwrap()
    {
        assert!(start.elapsed().as_secs() < 12, "cwd did not follow cd");
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    assert!(
        previous_label == explorer::search_pixels(window, cx),
        "cd changed the workspace name"
    );
    assert!(
        previous_path != explorer::status_pixels(window, cx),
        "status path did not follow cd"
    );
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.current().unwrap().cwd, TMP);
            assert_eq!(
                app.sidebar.tree.as_ref().unwrap().model.rows[0].path,
                app.current().unwrap().directory
            );
        })
        .unwrap();
    handle
        .update(cx, |app, _, cx| app.open(TMP.into(), cx))
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.sidebar.tree.as_ref().unwrap().model.rows[0].path, TMP);
        })
        .unwrap();
    t.open_workspace_panel(cx);
    // Keep launch directories separate even when both
    // shells have changed to the same working directory.
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    t.click(88., 118., cx);
    handle
        .update(cx, |app, win, _| {
            assert!(!app.sidebar.hidden && app.focus.is_focused(win));
            assert_ne!(app.tabs[0].directory, app.tabs[1].directory);
            assert_eq!(app.tabs.active, Some(8));
        })
        .unwrap();
    t.click(88., 186., cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.tabs.active, Some(9)))
        .unwrap();
    t.open_terminals(cx);
    t.click(720., 426., cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.tabs.active, Some(8));
            app.commit("n2ninput", cx);
        })
        .unwrap();
    let start = Instant::now();
    while !handle
        .update(cx, |app, _, _| {
            let echoed = |t: &Tab| {
                t.session
                    .grid_lock()
                    .grid()
                    .display_iter()
                    .map(|cell| cell.c)
                    .collect::<String>()
                    .contains("n2ninput")
            };
            assert!(!echoed(&app.tabs[1]));
            echoed(&app.tabs[0])
        })
        .unwrap()
    {
        assert!(start.elapsed().as_secs() < 5, "切换后没有收到 WSL 回显");
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    t.click(88., 186., cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.current().unwrap().directory, TMP);
            assert_eq!(app.hosts.current().recent[0], TMP);
            app.close(9, cx);
            app.activate(8, cx);
        })
        .unwrap();
    // A background directory must not become active until a launch is confirmed.
    for cancel in [true, false] {
        t.click(188., 152., cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.tabs.active, Some(8));
                assert_eq!(app.project_root(), Some(HOME.as_str()));
                assert_eq!(
                    app.overlays.launcher.as_ref().unwrap().0,
                    ui::LaunchTarget::Workspace(TMP.into())
                );
            })
            .unwrap();
        if cancel {
            t.press("escape", cx);
        } else {
            // The longer menu of Windows moves up to fit.
            t.click(100., if cfg!(windows) { 193. } else { 231. }, cx);
        }
    }
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.tabs.active, Some(10));
            assert_eq!(app.current().unwrap().directory, TMP);
            assert_eq!(app.current().unwrap().cwd, TMP);
            app.close(10, cx);
            assert!(app.tabs.active.is_none() && app.panes().is_empty());
            assert_eq!(app.project_root(), Some(TMP));
            app.activate(8, cx);
        })
        .unwrap();
    t.new_shell(cx);
    handle
        .update(cx, |app, _, cx| {
            let tab = app.current().unwrap();
            assert_eq!(tab.directory, HOME.as_str());
            assert_eq!(tab.cwd, TMP);
            app.close(tab.id, cx);
            assert_eq!(app.tabs.active, Some(8));
        })
        .unwrap();
    t.mouse_gesture(MouseButton::Middle, label, label, cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.project_root(), Some(HOME.as_str()));
            assert_eq!(app.hosts.current().directory, TMP);
            app.request_close_project(HOME.as_str(), cx);
            assert_eq!(app.project_root(), Some(TMP));
        })
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.is_empty());
            assert!(app.panes().is_empty() && app.tabs.active.is_none());
            assert_eq!(app.hosts.current().directory, TMP);
            assert_eq!(app.status_path().as_deref(), Some(TMP));
        })
        .unwrap();
}
