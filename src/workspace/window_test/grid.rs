use super::*;

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    let divider = |x| point(px(x), px(256.));
    let row_divider = |y| point(px(430.), px(y));
    // Missing panes start the default terminal type, which is to ask here. Canceling keeps the
    // layout, and one choice fills every pane.
    t.choose_layout(2, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                crate::workspace::LaunchTarget::Arrange(crate::panes::Arrangement::Grid)
            );
        })
        .unwrap();
    t.press("escape", cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.launcher.is_none());
            assert_eq!(app.panes().len(), 1);
        })
        .unwrap();
    t.choose_layout(2, cx);
    t.select_shell(cx);
    t.gesture(row_divider(278.), row_divider(293.), cx);
    t.gesture(divider(546.), divider(585.), cx);
    let grid = handle
        .update(cx, |app, win, _| {
            assert_eq!(app.panes().len(), 4);
            assert_eq!(app.active(), Some(app.panes()[0]));
            let bounds = |i: usize| app.tabs.get(app.panes()[i]).unwrap().view.bounds;
            assert_eq!(bounds(0).right().round(), px(575.));
            assert_eq!(bounds(0).bottom().round(), px(281.));
            assert_eq!(bounds(0).left(), bounds(2).left());
            assert_eq!(bounds(1).left(), bounds(3).left());
            assert_eq!(bounds(2).top(), bounds(3).top());
            assert!(bounds(0).bottom() < bounds(2).top());
            assert!(app.focus.is_focused(win));
            [0, 1, 2, 3].map(|i| (app.panes()[i], bounds(i)))
        })
        .unwrap();
    appearance::check_grid(handle, cx);
    // Split the inactive lower-left cell of a resized grid in place.
    t.click(489., 311., cx);
    t.select_shell(cx);
    let added = handle
        .update(cx, |app, win, _| {
            assert_eq!(app.panes().len(), 5);
            let added = app.current().unwrap();
            assert!(!grid.iter().any(|(id, _)| *id == added.id));
            for (id, bounds) in [grid[0], grid[1], grid[3]] {
                assert_eq!(app.tabs.get(id).unwrap().view.bounds, bounds);
            }
            let (source, old) = grid[2];
            let left = app.tabs.get(source).unwrap().view.bounds;
            let right = added.view.bounds;
            assert_eq!(left.left(), old.left());
            assert!((right.right() - old.right()).abs() < px(0.01));
            assert!(left.right() < right.left());
            assert!((left.size.width - right.size.width).abs() <= px(2.));
            for half in [left, right] {
                assert_eq!(half.top(), old.top());
                assert_eq!(half.bottom(), old.bottom());
            }
            assert!(app.focus.is_focused(win));
            added.id
        })
        .unwrap();
    // Closing just the new terminal must restore the original cell.
    t.click(547., 311., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(!app.tabs.contains(added));
            assert_eq!(&app.panes()[..], grid.map(|(id, _)| id));
            assert_eq!(app.active(), Some(grid[2].0));
            for (id, bounds) in grid {
                assert_eq!(app.tabs.get(id).unwrap().view.bounds, bounds);
            }
        })
        .unwrap();
    // With two tabs the same button must reuse the selected terminal.
    t.new_shell(cx);
    let existing = handle
        .update(cx, |app, _, _| {
            assert_eq!(app.panes().len(), 4);
            assert_eq!(app.tabs.len(), 5);
            app.active().unwrap()
        })
        .unwrap();
    t.click(489., 311., cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.tabs.len(), 5);
            assert_eq!(app.panes().len(), 5);
            assert_eq!(app.panes()[2], grid[2].0);
            assert_eq!(app.panes()[3], existing);
            assert_eq!(app.active(), Some(existing));
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    t.click(547., 311., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.len(), 4);
            assert_eq!(app.active(), Some(grid[2].0));
            assert_eq!(&app.panes()[..], grid.map(|(id, _)| id));
        })
        .unwrap();
    t.click(710., 431., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.active(), Some(app.panes()[3]))
        })
        .unwrap();
    // Handle the initial switch from mouse to keyboard
    // separately because GPUI refreshes hover styles.
    t.press("ctrl-tab", cx);
    window
        .update(cx, |_, win, cx| win.simulate_next_frame(cx))
        .unwrap();
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    // Even with output in all four panes, repeated switches
    // must not paint the old focus before key dispatch.
    let expected = handle
        .update(cx, |app, win, cx| {
            use alacritty_terminal::vte::ansi::Processor;
            for i in 0..app.panes().len() {
                let id = app.panes()[i];
                let index = app.tabs.index_of(id).unwrap();
                let tab = &app.tabs[index];
                let mut parser: Processor = Processor::new();
                parser.advance(&mut *tab.session.grid_lock(), b"\x1b]2;refresh\x07");
                assert!(app.refresh_tab(index, win, cx));
            }
            assert!(app.frame.pending && app.frame.dirty);
            let i = app
                .tabs
                .iter()
                .position(|t| Some(t.id) == app.active())
                .unwrap();
            app.tabs[(i + 1) % app.tabs.len()].id
        })
        .unwrap();
    window
        .update(cx, |_, win, cx| {
            assert!(win.dispatch_keystroke(Keystroke::parse("ctrl-tab").unwrap(), cx));
        })
        .unwrap();
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.active(), Some(expected));
            assert!(app.focus.is_focused(win));
            assert!(app.frame.dirty, "按键分发前发生了多余绘制");
        })
        .unwrap();
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            win.simulate_next_frame(cx);
        })
        .unwrap();
    handle
        .update(cx, |app, win, _| {
            assert!(!app.frame.pending && !app.frame.dirty);
            for tab in &mut app.tabs {
                tab.title = format!("test@host:/{}", "w".repeat(tab.id));
            }
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    // Repeated switches may reuse unchanged toolbars. The
    // footer must show the active terminal's path immediately.
    let footer = |cx: &mut gpui::AsyncApp| {
        window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let scale = image.height() as f32 / f32::from(win.viewport_size().height);
                let y = image.height() - (21. * scale) as u32;
                image
                    .rows()
                    .skip(y as usize)
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    let first = footer(cx);
    assert!(first == footer(cx));
    for _ in 0..3 {
        t.press("ctrl-tab", cx);
        assert!(first != footer(cx));
    }
    t.press("ctrl-tab", cx);
    assert!(first == footer(cx));
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.active(), Some(expected));
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    // Pin a tab in a real four-pane window. A bulk close should
    // keep only that tab and the one selected by right-click.
    let first_label = point(px(260.), px(51.));
    let second_label = point(px(625.), px(51.));
    let keep = handle
        .update(cx, |app, _, _| (app.panes()[0], app.panes()[1]))
        .unwrap();
    t.mouse_gesture(MouseButton::Right, first_label, first_label, cx);
    t.click(300., 101., cx);
    t.mouse_gesture(MouseButton::Right, second_label, second_label, cx);
    t.click(675., 389., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.is_pinned(keep.0));
            assert_eq!(
                app.overlays.pending_close,
                Some(CloseTarget::Others(keep.1))
            );
        })
        .unwrap();
    t.click(625., 326., cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(&app.panes()[..], [keep.0, keep.1]);
            assert_eq!(app.active(), Some(keep.1));
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    // Enough panes for the arrangement: nothing to start, so nothing to ask.
    t.choose_layout(1, cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.launcher.is_none());
            assert_eq!(&app.panes()[..], [keep.0, keep.1]);
        })
        .unwrap();
    t.open_explorer(cx);
    let (count, root, width) = handle
        .update(cx, |app, win, _| {
            (
                app.tabs.len(),
                app.project_root().unwrap().to_owned(),
                app.pane_area(win).left,
            )
        })
        .unwrap();
    t.click(width - 60., 55., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.len(), count);
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                crate::workspace::LaunchTarget::Workspace(root.clone())
            );
        })
        .unwrap();
    t.click(width - 100., 122., cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.launcher.is_none());
            assert!(app.sidebar.tree.is_some());
            assert_eq!(app.tabs.len(), count + 1);
            assert_eq!(app.current().unwrap().directory, root);
            assert_eq!(app.current().unwrap().cwd, root);
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    // Splitting from a tab that was never shown asks next to the pane that holds it.
    let (hidden, shown) = handle
        .update(cx, |app, _, cx| {
            let mut launch = || {
                app.launch_at(root.clone(), None, None, cx);
                app.active().unwrap()
            };
            (launch(), launch())
        })
        .unwrap();
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    handle
        .update(cx, |app, win, cx| {
            app.split_in_direction(hidden, true, win, cx);
            let (target, anchor) = app.overlays.launcher.as_ref().unwrap();
            assert_eq!(
                *target,
                crate::workspace::LaunchTarget::Split {
                    id: hidden,
                    down: true
                }
            );
            let pane = app.tabs.get(shown).unwrap().view.bounds;
            assert_eq!(anchor.origin, pane.top_right());
        })
        .unwrap();

    t.press("escape", cx);
    t.choose_layout(0, cx);
    fit_viewport(window, 670., 500., cx).await;
    let rightmost = handle
        .update(cx, |app, win, cx| {
            app.resize_sidebar(px(184.), win);
            let mut id = *app.panes().last().unwrap();
            for _ in 0..3 {
                app.split_with(id, false, None, cx);
                id = app.active().unwrap();
            }
            id
        })
        .unwrap();
    t.click(
        655.,
        crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD / 2.,
        cx,
    );
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.tab_menu_id(), Some(rightmost));
        })
        .unwrap();
}
