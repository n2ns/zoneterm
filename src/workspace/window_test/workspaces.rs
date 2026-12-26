use super::*;

pub(super) fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    let tab1 = point(px(80.), px(118.));
    let body = point(px(380.), px(216.));
    let divider = |x| point(px(x), px(256.));
    let original_themes = handle
        .update(cx, |app, _, cx| {
            use crate::theme::Theme;
            app.tabs.get_mut(5).unwrap().theme = Some(Theme::SolarizedLight);
            let themes = &mut app.settings.directory_themes;
            let original = std::mem::take(themes);
            for (path, theme) in [
                (HOME.as_str(), Theme::SolarizedDark),
                (PROJECTS.as_str(), Theme::SolarizedLight),
            ] {
                themes.set(&app.hosts.current().id, path, Some(Some(theme)));
            }
            cx.notify();
            original
        })
        .unwrap();
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    // Restore the selected pane and layout after visiting a different workspace.
    t.press(shortcut!("1"), cx);
    t.press("ctrl-tab", cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [2]);
            assert_eq!(app.tabs.active, Some(2));
        })
        .unwrap();
    t.press(shortcut!("2"), cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [4, 5, 3]);
            assert_eq!(app.tabs.active, Some(3));
        })
        .unwrap();
    // Include an empty workspace so direction and wraparound are observable.
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.projects.ensure(TMP), 2);
            cx.notify();
        })
        .unwrap();
    let original = explorer::search_pixels(window, cx);
    check_empty_workspace_clicks(t, cx);
    t.workspace_arrow(false, Some(2), cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.project_root(), Some(PROJECTS.as_str()));
        })
        .unwrap();
    assert!(original != explorer::search_pixels(window, cx));
    t.workspace_arrow(false, None, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.project_root(), Some(TMP));
            assert!(app.panes().is_empty());
        })
        .unwrap();
    t.workspace_arrow(true, Some(2), cx);
    t.workspace_arrow(true, Some(3), cx);
    assert!(original == explorer::search_pixels(window, cx));
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [4, 5, 3]);
            assert_eq!(app.project_root(), Some(HOME.as_str()));
        })
        .unwrap();
    // The next row moves under the second click of a double click, which closes nothing.
    for (row, right) in [(6, 37.), (1, 13.)] {
        let bounds = t.sidebar_row(row, cx);
        let close = point(bounds.right() - px(right), bounds.center().y);
        recent::click(t, close, 2, cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.project_roots().count(), 3);
                assert!(app.tabs.contains(2));
            })
            .unwrap();
    }
    let row = t.sidebar_row(6, cx);
    recent::click(t, point(row.right() - px(37.), row.center().y), 1, cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.project_roots().count(), 2))
        .unwrap();
    // Cycle in sidebar order [5, 4, 3] while preserving pane order [4, 5, 3].
    for (forward, id) in [(true, 5), (true, 4), (false, 5), (false, 3)] {
        handle
            .update(cx, |app, win, cx| {
                app.run_shortcut(
                    if forward {
                        Action::Next
                    } else {
                        Action::Previous
                    },
                    win,
                    cx,
                );
                assert_eq!(app.tabs.active, Some(id));
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
        window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
        handle
            .update(cx, |app, win, _| assert_split_themes(app, win))
            .unwrap();
    }
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(&app.panes()[..], [4, 5, 3]);
            app.settings.directory_themes = original_themes;
            app.tabs.get_mut(5).unwrap().theme = None;
            cx.notify();
        })
        .unwrap();
    t.drag(
        point(px(702.), px(63.)),
        point(px(400.), px(530.)),
        None,
        cx,
    );
    handle
        .update(cx, |app, _, _| assert_eq!(&app.panes()[..], [4, 5, 3]))
        .unwrap();
    // Drag a tab onto the target column's content,
    // then test dropping it back on its own column.
    for (start_x, end_x, end_y, order, active, preview) in [
        (257., 840., 216., [5, 3, 4], 4, Some(4)),
        (702., 257., 216., [4, 5, 3], 4, Some(4)),
        (480., 840., 216., [4, 3, 5], 5, Some(5)),
        (480., 840., 216., [4, 5, 3], 3, Some(3)),
        (702., 720., 63., [4, 5, 3], 3, None),
    ] {
        t.drag(
            point(px(start_x), px(63.)),
            point(px(end_x), px(end_y)),
            preview,
            cx,
        );
        handle
            .update(cx, |app, win, _| {
                assert_eq!(&app.panes()[..], order);
                assert_eq!(app.tabs.active, Some(active));
                assert!(app.focus.is_focused(win));
                assert!(app.tabs.iter().map(|tab| tab.id).eq([2, 5, 4, 3]));
            })
            .unwrap();
    }
    handle
        .update(cx, |app, win, cx| {
            for pair in app.panes().windows(2) {
                let bounds = |id| app.tabs.get(id).unwrap().view.bounds;
                assert!(bounds(pair[0]).right() <= bounds(pair[1]).left());
                assert!(bounds(pair[1]).size.width > px(150.));
            }
            app.split_right(4, 5, cx);
            assert_eq!(&app.panes()[..], [5, 4, 3]);
            app.collapse(4, win, cx);
            assert_eq!(&app.panes()[..], [5, 3]);
            assert_eq!(app.tabs.len(), 4);
            app.activate(4, cx);
            assert_eq!(&app.panes()[..], [5, 4]);
        })
        .unwrap();
    // Inserting a hidden session between two columns should
    // preview the middle third of the final layout.
    let third = point(px(80.), px(254.));
    let fourth = point(px(80.), px(220.));
    t.gesture(third, tab1, cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.iter().map(|tab| tab.id).eq([2, 5, 4, 3]))
        })
        .unwrap();
    t.gesture(third, fourth, cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.iter().map(|tab| tab.id).eq([2, 5, 3, 4]))
        })
        .unwrap();
    t.gesture(fourth, third, cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.iter().map(|tab| tab.id).eq([2, 5, 4, 3]))
        })
        .unwrap();
    // Adding a third column shrinks the sidebar from
    // 460 to 448. The preview must use the new width.
    t.gesture(divider(212.), divider(460.), cx);
    t.drag(third, point(px(675.), px(220.)), Some(3), cx);
    handle
        .update(cx, |app, win, cx| {
            assert_eq!(&app.panes()[..], [5, 3, 4]);
            assert_eq!(app.tabs.get(5).unwrap().view.bounds.left(), px(458.));
            app.collapse(3, win, cx);
        })
        .unwrap();
    // A background sidebar menu can pin the target without switching projects.
    t.mouse_gesture(MouseButton::Right, tab1, tab1, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.tab_menu_id(), Some(2));
            assert_eq!(app.tabs.active, Some(4));
        })
        .unwrap();
    t.click(140., 168., cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.context_menu.is_none() && app.tabs.is_pinned(2));
            assert_eq!(app.tabs.active, Some(4));
            assert_eq!(&app.panes()[..], [5, 4]);
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    // Closing a background tab must not change the active layout. Its empty
    // workspace survives until the user explicitly removes it.
    t.mouse_gesture(MouseButton::Middle, tab1, tab1, cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(&app.panes()[..], [5, 4]);
            assert_eq!(app.project_roots().count(), 2);
            assert_eq!(app.tabs.active, Some(4));
            app.request_close_project(PROJECTS.as_str(), cx);
            assert_eq!(app.project_roots().count(), 1);
        })
        .unwrap();
    let fourth = point(px(80.), px(152.));
    t.gesture(divider(460.), divider(212.), cx);
    t.mouse_gesture(MouseButton::Right, tab1, tab1, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.tab_menu_id(), Some(5));
        })
        .unwrap();
    t.click(140., 168., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.context_menu.is_none() && app.tabs.is_pinned(5));
            assert_eq!(app.tabs.active, Some(4));
        })
        .unwrap();
    t.mouse_gesture(MouseButton::Right, fourth, fourth, cx);
    t.click(140., 490., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Others(4)));
            assert_eq!(app.tabs.len(), 3);
        })
        .unwrap();
    t.press("escape", cx);
    t.mouse_gesture(MouseButton::Right, tab1, tab1, cx);
    t.click(140., 168., cx);
    handle
        .update(cx, |app, _, _| assert!(app.tabs.pinned.is_empty()))
        .unwrap();
    t.mouse_gesture(MouseButton::Middle, tab1, body, cx);
    t.mouse_gesture(MouseButton::Middle, body, tab1, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [5, 4]);
            assert_eq!(app.tabs.active, Some(4));
            assert_eq!(app.tabs.len(), 3);
        })
        .unwrap();
    t.mouse_gesture(MouseButton::Middle, tab1, tab1, cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(&app.panes()[..], [4]);
            assert_eq!(app.tabs.active, Some(4));
            assert_eq!(app.tabs.len(), 2);
            assert!(app.tabs.iter().all(|tab| tab.id != 5));
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    t.mouse_gesture(MouseButton::Middle, tab1, tab1, cx);
    handle
        .update(cx, |app, _, _| assert_eq!(&app.panes()[..], [3]))
        .unwrap();
    t.file_action(56., shortcut!("n"), cx);
    t.select_shell(cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.menu.is_none());
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.tabs.active, Some(6));
            assert_eq!(app.tabs[0].label(), tr!("终端 1", "Terminal 1"));
            assert_eq!(app.current().unwrap().label(), tr!("终端 2", "Terminal 2"));
        })
        .unwrap();
}

