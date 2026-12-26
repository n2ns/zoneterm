//! The two sizes of the dialogs, at several display scales and window sizes.
use super::*;
use crate::workspace::{
    handoff::Handoff,
    ssh::{HostPicker, Prompt},
};
use zoneterm_engine::host::ssh::{Kind, Question};

/// What Windows sends when the window reaches a monitor with another scale.
#[cfg(windows)]
fn set_scale(t: Desktop, scale: f32, cx: &mut gpui::AsyncApp) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::{GetWindowRect, SendMessageW, WM_DPICHANGED},
    };
    let hwnd = t
        .window
        .update(cx, |_, win, _| {
            let handle = HasWindowHandle::window_handle(win).unwrap().as_raw();
            let RawWindowHandle::Win32(raw) = handle else {
                panic!()
            };
            raw.hwnd.get() as HWND
        })
        .unwrap();
    let dpi = (96. * scale) as usize;
    let mut rect = RECT::default();
    // SAFETY: The window belongs to this thread and the rectangle outlives both calls.
    unsafe {
        assert_ne!(GetWindowRect(hwnd, &mut rect), 0);
        SendMessageW(
            hwnd,
            WM_DPICHANGED,
            dpi | dpi << 16,
            &raw const rect as isize,
        );
    }
}

fn large(t: Desktop, name: &str, cx: &mut gpui::AsyncApp) {
    t.handle
        .update(cx, |app, _, cx| {
            app.overlays.picker = None;
            app.overlays.hosts = None;
            app.overlays.handoff = None;
            match name {
                "folder" => app.browse_host(app.hosts.own().id.clone(), cx),
                "hosts" => {
                    let host = vec!["short.invalid".to_owned(), "192.0.2.1".into()];
                    app.overlays.hosts = Some(HostPicker::of(vec![host; 30]));
                }
                _ => {
                    let tab = app.current().unwrap();
                    app.overlays.handoff = Some(Handoff {
                        source: tab.id,
                        directory: tab.cwd.clone(),
                        text: "text to hand off\n".repeat(60).into(),
                        agent: zoneterm_engine::ai::Agent::Claude,
                        target: None,
                    });
                }
            }
            cx.notify();
        })
        .unwrap();
}

/// Open the dialog or popup `name`.
fn open(t: Desktop, name: &str, cx: &mut gpui::AsyncApp) {
    if matches!(name, "folder" | "hosts" | "handoff") {
        return large(t, name, cx);
    }
    t.handle
        .update(cx, |app, win, cx| {
            match name {
                "about" => app.set_about(true, win, cx),
                "approval" => {
                    app.settings.auto_allow.clear();
                    app.overlays.approval = true;
                }
                "close" => app.ask_close(crate::CloseTarget::Window),
                "login" => {
                    let kind = Kind::Notice("Welcome".into());
                    app.overlays.prompt = Some(Prompt {
                        question: Question::new("dev", kind, None).0,
                        text: Default::default(),
                        scroll: Default::default(),
                        grip: Default::default(),
                    });
                }
                "search" => app.open_search(win, cx),
                "launcher" => {
                    let button = gpui::Bounds::new(point(px(400.), px(60.)), Default::default());
                    let target = crate::workspace::LaunchTarget::Current(HOME.clone());
                    app.open_launcher(target, button, win, cx);
                }
                "tab" => {
                    let id = app.active().unwrap();
                    app.show_tab_menu(id, point(px(500.), px(200.)), win, cx);
                }
                _ => {
                    app.browse_host(app.hosts.own().id.clone(), cx);
                    app.choose_picker_host(true, cx);
                }
            }
            cx.notify();
        })
        .unwrap();
}

/// Whether anything is open, and whether that is the list of hosts in the folder picker.
fn opened(t: Desktop, cx: &mut gpui::AsyncApp) -> (bool, bool) {
    t.handle
        .update(cx, |app, win, _| {
            assert!(app.focus.is_focused(win));
            let overlays = &app.overlays;
            let picker = overlays.picker.as_ref();
            let list = picker.is_some_and(|picker| picker.choosing_host);
            (overlays.blocks_chrome() || overlays.search.is_some(), list)
        })
        .unwrap()
}

