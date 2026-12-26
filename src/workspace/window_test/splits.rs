use super::*;

pub(super) async fn exercise(t: Desktop, single: &[u8], cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    let tab2 = point(px(80.), px(152.));
    let right_pane = point(px(1020.), px(276.));
    let left = point(px(400.), px(216.));
    t.drag(tab2, left, Some(2), cx);
    handle
        .update(cx, |app, _, _| assert_eq!(&app.panes()[..], [2, 1]))
        .unwrap();
    t.drag(tab2, right_pane, Some(2), cx);
    handle
        .update(cx, |app, _, _| assert_eq!(&app.panes()[..], [1, 2]))
        .unwrap();
    t.gesture(left, left, cx);
    // The far end of a wide title must activate the pane and initiate a drag.
    let title_y = crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD / 2.;
    let right_title = point(px(1000.), px(title_y));
    appearance::check_title_hover(t, right_title, cx);
    t.gesture(right_title, right_title, cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.active(), Some(2));
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    // Drop on another pane's tab bar to merge, reorder within
    // the group, then drop on the content to split again.
    t.gesture(right_title, point(px(302.), px(title_y)), cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [2]);
            assert_eq!(app.panes().members(2), [2, 1]);
        })
        .unwrap();
    t.gesture(
        point(px(310.), px(title_y)),
        point(px(678.), px(title_y)),
        cx,
    );
    handle
        .update(cx, |app, _, _| assert_eq!(app.panes().members(1), [1, 2]))
        .unwrap();
    t.drag(point(px(580.), px(title_y)), right_pane, Some(2), cx);
    t.gesture(left, left, cx);
    // More targets its own pane and exposes the same menu as right-click.
    t.click(1142., title_y, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.tab_menu_id(), Some(2));
        })
        .unwrap();
    t.click(1050., 341., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [1]);
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.active(), Some(1));
        })
        .unwrap();
    t.drag(tab2, right_pane, Some(2), cx);
    t.gesture(left, left, cx);
    t.assert_logos(true, true, cx);
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let image = win.render_to_image().unwrap();
            assert!(image.width() > 600 && image.height() > 300);
            assert!(image.pixels().any(|p| p.0[..3] == [0x78, 0xe1, 0xc1]));
        })
        .unwrap();
    fit_viewport(window, 880., 540., cx).await;
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            use alacritty_terminal::grid::Dimensions;
            assert_eq!(app.active(), Some(1));
            for tab in &app.tabs {
                assert!(tab.view.bounds.size.width < px(330.));
                let term = tab.session.grid_lock();
                let grid = crate::workspace::grid_size(tab.view.bounds.size, &app.metrics);
                assert_eq!(term.columns(), usize::from(grid.num_cols));
                assert_eq!(term.screen_lines(), usize::from(grid.num_lines));
            }
        })
        .unwrap();
    let divider = |x| point(px(x), px(256.));
    let toggle = point(px(24.), px(51.));
    let check_sidebar = |width: f32, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, win, _| {
                use alacritty_terminal::grid::Dimensions;
                assert!(app.focus.is_focused(win));
                assert_eq!(app.active(), Some(1));
                assert_eq!(&app.panes()[..], [1, 2]);
                assert_eq!(app.sidebar.hidden, width == 48.);
                assert!(app.sidebar.drag_offset.is_none());
                assert_eq!(app.tabs[0].view.bounds.left(), px(width + 16.));
                for tab in &app.tabs {
                    let cols =
                        crate::workspace::grid_size(tab.view.bounds.size, &app.metrics).num_cols;
                    assert_eq!(tab.session.grid_lock().columns(), usize::from(cols));
                }
            })
            .unwrap();
    };
    check_sidebar(184., cx);
    t.choose_layout(1, cx);
    let row_divider = |y| point(px(430.), px(y));
    let middle = (crate::workspace::geometry::TITLE + 540. - crate::workspace::geometry::FOOT) / 2.;
    t.gesture(row_divider(middle), row_divider(304.), cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(&app.panes()[..], [1, 2]);
            assert_eq!(app.active(), Some(1));
            assert!(app.focus.is_focused(win));
            assert_eq!(app.tabs[0].view.bounds.bottom().round(), px(292.));
            assert_eq!(
                app.tabs[1].view.bounds.top().round(),
                px(304. + 1. + crate::workspace::geometry::HEAD + 12.)
            );
            assert_eq!(
                app.tabs[0].view.bounds.left(),
                app.tabs[1].view.bounds.left()
            );
        })
        .unwrap();
    t.gesture(point(px(300.), px(title_y)), point(px(350.), px(410.)), cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [2, 1]);
            assert_eq!(app.active(), Some(1));
            assert_eq!(
                app.tabs[0].view.bounds.top().round(),
                px(304. + 1. + crate::workspace::geometry::HEAD + 12.)
            );
        })
        .unwrap();
    t.gesture(
        point(
            px(300.),
            px(304. + 1. + crate::workspace::geometry::HEAD / 2.),
        ),
        point(px(350.), px(190.)),
        cx,
    );
    t.choose_layout(0, cx);
    let check_split = |x: f32, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.panes().layout().zoomed(), None);
                assert_eq!(&app.panes()[..], [1, 2]);
                assert_eq!(app.tabs[0].view.bounds.right(), px(x - 16.));
                assert_eq!(app.tabs[1].view.bounds.left().round(), px(x + 17.));
            })
            .unwrap();
    };
    let double_click_tab = |x, first: usize, cx: &mut gpui::AsyncApp| {
        let position = point(px(x), px(title_y));
        window
            .update(cx, |_, win, cx| {
                for click_count in first..=first + 1 {
                    win.dispatch_event(
                        PlatformInput::MouseDown(MouseDownEvent {
                            button: MouseButton::Left,
                            position,
                            click_count,
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            button: MouseButton::Left,
                            position,
                            click_count,
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.draw(cx).clear(cx);
                }
            })
            .unwrap();
    };
    t.gesture(divider(532.), divider(620.), cx);
    check_split(620., cx);
    // Double-clicking near the tools must also work after zooming.
    let title_end = 465.;
    // A rapid second double-click can carry counts 3 and 4.
    for (id, x, restore_x, first) in [
        (2, 680., 300., 1),
        (1, title_end, title_end, 1),
        (1, title_end, title_end, 3),
        (1, 300., 300., 1),
    ] {
        double_click_tab(x, 1, cx);
        handle
            .update(cx, |app, win, _| {
                assert_eq!(&app.panes()[..], [1, 2]);
                assert_eq!(app.tabs.len(), 2);
                assert_eq!(app.active(), Some(id));
                assert_eq!(app.panes().layout().zoomed(), Some(id));
                let bounds = app.current().unwrap().view.bounds;
                assert_eq!(bounds.left(), px(200.));
                assert_eq!(bounds.right(), px(864.));
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
        double_click_tab(restore_x, first, cx);
        check_split(620., cx);
        handle
            .update(cx, |app, win, _| {
                assert_eq!(app.active(), Some(id));
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
    }
    // The toolbar restores the original divider and moves focus to its pane.
    t.click(546., title_y, cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.panes().layout().zoomed(), Some(1));
            assert_eq!(app.active(), Some(1));
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    t.click(806., title_y, cx);
    check_split(620., cx);
    t.gesture(divider(620.), divider(470.), cx);
    check_split(470., cx);
    t.gesture(divider(470.), divider(546.), cx);
    check_split(546., cx);
    check_sidebar(184., cx);
    t.gesture(divider(182.), divider(302.), cx);
    check_sidebar(304., cx);
    t.gesture(toggle, toggle, cx);
    check_sidebar(48., cx);
    t.drag(
        point(px(108.), px(title_y)),
        point(px(690.), px(210.)),
        Some(1),
        cx,
    );
    t.drag(
        point(px(543.), px(title_y)),
        point(px(170.), px(210.)),
        Some(1),
        cx,
    );
    check_sidebar(48., cx);
    t.gesture(toggle, toggle, cx);
    check_sidebar(304., cx);
    t.gesture(divider(304.), divider(820.), cx);
    check_sidebar(460., cx);
    t.gesture(divider(460.), divider(40.), cx);
    check_sidebar(168., cx);
    t.gesture(divider(168.), divider(212.), cx);
    check_sidebar(212., cx);
    let right = point(px(700.), px(216.));
    t.gesture(right, right, cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.active(), Some(2)))
        .unwrap();
    // Close belongs to the left pane even while the right pane has focus.
    let close_left = point(px(500.), px(title_y));
    t.foreground(0, None, cx).await;
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
    t.assert_logos(false, true, cx);
    t.foreground(0, Some(Agent::Claude), cx).await;
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs[0].agent, Some(Agent::Claude));
            assert_eq!(app.tabs[0].label(), "Claude Code");
            assert_eq!(app.tabs[1].agent, Some(Agent::Claude));
        })
        .unwrap();
    t.send_title(0, "Claude Code · Working", cx);
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
    t.gesture(close_left, close_left, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Tab(1)));
            assert_eq!(app.active(), Some(2));
            assert_eq!(app.tabs.len(), 2);
        })
        .unwrap();
    t.click(614., 313., cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.tabs.len(), 1))
        .unwrap();
    assert!(single == t.footer_count(cx), "关闭后终端总数未恢复");
    t.foreground(0, None, cx).await;
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
    t.assert_logos(false, false, cx);
    handle
        .update(cx, |app, win, cx| {
            assert_eq!(app.active(), Some(2));
            assert_eq!(app.tabs.len(), 1);
            assert_eq!(&app.panes()[..], [2]);
            assert_eq!(app.tabs[0].agent, None);
            assert_eq!(app.tabs[0].label(), "第二个会话");
            app.split_right(2, 2, cx);
            assert_eq!(&app.panes()[..], [2]);
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    t.file_action(88., shortcut!("o"), cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.overlays.picker.as_ref().unwrap().path,
                PROJECTS.as_str()
            );
        })
        .unwrap();
    t.press("escape", cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.picker.is_none() && app.focus.is_focused(win));
            assert_eq!(app.directory(), PROJECTS.as_str());
            assert_eq!(app.active(), Some(2));
            assert_eq!(app.tabs.len(), 1);
        })
        .unwrap();
}
