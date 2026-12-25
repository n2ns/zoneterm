use super::*;

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let click = |x, y, cx: &mut gpui::AsyncApp| t.click(x, y, cx);
    let press = |key, cx: &mut gpui::AsyncApp| t.press(key, cx);
    let gesture = |start, end, cx: &mut gpui::AsyncApp| t.gesture(start, end, cx);
    // Close the centered About dialog using its top-right button.
    dialogs::open_about(t, cx);
    let corner = dialogs::close_button(t, "about", cx);
    t.gesture(corner, corner, cx);
    handle
        .update(cx, |app, win, _| {
            assert!(!app.overlays.about && app.overlays.menu.is_none());
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    // The status bar list switches between terminals in the same
    // directory and preserves focus with the sidebar collapsed.
    // Settings uses the same category positions regardless of the previous view.
    let return_from_settings = |hidden: bool, cx: &mut gpui::AsyncApp| {
        explorer::settings_round_trip(t, |cx| t.open_settings(cx), cx);
        t.open_settings(cx);
        t.open_workspace_panel(cx);
        handle
            .update(cx, |app, _, _| {
                assert!(
                    app.overlays.preferences.is_none()
                        && !app.sidebar.hidden
                        && app.sidebar.tree.is_none()
                );
            })
            .unwrap();
        t.click(95., 118., cx);
        if hidden {
            t.open_workspace_panel(cx);
        }
        handle
            .update(cx, |app, win, _| {
                assert!(app.overlays.preferences.is_none() && app.focus.is_focused(win));
                assert_eq!(app.sidebar.hidden, hidden);
                assert_eq!(app.tabs.active, Some(1));
            })
            .unwrap();
    };
    let (right, bottom) = t.viewport(cx);
    explorer::exercise(handle, &click, &gesture, cx).await;
    t.open_terminals(cx);
    t.click_count(cx);
    handle
        .update(cx, |app, _, _| assert!(app.overlays.menu.is_none()))
        .unwrap();
    for (hidden, offset, active) in [(false, 83., 1), (true, 49., 2)] {
        if hidden {
            t.open_workspace_panel(cx);
            for hidden in [false, true] {
                t.open_explorer(cx);
                handle
                    .update(cx, |app, _, _| {
                        assert!(app.sidebar.tree.is_some());
                        assert_eq!(app.sidebar.hidden, hidden);
                    })
                    .unwrap();
            }
            return_from_settings(true, cx);
            t.open_layout(cx);
            t.press("escape", cx);
            t.open_terminals(cx);
            t.press("escape", cx);
            handle
                .update(cx, |app, _, _| {
                    assert!(app.overlays.menu.is_none() && app.tabs.active == Some(1));
                })
                .unwrap();
        }
        t.open_terminals(cx);
        t.click(right - 170., bottom - offset, cx);
        handle
            .update(cx, |app, win, _| {
                assert!(app.overlays.menu.is_none() && app.focus.is_focused(win));
                assert_eq!(app.sidebar.hidden, hidden);
                assert_eq!(app.tabs.active, Some(active));
            })
            .unwrap();
    }
    t.open_workspace_panel(cx);
    t.click(335., 51., cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.tabs.active, Some(1)))
        .unwrap();
    t.click(580., 18., cx);
    handle
        .update(cx, |app, _, cx| {
            assert!(app.overlays.search.is_some());
            app.commit("第二个会话", cx);
        })
        .unwrap();
    t.press("enter", cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.search.is_none() && app.focus.is_focused(win));
            assert_eq!(app.tabs.active, Some(2));
            assert_eq!(app.panes().members(2), [1, 2]);
        })
        .unwrap();
    fullscreen::round_trip(handle, &press, &click, cx).await;
    t.click(154., 51., cx);
    handle
        .update(cx, |app, _, _| assert!(app.overlays.search.is_none()))
        .unwrap();
    // The copy target must use the active cwd, including the truncated prefix.
    let path = format!("/home/{}a folder/目录", "long-path/".repeat(12));
    let original = handle
        .update(cx, |app, _, cx| {
            cx.notify();
            std::mem::replace(&mut app.tabs.current_mut().unwrap().cwd, path.clone())
        })
        .unwrap();
    t.click(762., 18., cx);
    handle
        .update(cx, |app, win, cx| {
            assert_eq!(clipboard::read(cx).as_deref(), Some(path.as_str()));
            assert!(app.overlays.search.is_none() && app.focus.is_focused(win));
            app.tabs.current_mut().unwrap().cwd = original;
            cx.notify();
        })
        .unwrap();
    t.click(580., 18., cx);
    handle
        .update(cx, |app, _, _| assert!(app.overlays.search.is_some()))
        .unwrap();
    t.press("escape", cx);
    t.click(66., 84., cx);
    handle
        .update(cx, |app, win, cx| {
            assert!(app.sidebar.collapsed.contains(&app.tabs[0].directory));
            // The folder and the scrollbar.
            assert_eq!(app.scroll.children_count(), 2);
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(&app.panes()[..], [2]);
            assert!(app.focus.is_focused(win));
            let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
            parser.advance(&mut *app.tabs[0].session.grid_lock(), b"\x07");
            assert!(app.refresh_tab(0, win, cx));
            assert!(app.tab_indicator(&app.tabs[0]).is_none());
        })
        .unwrap();
    t.open_root_launcher(cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.sidebar.collapsed.len(), 1))
        .unwrap();
    t.press("escape", cx);
    for hidden in [true, false] {
        t.open_workspace_panel(cx);
        handle
            .update(cx, |app, win, _| {
                assert_eq!(app.sidebar.hidden, hidden);
                assert!(app.sidebar.collapsed.contains(&app.tabs[0].directory));
                assert_eq!(app.tabs.active, Some(2));
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
    }
    t.click(66., 84., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.sidebar.collapsed.is_empty());
            assert_eq!(app.scroll.children_count(), 4);
        })
        .unwrap();
    t.click(66., 84., cx);
    t.press("ctrl-tab", cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.sidebar.collapsed.is_empty());
            assert_eq!(app.tabs.active, Some(1));
        })
        .unwrap();
    t.press("ctrl-tab", cx);
    t.open_root_launcher(cx);
    t.press("escape", cx);
    t.cycle_sidebar(None, cx);
    return_from_settings(false, cx);
    t.click(80., 152., cx);
    #[cfg(windows)]
    {
        // Capture both control bytes in WSL before Readline interprets them.
        handle
            .update(cx, |app, _, _| {
                app.active_session().unwrap().input(
                    b" printf 'N2N%s\\n' READY; IFS= read -rs -t 8 -N 2 keys && [[ $keys == $'\\x0f\\x10' ]] && printf 'N2N%s\\n' BOTH\r".to_vec(),
                );
            })
            .unwrap();
        live::until(handle, cx, "control key reader", |app| {
            live::screen(app.current().unwrap()).contains("N2NREADY")
        })
        .await;
        t.press("ctrl-o", cx);
        t.press("ctrl-p", cx);
        live::until(handle, cx, "Ctrl+O and Ctrl+P reached the PTY", |app| {
            assert!(app.overlays.picker.is_none() && app.overlays.search.is_none());
            live::screen(app.current().unwrap()).contains("N2NBOTH")
        })
        .await;
    }
}