/// Click one of the two buttons.
pub(super) fn answer_approval(t: Desktop, allow: bool, cx: &mut gpui::AsyncApp) {
    let corner = close_button(t, "approval", cx);
    let offset = if allow { 185. } else { 60. };
    // The dialog is centered, and its close button is 31 pixels below the top.
    let button = point(
        corner.x + px(36. - offset),
        px(t.viewport(cx).1) - (corner.y - px(31.)) - px(39.),
    );
    t.gesture(button, button, cx);
}

/// Only a button decides. A client that already has a setting keeps it.
fn approval(t: Desktop, cx: &mut gpui::AsyncApp) {
    use zoneterm_engine::ai::Agent;
    t.handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.undecided_approvals().count(), Agent::ALL.len());
        })
        .unwrap();
    for allow in [false, true] {
        open(t, "approval", cx);
        t.handle
            .update(cx, |app, _, _| {
                let pi = Agent::Pi.command().to_owned();
                app.settings.auto_allow.insert(pi, !allow);
            })
            .unwrap();
        answer_approval(t, allow, cx);
        assert_eq!(opened(t, cx), (false, false), "{allow}");
        t.handle
            .update(cx, |app, _, _| {
                for agent in Agent::ALL {
                    let expected = allow != (agent == Agent::Pi);
                    assert_eq!(app.settings.auto_allow(agent), expected, "{agent:?}");
                }
                assert_eq!(app.settings.undecided_approvals().count(), 0);
                app.settings.auto_allow.clear();
                app.settings.decide_approvals(true);
            })
            .unwrap();
    }
}

/// Every dialog and popup closes in the same ways.
fn closing(t: Desktop, cx: &mut gpui::AsyncApp) {
    let outside = point(px(1090.), px(690.));
    let press = |button, click_count, cx: &mut gpui::AsyncApp| {
        t.window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let down = MouseDownEvent {
                    button,
                    position: outside,
                    click_count,
                    ..Default::default()
                };
                win.dispatch_event(PlatformInput::MouseDown(down), cx);
                let up = MouseUpEvent {
                    button,
                    position: outside,
                    click_count,
                    ..Default::default()
                };
                win.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
    };
    let clear = |cx: &mut gpui::AsyncApp| {
        t.handle
            .update(cx, |app, _, _| app.overlays = Default::default())
            .unwrap();
    };
    for name in [
        "folder", "hosts", "handoff", "about", "close", "login", "approval",
    ] {
        for way in ["outside", "escape", "button"] {
            clear(cx);
            open(t, name, cx);
            // The second click of the double click that opened it.
            press(MouseButton::Left, 2, cx);
            press(MouseButton::Right, 1, cx);
            assert_eq!(opened(t, cx), (true, false), "{name}");
            match way {
                "outside" => press(MouseButton::Left, 1, cx),
                "escape" => t.press("escape", cx),
                _ => {
                    let corner = close_button(t, name, cx);
                    t.gesture(corner, corner, cx);
                }
            }
            assert_eq!(opened(t, cx), (false, false), "{name} {way}");
        }
    }
    approval(t, cx);
    for name in ["search", "launcher", "tab", "picker hosts"] {
        for button in [MouseButton::Left, MouseButton::Right] {
            clear(cx);
            open(t, name, cx);
            let list = name == "picker hosts";
            press(button, 2, cx);
            assert_eq!(opened(t, cx), (true, list), "{name}");
            press(button, 1, cx);
            // The folder picker below its list of hosts stays.
            assert_eq!(opened(t, cx), (list, false), "{name} {button:?}");
        }
    }
    clear(cx);
    // Nor does that second click choose something that opened under the mouse.
    for name in ["search", "tab"] {
        clear(cx);
        open(t, name, cx);
        let entry = t
            .window
            .update(cx, |_, win, _| match name {
                "search" => point(
                    win.viewport_size().width / 2.,
                    px(crate::workspace::geometry::TITLE + 80.),
                ),
                _ => point(px(540.), px(220.)),
            })
            .unwrap();
        for y in [0., 30., 60., 90., 120., 150.] {
            recent::click(t, entry + point(px(0.), px(y)), 2, cx);
            assert_eq!(opened(t, cx), (true, false), "{name} {y}");
        }
        // The same places react to a click of their own.
        for y in [0., 30.] {
            if opened(t, cx).0 {
                recent::click(t, entry + point(px(0.), px(y)), 1, cx);
            }
        }
        assert_eq!(opened(t, cx), (false, false), "{name}");
        t.handle
            .update(cx, |app, _, _| app.text.edit = None)
            .unwrap();
    }
    clear(cx);
    // A key closes an open menu and goes no further, unless it is a shortcut.
    for (key, find) in [("a", false), ("escape", false), (shortcut!("f"), true)] {
        t.handle
            .update(cx, |app, win, cx| {
                app.toggle_menu(crate::workspace::Menu::File, win, cx);
                assert!(app.overlays.menu.is_some());
            })
            .unwrap();
        t.press(key, cx);
        t.handle
            .update(cx, |app, _, _| {
                assert!(app.overlays.menu.is_none(), "{key}");
                assert_eq!(app.overlays.find.is_some(), find, "{key}");
            })
            .unwrap();
    }
    clear(cx);
    open(t, "launcher", cx);
    t.press("a", cx);
    assert_eq!(opened(t, cx), (false, false));
}