fn check_empty_workspace_clicks(t: Desktop, cx: &mut gpui::AsyncApp) {
    // The first workspace has one terminal, Home has three, and TMP has none.
    let ids = |app: &Workspace| app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>();
    let layout = |app: &Workspace| {
        app.panes()
            .iter()
            .map(|&id| (id, app.tabs.get(id).unwrap().view.bounds))
            .collect::<Vec<_>>()
    };
    let (before, panes) = t
        .handle
        .update(cx, |app, _, _| {
            assert_eq!(app.project_root(), Some(HOME.as_str()));
            assert_eq!(app.tabs.active, Some(3));
            (ids(app), layout(app))
        })
        .unwrap();
    for (row, root, active) in [(6, TMP, None), (6, TMP, None), (2, HOME.as_str(), Some(3))] {
        let center = t.sidebar_row(row, cx).center();
        t.gesture(center, center, cx);
        t.handle
            .update(cx, |app, win, _| {
                assert_eq!(app.project_root(), Some(root));
                assert_eq!(ids(app), before);
                assert_eq!(app.tabs.active, active);
                assert!(app.focus.is_focused(win));
                assert!(app.overlays.launcher.is_none());
                if active.is_some() {
                    assert_eq!(layout(app), panes);
                } else {
                    assert!(app.panes().is_empty());
                }
            })
            .unwrap();
    }
}
