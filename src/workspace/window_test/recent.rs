use super::*;

pub(super) fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    // Selecting an empty workspace, even repeatedly, must leave it empty.
    let folder = t.sidebar_row(0, cx).center();
    for _ in 0..2 {
        t.gesture(folder, folder, cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.project_root(), Some(TMP));
                assert!(app.tabs.is_empty() && app.panes.is_empty());
                assert!(app.overlays.launcher.is_none());
            })
            .unwrap();
    }
    // Both the empty-state button and its arrow open the
    // picker. Canceling must leave the session list empty.
    handle
        .update(cx, |app, _, _| app.host.agents.clear())
        .unwrap();
    t.click(490., 273., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.is_empty());
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                ui::LaunchTarget::Current(TMP.into())
            );
        })
        .unwrap();
    t.press("escape", cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.launcher.is_none() && app.tabs.is_empty());
        })
        .unwrap();
    t.click(534., 273., cx);
    // The regular terminal stays first when detection
    // results arrive while the menu is open.
    handle
        .update(cx, |app, _, cx| {
            app.host.agents = vec![Agent::Claude, Agent::Pi];
            cx.notify();
        })
        .unwrap();
    t.click(490., 153., cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.launcher.is_none() && app.focus.is_focused(win));
            assert_eq!(app.tabs.len(), 1);
            assert_eq!(app.current().unwrap().directory, TMP);
            assert_eq!(app.current().unwrap().agent, None);
        })
        .unwrap();
    let first = t.sidebar_row(1, cx).center();
    let arrow = point(t.sidebar_row(0, cx).left() + px(10.), folder.y);
    for (position, collapsed) in [
        (folder, false),
        (arrow, true),
        (arrow, false),
        (first, false),
    ] {
        t.gesture(position, position, cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.tabs.len(), 1);
                assert_eq!(app.tabs.active, Some(app.tabs[0].id));
                assert_eq!(app.sidebar.collapsed.contains(TMP), collapsed);
            })
            .unwrap();
    }
    // Close terminal 6 in the workspace list. A new terminal
    // reusing 6 should still precede terminal 7.
    for _ in 2..=7 {
        t.new_shell(cx);
    }
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    let (sixth, seventh_id) = handle
        .update(cx, |app, _, _| {
            assert!(!app.sidebar.hidden);
            assert_eq!(app.scroll.children_count(), 8);
            assert_eq!(app.tabs[5].number, 6);
            assert_eq!(app.tabs[6].number, 7);
            (
                app.scroll.bounds_for_item(6).unwrap().center() + app.scroll.offset(),
                app.tabs[6].id,
            )
        })
        .unwrap();
    t.mouse_gesture(MouseButton::Middle, sixth, sixth, cx);
    t.new_shell(cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.len(), 7);
            assert_eq!(app.current().unwrap().label(), "终端 6");
            assert_eq!(app.tabs[5].number, 6);
            assert_eq!(app.tabs[6].id, seventh_id);
            assert!(
                app.panes
                    .members(seventh_id)
                    .iter()
                    .copied()
                    .eq(app.tabs.iter().map(|t| t.id))
            );
        })
        .unwrap();
    // The bottom actions reduce the available height. Replacing a tab may
    // change the scroll offset even when its position in the list is unchanged.
    handle
        .update(cx, |app, _, cx| {
            app.scroll.scroll_to_item(7);
            cx.notify();
        })
        .unwrap();
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    let (sixth, seventh) = handle
        .update(cx, |app, _, _| {
            let center = |i| app.scroll.bounds_for_item(i).unwrap().center() + app.scroll.offset();
            (center(6), center(7))
        })
        .unwrap();
    t.gesture(seventh, seventh, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.active, Some(seventh_id))
        })
        .unwrap();
    t.gesture(sixth, sixth, cx);

    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.current().unwrap().number, 6);
            for i in (0..7).rev() {
                app.close(app.tabs[i].id, cx);
            }
            assert!(app.tabs.is_empty());
        })
        .unwrap();
    // The recent row starts the default terminal type.
    t.click(347., 350., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                ui::LaunchTarget::Workspace(TMP.into())
            );
            assert!(app.tabs.is_empty());
        })
        .unwrap();
    // The launcher can cover the row. The second half of a double click must not reach it.
    let shell = point(px(440.), px(203.));
    for position in [shell, point(px(347.), px(500.))] {
        window
            .update(cx, |_, win, cx| {
                win.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        click_count: 2,
                        ..Default::default()
                    }),
                    cx,
                );
                win.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        click_count: 2,
                        ..Default::default()
                    }),
                    cx,
                );
                win.draw(cx).clear(cx);
            })
            .unwrap();
        handle
            .update(cx, |app, _, _| {
                assert!(app.overlays.launcher.is_some() && app.tabs.is_empty());
            })
            .unwrap();
    }
    t.gesture(shell, shell, cx);
    handle
        .update(cx, |app, _, cx| {
            let tab = app.current().unwrap();
            assert_eq!((tab.directory.as_str(), tab.agent), (TMP, None));
            app.close(tab.id, cx);
            app.choose_launch_default(None, Some(crate::settings::LaunchDefault::Shell), cx);
        })
        .unwrap();
    for (x, y) in [(347., 350.), (395., 350.), (687., 350.)] {
        t.click(x, y, cx);
        handle
            .update(cx, |app, win, cx| {
                assert!(app.overlays.launcher.is_none() && app.overlays.picker.is_none());
                assert!(app.focus.is_focused(win));
                assert_eq!(app.tabs.len(), 1);
                let tab = app.current().unwrap();
                assert_eq!(tab.directory, TMP);
                assert_eq!(tab.agent, None);
                app.close(tab.id, cx);
            })
            .unwrap();
    }
    // Unpinning the second entry after pinning it to the
    // top should restore the original recency order.
    let second = handle
        .update(cx, |app, _, _| app.host.recent[1].clone())
        .unwrap();
    let pin_x = handle
        .update(cx, |app, _, _| {
            546. + f32::from(app.settings.ui_extent(432.)) / 2. - 17.
        })
        .unwrap();
    t.click(pin_x, 384., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.host.pinned.as_slice(), std::slice::from_ref(&second));
            assert!(app.tabs.is_empty());
        })
        .unwrap();
    t.click(pin_x, 350., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.host.pinned.is_empty() && app.tabs.is_empty());
            assert_eq!(app.host.recent[1], second);
        })
        .unwrap();
    t.click(395., 384., cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.current().unwrap().directory, second);
            assert!(app.current().unwrap().agent.is_none());
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
}
