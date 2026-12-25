use super::*;

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    // The centered search box shrinks at the narrower viewport.
    // Neither arrow should cycle terminals in a single workspace.
    t.workspace_arrow(false, Some(2), cx);
    t.workspace_arrow(true, Some(2), cx);
    let tab2 = point(px(80.), px(152.));
    let right_pane = point(px(1020.), px(276.));
    let tab1 = point(px(80.), px(118.));
    for id in [1, 2] {
        t.press("ctrl-tab", cx);
        handle
            .update(cx, |app, _, _| assert_eq!(app.tabs.active, Some(id)))
            .unwrap();
    }
    t.gesture(tab1, point(px(85.), px(120.)), cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.tabs.active, Some(1));
            assert!(app.text.edit.is_none());
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    t.press("a", cx);
    let start = Instant::now();
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(60))
            .await;
        let echoed = handle
            .update(cx, |app, _, _| {
                assert_eq!(app.tabs.active, Some(1));
                let tab = app.current().unwrap();
                let term = tab.session.grid_lock();
                let p = term.grid().cursor.point;
                // The final echo should reach the paint
                // cache without an explicit draw call.
                let Some(column) = p.column.0.checked_sub(1) else {
                    return false;
                };
                term.grid()[p.line][alacritty_terminal::index::Column(column)].c == 'a'
                    && tab.view.frame.painted_char(p.line.0 as usize, column) == Some('a')
            })
            .unwrap();
        if echoed {
            break;
        }
        assert!(start.elapsed().as_secs() < 10, "no keyboard echo");
    }
    t.press("backspace", cx);
    handle.update(cx, |app, _, cx| app.begin_edit(cx)).unwrap();
    let body = point(px(380.), px(216.));
    t.gesture(body, body, cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.text.edit.is_none() && app.focus.is_focused(win));
        })
        .unwrap();
    t.gesture(tab2, tab2, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [2]);
            assert_eq!(app.tabs.active, Some(2));
        })
        .unwrap();
    assert!(
        t.pointer(MouseButton::Left, tab2, right_pane, true, true, cx)
            .is_some()
    );
    // Releasing over empty sidebar space, the title bar
    // or outside the window must not split a pane.
    for end in [
        point(px(80.), px(600.)),
        point(px(520.), px(18.)),
        point(px(-12.), px(200.)),
    ] {
        t.drag(tab2, end, None, cx);
    }
    handle
        .update(cx, |app, _, _| assert_eq!(&app.panes()[..], [2]))
        .unwrap();
    // Losing mouse capture can hide MouseUp. The next move
    // or click after release must cancel the stale drag.
    for click in [false, true] {
        window
            .update(cx, |_, win, cx| {
                let down = |position| {
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Left,
                        click_count: 1,
                        position,
                        ..Default::default()
                    })
                };
                win.dispatch_event(down(tab2), cx);
                for position in [tab2 + point(px(6.), px(0.)), right_pane] {
                    win.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position,
                            pressed_button: Some(MouseButton::Left),
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.draw(cx).clear(cx);
                }
                assert!(cx.has_active_drag());
                let position = point(px(80.), px(600.));
                if click {
                    win.dispatch_event(down(position), cx);
                } else {
                    win.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position,
                            ..Default::default()
                        }),
                        cx,
                    );
                }
                win.draw(cx).clear(cx);
                assert!(!cx.has_active_drag(), "stuck drag, next click={click}");
                if click {
                    win.dispatch_event(
                        PlatformInput::MouseUp(MouseUpEvent {
                            button: MouseButton::Left,
                            position: right_pane,
                            click_count: 1,
                            ..Default::default()
                        }),
                        cx,
                    );
                }
            })
            .unwrap();
        handle
            .update(cx, |app, _, _| {
                assert!(app.pointer.drag.is_none());
                assert_eq!(&app.panes()[..], [2]);
            })
            .unwrap();
    }
    t.drag(tab2, right_pane, Some(2), cx);
    t.drag(tab2, right_pane, None, cx);
    t.press("ctrl-tab", cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [1, 2]);
            assert_eq!(app.tabs.active, Some(1));
        })
        .unwrap();
    t.press("ctrl-tab", cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(&app.panes()[..], [1, 2]);
            assert_eq!(app.tabs.active, Some(2));
            let left = app.tabs[0].view.bounds;
            let right = app.tabs[1].view.bounds;
            assert!(left.right() <= right.left() && right.size.width > px(300.));
        })
        .unwrap();
    t.assert_logos(false, false, cx);
}
