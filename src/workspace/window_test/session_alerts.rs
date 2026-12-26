use super::*;

// While the test awaits a real foreground change, the native pointer can move
// independently of the injected press. GPUI 0.3 starts a drag on displacement
// alone, even for moves with no button down.
struct SyntheticPress(AnyWindowHandle);
impl gpui::Global for SyntheticPress {}

pub(crate) fn isolate_move(
    event: &MouseMoveEvent,
    phase: gpui::DispatchPhase,
    win: &gpui::Window,
    cx: &mut gpui::App,
) {
    if phase == gpui::DispatchPhase::Capture
        && event.pressed_button.is_none()
        && cx
            .try_global::<SyntheticPress>()
            .is_some_and(|press| press.0 == win.window_handle())
    {
        cx.stop_propagation();
    }
}

// Exercise the app-side notification callback, not the system's own click.
pub(super) async fn search_and_navigation(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    handle
        .update(cx, |app, win, cx| {
            app.open_search(win, cx);
            app.commit(TMP, cx);
            app.tabs[0]
                .session
                .input(format!(" cd {TMP}\r").into_bytes());
        })
        .unwrap();
    for expected in [TMP, PROJECTS.as_str()] {
        let start = Instant::now();
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(60))
                .await;
            let ready = handle
                .update(cx, |app, _, _| {
                    let search = app.overlays.search.as_ref().unwrap();
                    assert_eq!(app.tabs.active, Some(2));
                    assert_eq!(app.project_root(), Some(PROJECTS.as_str()));
                    if app.tabs[0].cwd != expected {
                        return false;
                    }
                    assert_eq!(search.entries[0].path, expected);
                    assert_eq!(search.visible.contains(&0), expected == TMP);
                    true
                })
                .unwrap();
            if ready {
                break;
            }
            assert!(
                start.elapsed().as_secs() < 12,
                "background cwd update: {expected}"
            );
        }
        if expected == TMP {
            handle
                .update(cx, |app, _, _| {
                    app.tabs[0]
                        .session
                        .input(format!(" cd {}\r", *PROJECTS).into_bytes());
                })
                .unwrap();
        }
    }
    handle
        .update(cx, |app, win, cx| {
            app.open_from_notification(1, win, cx);
            assert!(app.overlays.search.is_none());
            assert_eq!(app.tabs.active, Some(1));
            app.set_about(true, win, cx);
            app.open_from_notification(2, win, cx);
            assert!(!app.overlays.about && app.focus.is_focused(win));
            assert_eq!(app.tabs.active, Some(2));
        })
        .unwrap();
}

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    let (right, bottom) = t.viewport(cx);
    let caption = t.caption(cx);
    let tab1 = point(px(80.), px(118.));
    // Exercise the PTY monitor with a stand-in process, without launching real clients.
    // An AI name in an ordinary window title must not change the icon.
    t.send_title(0, "Codex", cx);
    t.send_title(1, "Claude Code", cx);
    t.send_title(0, "n2n:fg:pi", cx);
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.iter().all(|tab| tab.agent.is_none()));
        })
        .unwrap();
    t.assert_logos(false, false, cx);
    for (expected, label) in [
        (Some(Agent::Pi), "Pi"),
        (None, tr!("终端 1", "Terminal 1")),
        (Some(Agent::Antigravity), "Antigravity"),
        (None, tr!("终端 1", "Terminal 1")),
        (Some(Agent::OpenCode), "OpenCode"),
        (None, tr!("终端 1", "Terminal 1")),
    ] {
        t.foreground(0, expected, cx).await;
        cx.background_executor()
            .timer(Duration::from_millis(80))
            .await;
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.tabs[0].agent, expected);
                assert_eq!(app.tabs[0].label(), label);
                assert_eq!(app.tabs[1].agent, None);
            })
            .unwrap();
    }
    // A live sidebar row can change its title and logo between press and release.
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            assert!(!cx.has_active_drag());
            cx.set_global(SyntheticPress(window));
            win.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button: MouseButton::Left,
                    position: tab1,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            // Reproduce an unrelated desktop hover beyond GPUI's drag threshold.
            win.dispatch_event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: tab1 + point(px(320.), px(100.)),
                    ..Default::default()
                }),
                cx,
            );
            assert!(
                !cx.has_active_drag(),
                "native hover stole the sidebar press"
            );
        })
        .unwrap();
    t.foreground(0, Some(Agent::Codex), cx).await;
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            cx.remove_global::<SyntheticPress>();
            assert!(!cx.has_active_drag());
            win.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button: MouseButton::Left,
                    position: tab1,
                    click_count: 1,
                    ..Default::default()
                }),
                cx,
            );
            win.draw(cx).clear(cx);
        })
        .unwrap();
    handle
        .update(cx, |app, win, _| {
            assert_eq!(
                app.tabs.active,
                Some(1),
                "sidebar click lost on agent change"
            );
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    t.press("ctrl-tab", cx);
    t.send_title(0, "⠏ 修复登录流程", cx);
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
    t.assert_logos(true, false, cx);
    t.foreground(1, Some(Agent::Claude), cx).await;
    t.send_title(1, "修复登录流程", cx);
    t.send_title(1, "Claude Code · Waiting for input", cx);
    cx.background_executor()
        .timer(Duration::from_millis(120))
        .await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs[0].label(), "⠏ 修复登录流程");
            assert_eq!(app.tabs[0].display_name(), "修复登录流程");
            assert_eq!(app.tabs[1].display_name(), "第二个会话");
            assert_eq!(app.tabs[1].label(), "第二个会话");
            assert_eq!(app.tabs[0].agent, Some(Agent::Codex));
            assert_eq!(app.tabs[1].agent, Some(Agent::Claude));
            assert_eq!(app.tabs[0].status, Status::Running);
            assert_eq!(app.tabs[1].status, Status::Waiting);
            assert_eq!(app.tabs[1].title, "修复登录流程");
        })
        .unwrap();
    // With the sidebar collapsed, the status panel still
    // lists multiple terminals with the same status.
    t.open_workspace_panel(cx);
    // Collapsing the sidebar leaves the title bar unchanged.
    t.click(290., 18., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.sidebar.hidden && app.overlays.menu.is_none())
        })
        .unwrap();
    for backdrop in [false, true] {
        dialogs::open_about(t, cx);
        t.click(580., 370., cx);
        t.press(shortcut!("n"), cx);
        handle
            .update(cx, |app, _, _| {
                assert!(app.overlays.about && app.overlays.menu.is_none());
                assert!(app.overlays.blocks_text());
                assert_eq!(app.tabs.len(), 2);
            })
            .unwrap();
        if backdrop {
            t.click(76., 18., cx);
        } else {
            t.press("escape", cx);
        }
        handle
            .update(cx, |app, win, _| {
                assert!(!app.overlays.about && app.overlays.menu.is_none());
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
    }
    // macOS has no File menu in the window. Its menu bar item uses the same shortcut.
    if !cfg!(target_os = "macos") {
        t.click(76., 18., cx);
        handle
            .update(cx, |app, _, _| {
                assert!(app.overlays.menu == Some(ui::Menu::File))
            })
            .unwrap();
        t.click(140., 86., cx);
    } else {
        t.press(shortcut!("o"), cx);
    }
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.menu.is_none() && app.overlays.picker.is_some())
        })
        .unwrap();
    t.press("escape", cx);
    t.open_workspace_panel(cx);
    t.open_root_launcher(cx);
    t.press("escape", cx);
    for (y, id) in [(118., 1), (152., 2)] {
        t.click(90., y, cx);
        handle
            .update(cx, |app, win, _| {
                assert!(!app.sidebar.hidden && app.focus.is_focused(win));
                assert_eq!(app.tabs.active, Some(id));
            })
            .unwrap();
    }
    t.open_workspace_panel(cx);
    // Running is first. Alert labels to its right depend on the available width.
    let open_running = |cx: &mut gpui::AsyncApp| {
        let counters = handle
            .update(cx, |app, win, _| app.activity_width(win))
            .unwrap();
        t.click(right - 159. + caption - counters + 20., 19., cx);
    };
    open_running(cx);
    t.click(790. + caption, 99., cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.tabs.active, Some(1));
            assert!(app.sidebar.hidden && app.focus.is_focused(win));
            app.settings.system_notifications = true;
            app.alerts.notifications.sent.clear();
        })
        .unwrap();
    for _ in 0..2 {
        t.send_title(1, "Claude Code · Done", cx);
        cx.background_executor()
            .timer(Duration::from_millis(80))
            .await;
    }
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.alerts.notifications.sent, [(2, Status::Done)]);
            app.alerts.notifications.simulate_click(2);
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(180))
        .await;
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.tabs.active, Some(2));
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    t.send_title(1, "Claude Code · Working", cx);
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
    for id in [1, 2, 1] {
        open_running(cx);
        t.click(790. + caption, if id == 1 { 99. } else { 149. }, cx);
        handle
            .update(cx, |app, _, _| assert_eq!(app.tabs.active, Some(id)))
            .unwrap();
    }
    t.send_title(1, "Claude Code · Waiting for input", cx);
    cx.background_executor()
        .timer(Duration::from_millis(80))
        .await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.alerts.notifications.sent.last(),
                Some(&(2, Status::Waiting))
            );
            assert!(app.alerts.inbox.unread() > 0);
        })
        .unwrap();
    t.click(right - 24., bottom - 11., cx);
    // New arrivals can move the top of the bottom-anchored notification list.
    let inbox_top = |cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                assert!(app.overlays.menu == Some(ui::Menu::Inbox));
                let count = app.alerts.inbox.entries().count() as f32;
                let row = f32::from(app.settings.ui_extent(50.));
                bottom - 26. - 48. - (34. + row * count).min(400.)
            })
            .unwrap()
    };
    t.click(right - 36., inbox_top(cx) + 59., cx);
    let sent = handle
        .update(cx, |app, _, _| {
            assert_eq!(app.settings.muted_dirs.len(), 1);
            app.alerts.notifications.sent.len()
        })
        .unwrap();
    t.send_title(1, "Claude Code · Done", cx);
    cx.background_executor()
        .timer(Duration::from_millis(90))
        .await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.alerts.notifications.sent.len(), sent);
            assert_eq!(
                app.alerts.inbox.entries().next().unwrap().status,
                Status::Done
            );
        })
        .unwrap();
    let top = inbox_top(cx);
    t.click(right - 36., top + 59., cx);
    t.click(right - 52., top + 24., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.alerts.inbox.unread(), 0);
            assert!(app.settings.muted_dirs.is_empty());
        })
        .unwrap();
    t.click(right - 174., top + 101., cx);
    t.send_title(1, "Claude Code · Waiting for input", cx);
    cx.background_executor()
        .timer(Duration::from_millis(90))
        .await;
    t.open_workspace_panel(cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.tabs.active, Some(2)))
        .unwrap();
    let first_label = point(px(320.), px(62.));
    t.mouse_gesture(MouseButton::Middle, first_label, first_label, cx);
    t.press(shortcut!("n"), cx);
    handle
        .update(cx, |app, win, cx| {
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Tab(1)));
            assert_eq!(app.tabs.len(), 2);
            let was_active = app.terminal_focus.active;
            app.set_window_active(false, cx);
            app.alerts.inbox.record(
                &app.tabs[1],
                true,
                &app.hosts.current().id,
                &app.settings.muted_dirs,
            );
            let unread = app.alerts.inbox.unread();
            assert!(unread > 0);
            app.open_from_notification(2, win, cx);
            app.set_window_active(true, cx);
            assert_eq!(app.alerts.inbox.unread(), unread);
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Tab(1)));
            app.set_window_active(was_active, cx);
        })
        .unwrap();
    t.press("escape", cx);
    handle
        .update(cx, |app, win, cx| {
            assert!(app.overlays.pending_close.is_none());
            // Windows closes through the notification window's WM_CLOSE.
            #[cfg(windows)]
            {
                let _ = (win, cx);
                app.alerts.notifications.simulate_close();
            }
            #[cfg(target_os = "macos")]
            {
                let _ = cx;
                crate::desktop::perform_close(win);
            }
            // GPUI on Linux offers no way to send the close request of a window manager, so
            // this does not cover the request itself.
            #[cfg(target_os = "linux")]
            assert!(!app.request_window_close(win, cx));
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(100))
        .await;
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Window))
        })
        .unwrap();
    t.press("escape", cx);
    covered_terminal(t, cx).await;
}

