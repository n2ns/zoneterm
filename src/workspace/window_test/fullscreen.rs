use super::*;
use gpui::WindowHandle;

pub(super) async fn round_trip(
    handle: WindowHandle<Workspace>,
    press: &impl Fn(&'static str, &mut gpui::AsyncApp),
    click: &impl Fn(f32, f32, &mut gpui::AsyncApp),
    cx: &mut gpui::AsyncApp,
) {
    let window: AnyWindowHandle = handle.into();
    let t = Desktop { handle, window };
    // A collapsed sidebar should still reveal the full workspace temporarily.
    t.open_workspace_panel(cx);
    window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    let (display, screen, original, terminal) = handle
        .update(cx, |app, win, cx| {
            let monitor = win.display(cx).unwrap();
            assert!(!win.is_fullscreen() && !app.fullscreen());
            let mut screen = monitor.bounds().size;
            // On Wayland, GPUI measures displays with the next whole scale factor.
            if cx.compositor_name() == "Wayland" {
                let scale = win.scale_factor();
                screen = screen.map(|length| (length * (scale.ceil() / scale)).round());
            }
            (
                monitor.id(),
                screen,
                win.viewport_size(),
                app.current().unwrap().view.bounds,
            )
        })
        .unwrap();
    for (enabled, expected) in [(true, screen), (false, original)] {
        // It works over a dialog too.
        handle
            .update(cx, |app, win, cx| app.set_about(true, win, cx))
            .unwrap();
        // macOS gives F11 to the desktop.
        press(
            if cfg!(target_os = "macos") {
                "cmd-enter"
            } else {
                "f11"
            },
            cx,
        );
        // Windows posts the native transition and the viewport resize separately.
        let start = Instant::now();
        let full = loop {
            cx.background_executor()
                .timer(Duration::from_millis(20))
                .await;
            let (native, viewport) = window
                .update(cx, |_, win, cx| {
                    win.draw(cx).clear(cx);
                    (win.is_fullscreen(), win.viewport_size())
                })
                .unwrap();
            // macOS keeps a full-screen window below the camera housing.
            let fits = viewport.width == expected.width
                && if enabled && cfg!(target_os = "macos") {
                    (expected.height - px(40.)..=expected.height).contains(&viewport.height)
                } else {
                    viewport.height == expected.height
                };
            if native == enabled && fits {
                break viewport;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "expected fullscreen={enabled} {expected:?}, got {native} {viewport:?}"
            );
        };
        let bounds = handle
            .update(cx, |app, win, cx| {
                assert!(app.overlays.about);
                app.set_about(false, win, cx);
                assert_eq!(win.display(cx).unwrap().id(), display);
                // macOS keeps the title bar and sidebar in full screen.
                assert_eq!(app.fullscreen(), enabled && !cfg!(target_os = "macos"));
                assert!(app.sidebar.hidden && app.settings.sidebar_hidden);
                assert!(app.focus.is_focused(win));
                assert_eq!(app.active(), Some(2));
                assert_eq!(app.panes().members(2), [1, 2]);
                app.current().unwrap().view.bounds
            })
            .unwrap();
        if !enabled {
            assert_eq!(bounds, terminal);
            continue;
        }
        // The edge overlays below do not exist on macOS.
        if cfg!(target_os = "macos") {
            assert!(bounds.size.width > terminal.size.width);
            assert!(bounds.size.height > terminal.size.height);
            // AppKit ignores a toggle until its full-screen animation has finished.
            cx.background_executor().timer(Duration::from_secs(1)).await;
            continue;
        }
        assert_eq!(bounds.left(), px(16.));
        assert_eq!(bounds.top(), px(crate::workspace::geometry::HEAD + 12.));
        assert!(
            (full.height - bounds.bottom() - px(crate::workspace::geometry::FOOT + 12.)).abs()
                < px(1.)
        );
        for (offset, menu) in [
            (82., Some(crate::workspace::Menu::Terminals)),
            (17., Some(crate::workspace::Menu::Inbox)),
            (17., None),
        ] {
            click(
                f32::from(full.width) - offset,
                f32::from(full.height) - 11.,
                cx,
            );
            handle
                .update(cx, |app, _, _| {
                    assert!(app.overlays.menu == menu);
                    assert!(!app.fullscreen_titlebar_visible());
                    assert_eq!(app.current().unwrap().view.bounds, bounds);
                })
                .unwrap();
        }
        let move_pointer = |x, y, cx: &mut gpui::AsyncApp| {
            window
                .update(cx, |_, win, cx| {
                    win.dispatch_event(
                        PlatformInput::MouseMove(MouseMoveEvent {
                            position: point(px(x), px(y)),
                            ..Default::default()
                        }),
                        cx,
                    );
                    win.draw(cx).clear(cx);
                })
                .unwrap();
        };
        // The layout button is hidden, so a click where it would be closes the menu.
        click(
            f32::from(full.width) - 82.,
            f32::from(full.height) - 11.,
            cx,
        );
        click(
            24.,
            f32::from(full.height) - ui::sidebar::LAYOUT_FROM_BOTTOM + 10.,
            cx,
        );
        handle
            .update(cx, |app, _, _| assert!(app.overlays.menu.is_none()))
            .unwrap();
        // Settings replaces the edge panel. Its categories stay visible away from the edge.
        move_pointer(1., 150., cx);
        t.open_explorer(cx);
        handle
            .update(cx, |app, _, _| {
                assert!(app.sidebar.tree.is_some() && app.fullscreen_sidebar_visible());
            })
            .unwrap();

        t.open_settings(cx);
        move_pointer(420., 150., cx);
        click(82., 182., cx);
        handle
            .update(cx, |app, _, _| {
                let page = app.overlays.preferences.as_ref().unwrap();
                assert!(page.section == crate::workspace::preferences::page::Section::Fonts);
                assert!(!app.fullscreen_sidebar_visible());
                assert!(app.sidebar.hidden && app.settings.sidebar_hidden);
            })
            .unwrap();
        press("escape", cx);
        window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
        handle
            .update(cx, |app, _, _| {
                assert!(app.overlays.preferences.is_none() && !app.fullscreen_sidebar_visible());
                assert!(app.sidebar.tree.is_some() && app.settings.sidebar_hidden);
            })
            .unwrap();
        // Both reselecting the same panel and switching panels should reveal it only temporarily.
        for files in [true, false] {
            move_pointer(1., 150., cx);
            t.open_settings(cx);
            if files {
                t.open_explorer(cx);
            } else {
                t.open_workspace_panel(cx);
            }
            handle
                .update(cx, |app, win, _| {
                    assert!(app.overlays.preferences.is_none() && app.fullscreen_sidebar_visible());
                    assert_eq!(app.sidebar.tree.is_some(), files);
                    assert!(app.sidebar.hidden && app.settings.sidebar_hidden);
                    assert!(app.focus.is_focused(win));
                    assert_eq!(app.current().unwrap().view.bounds, bounds);
                })
                .unwrap();
            move_pointer(420., 150., cx);
            handle
                .update(cx, |app, _, _| assert!(!app.fullscreen_sidebar_visible()))
                .unwrap();
        }
        // Neither edge overlay should resize the terminal underneath it.
        for (x, y, title, sidebar) in [
            (110., 100., false, false),
            (110., 1., true, false),
            (110., 18., true, false),
            (110., 100., false, false),
            (1., 150., false, true),
            (120., 150., false, true),
            (420., 150., false, false),
            (120., 150., false, false),
        ] {
            move_pointer(x, y, cx);
            handle
                .update(cx, |app, _, _| {
                    assert_eq!(
                        (
                            app.fullscreen_titlebar_visible(),
                            app.fullscreen_sidebar_visible()
                        ),
                        (title, sidebar),
                        "pointer ({x}, {y})"
                    );
                    if sidebar {
                        assert!(app.scroll.bounds_for_item(1).unwrap().size.width > px(120.));
                    }
                    assert_eq!(app.current().unwrap().view.bounds, bounds);
                })
                .unwrap();
        }
    }
    t.open_workspace_panel(cx);
}
