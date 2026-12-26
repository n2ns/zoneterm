use super::*;

// The notification and resize checks can leave the test window in the foreground.
// Between scripted actions, desktop keys must not navigate a pending WSL listing.
async fn wait_for_folder(t: Desktop, expected: &str, cx: &mut gpui::AsyncApp) {
    let _isolate_input = cx.update(|cx| {
        cx.intercept_keystrokes(move |_, window, cx| {
            if window.window_handle() == t.window {
                cx.stop_propagation();
            }
        })
    });
    let start = Instant::now();
    loop {
        let ready = t
            .handle
            .update(cx, |app, _, _| {
                let picker = app.overlays.picker.as_ref().unwrap();
                assert_eq!(
                    picker.path,
                    expected,
                    "unexpected directory after {:?}",
                    start.elapsed()
                );
                assert!(picker.error.is_none(), "{:?}", picker.error);
                !picker.loading
            })
            .unwrap();
        if ready {
            return;
        }
        assert!(
            start.elapsed().as_secs() < 10,
            "WSL directory load timed out: {expected}"
        );
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
}

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    t.file_action(88., shortcut!("o"), cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.picker.is_some() && app.overlays.menu.is_none())
        })
        .unwrap();
    // Two deliberate presses must still navigate twice without waiting for a listing.
    t.press("backspace", cx);
    t.press("backspace", cx);
    let parent = match HOME.rsplit_once('/').unwrap().0 {
        "" => "/",
        parent => parent,
    };
    wait_for_folder(t, parent, cx).await;
    t.press("escape", cx);
    // The header opens a workspace, while each directory row launches a terminal.
    t.click(194., 55., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.picker.is_some() && app.overlays.launcher.is_none());
            assert_eq!(app.active(), Some(2));
            assert_eq!(
                app.overlays.picker.as_ref().unwrap().path,
                PROJECTS.as_str()
            );
        })
        .unwrap();
    t.press("backspace", cx);
    wait_for_folder(t, HOME.as_str(), cx).await;
    handle
        .update(cx, |app, _, _| {
            let picker = app.overlays.picker.as_ref().unwrap();
            let mut names = (0..picker.visible.len()).map(|i| picker.entry(i).unwrap());
            assert!(names.clone().any(|name| name == "_projects"));
            assert!(names.all(|name| {
                !name.starts_with('.')
                    && !name.contains('/')
                    && !std::path::Path::new(name).has_root()
            }));
        })
        .unwrap();
    t.click(145., 174., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.overlays.picker.as_ref().unwrap().path,
                PROJECTS.as_str()
            );
            assert_eq!(app.tabs.len(), 1);
        })
        .unwrap();
    t.press("backspace", cx);
    wait_for_folder(t, HOME.as_str(), cx).await;
    t.press("down", cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.picker.as_ref().unwrap().selected, Some(0));
            assert_eq!(app.tabs.len(), 1);
        })
        .unwrap();
    let picker_right = handle
        .update(cx, |app, win, _| {
            f32::from(win.viewport_size().width + app.dialog_size(win).width) / 2.
        })
        .unwrap();
    for show in [true, false] {
        t.click(picker_right - 66., 54., cx);
        handle
            .update(cx, |app, _, _| {
                let picker = app.overlays.picker.as_ref().unwrap();
                assert_eq!(app.settings.show_hidden_directories, show);
                assert!(picker.selected.is_none());
                assert_eq!(
                    (0..picker.visible.len()).any(|i| picker.entry(i).unwrap().starts_with('.')),
                    show
                );
            })
            .unwrap();
    }
    let first = handle
        .update(cx, |app, _, _| {
            let picker = app.overlays.picker.as_ref().unwrap();
            format!("{}/{}", picker.path, picker.entry(0).unwrap())
        })
        .unwrap();
    let grip = point(px(picker_right - 10.), px(502.));
    let smaller = point(px(750.), px(462.));
    let preferred = size(px(640.), px(404.));
    t.gesture(grip, smaller, cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.dialog_size(win), preferred);
            assert_eq!(app.settings.picker_size, Some(preferred));
            assert!(app.overlays.resize.is_none());
        })
        .unwrap();
    // A small viewport temporarily constrains the picker without changing its saved size.
    fit_viewport(window, 670., 360., cx).await;
    handle
        .update(cx, |app, win, _| {
            let clipped = app.dialog_size(win);
            assert!(clipped.width < preferred.width && clipped.height < preferred.height);
            assert_eq!(app.settings.picker_size, Some(preferred));
        })
        .unwrap();
    fit_viewport(window, 880., 540., cx).await;
    // The second click of a double click may meet the folders of the one just entered.
    recent::click(t, point(px(415.), px(182.)), 2, cx);
    handle
        .update(cx, |app, _, _| {
            let picker = app.overlays.picker.as_ref().unwrap();
            assert_eq!(picker.path, HOME.as_str());
        })
        .unwrap();
    t.click(415., 182., cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.overlays.picker.as_ref().unwrap().path, first);
            assert_eq!(app.tabs.len(), 1);
            assert_eq!(app.dialog_size(win), preferred);
        })
        .unwrap();
    t.gesture(smaller, grip, cx);
    t.press("backspace", cx);
    wait_for_folder(t, HOME.as_str(), cx).await;
    // A new workspace starts the default terminal type, which is to ask here.
    t.press("enter", cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.picker.is_none());
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                crate::workspace::LaunchTarget::Workspace(HOME.clone())
            );
            assert_eq!(app.tabs.len(), 1);
        })
        .unwrap();
    t.select_shell(cx);
    handle
        .update(cx, |app, win, cx| {
            assert!(app.focus.is_focused(win));
            assert_eq!(app.active(), Some(3));
            assert_eq!(app.current().unwrap().label(), tr!("终端 1", "Terminal 1"));
            assert_eq!(app.tabs[0].id, 2);
            assert_eq!(app.tabs[0].directory, PROJECTS.as_str());
            assert_eq!(app.directory(), HOME.as_str());
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(&app.panes()[..], [3]);
            app.open(app.directory().to_owned(), cx);
            assert_eq!(
                app.tabs.len(),
                2,
                "opening an existing project switches to it"
            );
        })
        .unwrap();
    let home_label = explorer::search_pixels(window, cx);
    handle.update(cx, |app, _, cx| app.activate(2, cx)).unwrap();
    assert!(
        home_label != explorer::search_pixels(window, cx),
        "search box did not follow the active workspace"
    );
    // A directory search result always starts a new terminal in that project.
    if !cfg!(target_os = "macos") {
        t.click(t.viewport(cx).0 / 2., 18., cx);
    } else {
        t.press(shortcut!("p"), cx);
    }
    handle
        .update(cx, |app, _, _| {
            let search = app.overlays.search.as_mut().unwrap();
            search.selected = search
                .visible
                .iter()
                .position(|&i| {
                    let entry = &search.entries[i];
                    matches!(
                        entry.target,
                        crate::workspace::search::entries::Target::Directory
                    ) && entry.path == HOME.as_str()
                })
                .unwrap();
        })
        .unwrap();
    t.press("enter", cx);
    t.select_shell(cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.tabs.len(), 3);
            assert_eq!(app.project_root(), Some(HOME.as_str()));
            assert_eq!(app.current().unwrap().cwd, HOME.as_str());
            assert_eq!(app.current().unwrap().agent, None);
            app.move_tab(4, 3, cx);
            assert_eq!(app.tabs[1].id, 4);
            assert_eq!(app.active(), Some(4));
            app.split_right(2, 4, cx);
            assert_eq!(
                &app.panes()[..],
                [4],
                "a background tab cannot enter this layout"
            );
            app.launch_at(app.directory().to_owned(), None, None, cx);
            app.move_tab(5, 4, cx);
            app.activate(4, cx);
            app.split_right(5, 4, cx);
            assert_eq!(&app.panes()[..], [4, 5]);
            app.relocate(
                3,
                crate::panes::Destination::Merge { target: 5, slot: 1 },
                cx,
            );
            assert_eq!(&app.panes()[..], [4, 3]);
            app.split_right(3, 3, cx);
            assert_eq!(&app.panes()[..], [4, 5, 3]);
            assert_eq!(app.active(), Some(3));
        })
        .unwrap();
}