async fn covered_terminal(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let was_active = handle
        .update(cx, |app, _, cx| {
            let active = app.terminal_focus.active;
            app.set_window_active(true, cx);
            assert_eq!(app.tabs.active, Some(2));
            active
        })
        .unwrap();
    for (settings, title, status) in [
        (false, "Claude Code · Done", Status::Done),
        (true, "Claude Code · Waiting for input", Status::Waiting),
    ] {
        handle
            .update(cx, |app, win, cx| {
                if settings {
                    app.open_settings(win, cx);
                } else {
                    app.preview_file("/etc/hosts".into(), win, cx);
                }
                app.alerts.notifications.sent.clear();
            })
            .unwrap();
        t.send_title(1, title, cx);
        live::until(handle, cx, "covered terminal status", |app| {
            app.tabs[1].status == status
        })
        .await;
        handle
            .update(cx, |app, _, cx| {
                assert_eq!(app.alerts.notifications.sent.last(), Some(&(2, status)));
                app.set_window_active(false, cx);
                app.set_window_active(true, cx);
                assert!(app.alerts.inbox.entries().next().unwrap().unread);
            })
            .unwrap();
        t.press("escape", cx);
        live::until(handle, cx, "visible terminal marks notice read", |app| {
            !app.alerts.inbox.entries().next().unwrap().unread
        })
        .await;
    }
    handle
        .update(cx, |app, _, cx| app.set_window_active(was_active, cx))
        .unwrap();
}