pub(super) fn open_about(t: Desktop, cx: &mut gpui::AsyncApp) {
    // macOS opens About from the system menu bar.
    if !cfg!(target_os = "macos") {
        t.click(244., 18., cx);
        t.click(280., 260., cx);
    } else {
        t.handle
            .update(cx, |app, win, cx| app.set_about(true, win, cx))
            .unwrap();
    }
    t.handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.about && app.overlays.menu.is_none());
        })
        .unwrap();
}

/// The middle of the button in the upper right corner of a dialog.
pub(super) fn close_button(t: Desktop, name: &str, cx: &mut gpui::AsyncApp) -> gpui::Point<Pixels> {
    t.window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    t.handle
        .update(cx, |app, win, _| {
            let window = win.viewport_size();
            let image = win.render_to_image().unwrap();
            let scale = win.scale_factor();
            let (width, inset) = match name {
                "folder" | "hosts" | "handoff" => (app.dialog_size(win).width, 18.),
                "about" => (app.settings.ui_extent(480.), 8.),
                _ => (app.settings.ui_extent(480.), 22.),
            };
            // The dialog is the only thing with this color right of the middle.
            let [_, panel @ ..] = app.ink().color(crate::theme::PANEL).to_be_bytes();
            let right = (window.width + width) / 2.;
            let x = (f32::from(right - px(4.)) * scale) as u32;
            let top = (0..image.height()).find(|&y| image.get_pixel(x, y).0[..3] == panel);
            let top = px(top.expect(name) as f32 / scale);
            let middle = if name == "folder" { 25. } else { inset + 14. };
            // The first row that shows the panel at this column is below its round corner.
            point(right - px(inset + 14.), top + px(middle - 5.))
        })
        .unwrap()
}

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    fit_viewport(t.window, 1160., 740., cx).await;
    closing(t, cx);
    #[cfg(windows)]
    let scales = [1., 1.5, 2.];
    #[cfg(not(windows))]
    let scales = [t.window.update(cx, |_, win, _| win.scale_factor()).unwrap()];
    let original = t.window.update(cx, |_, win, _| win.scale_factor()).unwrap();
    for scale in scales {
        #[cfg(windows)]
        set_scale(t, scale, cx);
        for viewport in [size(px(1160.), px(740.)), size(px(670.), px(360.))] {
            fit_viewport(t.window, viewport.width.into(), viewport.height.into(), cx).await;
            let read = |cx: &mut gpui::AsyncApp| {
                t.handle
                    .update(cx, |app, win, _| {
                        assert_eq!(win.scale_factor(), scale);
                        (app.dialog_size(win), app.settings.picker_size)
                    })
                    .unwrap()
            };
            // Each large dialog has the same size, and its corner resizes all of them.
            for name in ["folder", "hosts", "handoff"] {
                t.handle
                    .update(cx, |app, _, _| app.settings.picker_size = None)
                    .unwrap();
                large(t, name, cx);
                let (before, _) = read(cx);
                let expected = size(px(752. * 16. / 14.), px(484.));
                assert!(
                    (before.width - expected.width.min(viewport.width - px(44.))).abs() < px(1.)
                );
                assert_eq!(
                    before.height,
                    expected.height.min(viewport.height - px(48.))
                );
                let corner = point(
                    viewport.width + before.width,
                    viewport.height + before.height,
                ) / 2.
                    - point(px(8.), px(8.));
                let moved = corner - point(px(30.), px(6.));
                t.gesture(corner, moved, cx);
                let (after, saved) = read(cx);
                assert_eq!(saved, Some(after), "{name} {scale} {viewport:?}");
                assert!((before.width - after.width - px(60.)).abs() < px(1.));
                assert!((before.height - after.height - px(12.)).abs() < px(1.));
            }
            t.handle
                .update(cx, |app, _, _| {
                    app.settings.picker_size = None;
                    app.overlays.handoff = None;
                })
                .unwrap();
            // The buttons of the small dialogs are at the same place across the window. They stay
            // in view with more text than the window has room for.
            let right = viewport.width / 2. + px(480. * 16. / 14. / 2. - 60.);
            for lines in [1, 60] {
                let kind = Kind::Notice("line\n".repeat(lines).trim_end().into());
                let (question, answer) = Question::new("dev", kind, None);
                let scroll = gpui::ScrollHandle::new();
                t.handle
                    .update(cx, |app, _, cx| {
                        let text = Default::default();
                        app.overlays.prompt = Some(Prompt {
                            question,
                            text,
                            scroll: scroll.clone(),
                            grip: Default::default(),
                        });
                        cx.notify();
                    })
                    .unwrap();
                let height = if lines == 1 {
                    // Title, text and buttons with the space between and around them.
                    px(166.)
                } else {
                    viewport.height - px(44.)
                };
                let button = point(right, (viewport.height + height) / 2. - px(39.));
                t.gesture(button, button, cx);
                assert_eq!(scroll.max_offset().y > px(0.), lines == 60);
                assert!(answer.try_recv().is_ok(), "{lines} {scale} {viewport:?}");
            }
        }
    }
    #[cfg(windows)]
    set_scale(t, original, cx);
    #[cfg(not(windows))]
    let _ = original;
    fit_viewport(t.window, 1160., 740., cx).await;
    // The shell already owns the PTY but the window can still show its previous AI client.
    let agent = zoneterm_engine::ai::Agent::Claude;
    live::until(t.handle, cx, "a shell that takes pasted text", |app| {
        let mode = app.current().unwrap().session.mode();
        mode.contains(alacritty_terminal::term::TermMode::BRACKETED_PASTE)
    })
    .await;
    let index = t
        .handle
        .update(cx, |app, _, _| {
            app.tabs.index_of(app.active().unwrap()).unwrap()
        })
        .unwrap();
    // The second click of a double click belongs to the previous step. macOS counts
    // a slow click as zero.
    for (count, open) in [(1, true), (2, true), (0, false)] {
        if count == 2 {
            t.foreground(index, Some(agent), cx).await;
            t.handle
                .update(cx, |app, _, _| {
                    let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
                    parser.advance(&mut *app.tabs[index].session.grid_lock(), b"\x1b[?2004h");
                })
                .unwrap();
        }
        let button = t
            .handle
            .update(cx, |app, win, cx| {
                let id = app.active().unwrap();
                let tab = app.tabs.get_mut(id).unwrap();
                if count == 1 {
                    tab.agent = Some(agent);
                }
                tab.status = Status::Idle;
                app.overlays.handoff = Some(Handoff {
                    source: usize::MAX,
                    directory: HOME.clone(),
                    text: "handoff".into(),
                    agent,
                    target: Some(id),
                });
                cx.notify();
                let (window, dialog) = (win.viewport_size(), app.dialog_size(win));
                let corner = point(window.width + dialog.width, window.height + dialog.height) / 2.;
                corner - point(px(60.), px(36.))
            })
            .unwrap();
        recent::click(t, button, count, cx);
        t.handle
            .update(cx, |app, win, cx| {
                assert_eq!(app.overlays.handoff.is_some(), open, "{count}");
                if count == 1 {
                    app.tabs[index].agent = None;
                    app.cancel_handoff(win, cx);
                }
            })
            .unwrap();
    }
    t.foreground(index, None, cx).await;
}
