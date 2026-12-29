use super::*;

/// Where the start page, its cards and its recent folders are.
fn start_page(t: Desktop, cx: &mut gpui::AsyncApp) -> [gpui::Bounds<Pixels>; 3] {
    t.window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    ui::home::CONTENT.get()
}

pub(super) fn move_to(t: Desktop, position: gpui::Point<Pixels>, cx: &mut gpui::AsyncApp) {
    t.window
        .update(cx, |_, win, cx| {
            let position = gpui::MouseMoveEvent {
                position,
                ..Default::default()
            };
            win.dispatch_event(PlatformInput::MouseMove(position), cx);
            win.draw(cx).clear(cx);
        })
        .unwrap();
}

pub(super) fn click(
    t: Desktop,
    p: gpui::Point<Pixels>,
    click_count: usize,
    cx: &mut gpui::AsyncApp,
) {
    move_to(t, p, cx);
    t.window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let button = MouseButton::Left;
            let down = MouseDownEvent {
                button,
                position: p,
                click_count,
                ..Default::default()
            };
            win.dispatch_event(PlatformInput::MouseDown(down), cx);
            let up = MouseUpEvent {
                button,
                position: p,
                click_count,
                ..Default::default()
            };
            win.dispatch_event(PlatformInput::MouseUp(up), cx);
            win.draw(cx).clear(cx);
        })
        .unwrap();
}

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let window = t.window;
    // Selecting an empty workspace, even repeatedly, must leave it empty.
    let folder = t.sidebar_row(0, cx).center();
    for _ in 0..2 {
        t.gesture(folder, folder, cx);
        handle
            .update(cx, |app, _, _| {
                assert_eq!(app.project_root(), Some(TMP));
                assert!(app.tabs.is_empty() && app.panes().is_empty());
                assert!(app.overlays.launcher.is_none());
            })
            .unwrap();
    }
    // Open Folder shows the picker. New Terminal uses this host's last directory directly.
    // Windows itself comes first where it is a location.
    fit_viewport(window, 1400., 740., cx).await;
    let [_, cards, _] = start_page(t, cx);
    let card = cards.origin + point(px(if cfg!(windows) { 304. } else { 54. }), px(95.));
    handle
        .update(cx, |app, _, _| app.hosts.current_mut().agents.clear())
        .unwrap();
    t.gesture(card, card, cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.is_empty() && app.overlays.picker.is_none());
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                crate::workspace::LaunchTarget::Workspace(TMP.into())
            );
        })
        .unwrap();
    t.press("escape", cx);
    let browse = card + point(px(96.), px(0.));
    t.gesture(browse, browse, cx);
    live::until(handle, cx, "the folders", |app| {
        assert!(app.tabs.is_empty() && app.overlays.launcher.is_none());
        let picker = app.overlays.picker.as_ref().unwrap();
        assert_eq!(
            (&picker.host, picker.path.as_str()),
            (&app.hosts.current().id, TMP)
        );
        app.picker_ready()
    })
    .await;
    // The second click of the double click that opened the picker chooses nothing in it.
    let (row, folder_of_row) = handle
        .update(cx, |app, win, _| {
            let (window, picker) = (win.viewport_size(), app.dialog_size(win));
            let x = (window.width - picker.width) / 2. + px(40.);
            let y = (window.height - picker.height) / 2. + px(209.);
            (point(x, y), app.hosts.current().recent[1].clone())
        })
        .unwrap();
    let path = |cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                app.overlays.picker.as_ref().unwrap().path.clone()
            })
            .unwrap()
    };
    click(t, row, 2, cx);
    assert_eq!(path(cx), TMP);
    // Quick clicks inside it count.
    click(t, row, 1, cx);
    assert_eq!(path(cx), folder_of_row);
    click(t, row - point(px(0.), px(56.)), 2, cx);
    live::until(handle, cx, "the first folder", |app| {
        app.overlays.picker.as_ref().unwrap().path == TMP && app.picker_ready()
    })
    .await;
    // The workspace of the folder is empty, so a terminal starts there.
    t.press("enter", cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.is_empty() && app.overlays.picker.is_none());
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                crate::workspace::LaunchTarget::Workspace(TMP.into())
            );
        })
        .unwrap();
    t.press("escape", cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.launcher.is_none() && app.tabs.is_empty());
        })
        .unwrap();
    t.mouse_gesture(MouseButton::Right, card, card, cx);
    // The regular terminal stays first when detection
    // results arrive while the menu is open.
    handle
        .update(cx, |app, _, cx| {
            app.hosts.current_mut().agents = vec![Agent::Claude, Agent::Pi];
            cx.notify();
        })
        .unwrap();
    let shell = card + point(px(-60.), px(70.));
    t.gesture(shell, shell, cx);
    fit_viewport(window, 880., 540., cx).await;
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
                assert_eq!(app.active(), Some(app.tabs[0].id));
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
            // The folder, its terminals and the scrollbar.
            assert_eq!(app.scroll.children_count(), 9);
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
            assert_eq!(app.current().unwrap().label(), tr!("终端 6", "Terminal 6"));
            assert_eq!(app.tabs[5].number, 6);
            assert_eq!(app.tabs[6].id, seventh_id);
            assert!(
                app.panes()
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
        .update(cx, |app, _, _| assert_eq!(app.active(), Some(seventh_id)))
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
    // In a narrow window the folders go below the cards.
    // Leave space for the nonclient area on the monitor that owns the window.
    let height = window
        .update(cx, |_, win, cx| {
            if win
                .display(cx)
                .is_some_and(|d| d.visible_bounds().size.height >= px(1200.))
            {
                1100.
            } else {
                740.
            }
        })
        .unwrap();
    for (width, beside) in [(880., true), (1200., true), (1400., true), (670., false)] {
        fit_viewport(window, width, height, cx).await;
        let [page, cards, recent] = start_page(t, cx);
        // Center the content when it fits. Otherwise its first row must stay reachable.
        let center_x = px((212. + width) / 2.);
        let center_y = px((38. + height - 22.) / 2.);
        let top = (center_y - page.size.height / 2.).max(px(38. + 40.));
        assert!((page.center().x - center_x).abs() < px(1.), "{page:?}");
        assert!((page.top() - top).abs() < px(1.), "{page:?}");
        assert_eq!(recent.left() >= cards.right(), beside);
        assert_eq!(recent.top() == cards.top(), beside);
    }
    fit_viewport(window, 1400., 740., cx).await;
    let [_, _, recent] = start_page(t, cx);
    let left = f32::from(recent.left());
    let rows = f32::from(recent.top()) + 42.;
    t.click(left + 120., rows, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                crate::workspace::LaunchTarget::Workspace(TMP.into())
            );
            assert!(app.tabs.is_empty());
        })
        .unwrap();
    // The launcher can cover the row. The second half of a double click must not reach it.
    let shell = point(px(600.), px(286.));
    for position in [shell, point(px(left + 120.), px(rows))] {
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
    for x in [left + 20., left + 160., f32::from(recent.right()) - 100.] {
        t.click(x, rows, cx);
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
        .update(cx, |app, _, _| app.hosts.current().recent[1].clone())
        .unwrap();
    let pin_x = f32::from(recent.right()) - 17.;
    // The second click of a double click is not for the row that moved under the mouse.
    for x in [pin_x, pin_x - 24.] {
        click(t, point(px(x), px(rows + 34.)), 2, cx);
        handle
            .update(cx, |app, _, _| {
                assert!(app.hosts.current().pinned.is_empty() && app.tabs.is_empty());
                assert_eq!(app.hosts.current().recent[1], second);
            })
            .unwrap();
    }
    t.click(pin_x, rows + 34., cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.hosts.current().pinned.as_slice(),
                std::slice::from_ref(&second)
            );
            assert!(app.tabs.is_empty());
        })
        .unwrap();
    // A pinned folder comes first, whatever its location.
    t.click(pin_x, rows, cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.hosts.current().pinned.is_empty() && app.tabs.is_empty());
            assert_eq!(app.hosts.current().recent[1], second);
        })
        .unwrap();
    // The cross of a row drops a folder, even a pinned one.
    let names = ["n2n-one.invalid", "n2n-two.invalid"]
        .map(|alias| zoneterm_engine::host::Host::Ssh(alias.into()));
    handle
        .update(cx, |app, _, cx| {
            let own = app.hosts.own().id.clone();
            for name in &names {
                app.hosts.ensure(name);
                app.hosts.get_mut(name).unwrap().pinned = vec!["/pinned".into()];
                app.hosts.get_mut(name).unwrap().recent = vec!["/work".into(), "/pinned".into()];
            }
            app.projects.ensure(&crate::root::join(&names[0], "/work"));
            assert_eq!(app.hosts.own().id, own);
            cx.notify();
        })
        .unwrap();
    // The page moves when a row of cards comes or goes.
    let cross = |cx: &mut gpui::AsyncApp| {
        let [_, cards, _] = start_page(t, cx);
        cards.origin
            + if cfg!(windows) {
                point(px(219.), px(154.))
            } else {
                point(px(469.), px(19.))
            }
    };
    let [_, _, list] = start_page(t, cx);
    let row = point(px(pin_x - 28.), list.top() + px(42.));
    move_to(t, row, cx);
    // The first two rows are the pinned folders of both hosts.
    click(t, row, 1, cx);
    handle
        .update(cx, |app, _, _| {
            let host = app.hosts.get(&names[0]).unwrap();
            assert!(host.pinned.is_empty());
            assert_eq!(host.recent, ["/work"]);
            assert!(app.tabs.is_empty());
        })
        .unwrap();
    // The cross of a card drops the host with its folders and its empty workspace. The second
    // half of a double click spares the next card.
    let left_hosts = |cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                let left = |name: &&zoneterm_engine::host::Host| app.hosts.get(name).is_some();
                let roots = app
                    .project_roots()
                    .filter(|r| crate::root::host(r).is_some());
                (names.iter().filter(left).count(), roots.count())
            })
            .unwrap()
    };
    let roots = left_hosts(cx).1;
    click(t, cross(cx), 1, cx);
    assert_eq!(left_hosts(cx), (1, roots - 1));
    click(t, cross(cx), 2, cx);
    assert_eq!(left_hosts(cx), (1, roots - 1));
    click(t, cross(cx), 1, cx);
    assert_eq!(left_hosts(cx), (0, roots - 1));
    // The card that moves under a double click stays closed.
    click(t, cross(cx), 2, cx);
    handle
        .update(cx, |app, _, _| assert!(app.overlays.hosts.is_none()))
        .unwrap();
    // Another window can have pinned the folder, so both files are edited.
    handle
        .update(cx, |app, _, cx| {
            app.hosts.ensure(&names[0]);
            app.hosts.get_mut(&names[0]).unwrap().recent = vec!["/work".into()];
            app.forget_dir(&names[0], "/work", cx);
            assert_eq!(app.hosts.get(&names[0]).unwrap().directory_pending, 2);
            // The host can return before its folders are saved.
            app.forget_host(&names[0], cx);
            app.hosts.ensure(&names[0]);
        })
        .unwrap();
    for _ in 0..10 {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(20))
            .await;
    }
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.hosts.get(&names[0]).unwrap().directory_pending, 0);
            app.forget_host(&names[0], cx);
        })
        .unwrap();
    handle
        .update(cx, |app, _, _| {
            assert!(app.error.is_none() && app.project_root().is_some())
        })
        .unwrap();
    t.click(left + 160., rows + 34., cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.current().unwrap().directory, second);
            assert!(app.current().unwrap().agent.is_none());
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    // The host keeps its last used folder while another one is current.
    handle
        .update(cx, |app, _, cx| {
            let root = app.project_root().unwrap().to_owned();
            let other = crate::root::join(&names[0], "/work");
            app.hosts.ensure(&names[0]);
            app.projects.ensure(&other);
            app.switch_project(&other, cx);
            assert_eq!(app.hosts.current().id, names[0]);
            assert_eq!(app.hosts.own().start_directory, second);
            app.forget_host(&names[0], cx);
            app.switch_project(&root, cx);
        })
        .unwrap();
}

/// Open both shells of Windows itself from the entries of the window, next to a WSL workspace.
#[cfg(windows)]
pub(super) async fn windows_location(t: Desktop, cx: &mut gpui::AsyncApp) {
    use crate::settings::LaunchDefault;
    use zoneterm_engine::host::{Host, windows::from_native};
    let handle = t.handle;
    let temporary = tempfile::tempdir().unwrap();
    let native = std::fs::canonicalize(temporary.path()).unwrap();
    std::fs::create_dir(native.join("next")).unwrap();
    std::fs::write(native.join("note.txt"), "hello from Windows").unwrap();
    let folder = from_native(native.to_str().unwrap()).unwrap();
    let root = crate::root::join(&Host::Windows, &folder);
    let wsl = handle
        .update(cx, |app, _, cx| {
            app.choose_launch_default(None, Some(LaunchDefault::Shell), cx);
            app.hosts.get_mut(&Host::Windows).unwrap().start_directory = folder.clone();
            app.project_roots().map(str::to_owned).collect::<Vec<_>>()
        })
        .unwrap();
    // The launcher of a WSL terminal offers the other locations.
    handle
        .update(cx, |app, win, cx| {
            let target = crate::workspace::LaunchTarget::Current(TMP.into());
            app.open_launcher(target, Default::default(), win, cx);
        })
        .unwrap();
    // The other locations are at the bottom, before the entry that connects to a host.
    let location = point(px(90.), px(211.));
    let connect = point(px(90.), px(247.));
    // macOS counts a slow click as zero. The first entry starts a shell here.
    click(t, point(px(90.), px(62.)), 0, cx);
    handle
        .update(cx, |app, win, cx| {
            assert!(app.overlays.launcher.is_none());
            let shell = app.active().unwrap();
            app.close_now(shell, cx);
            let target = crate::workspace::LaunchTarget::Current(TMP.into());
            app.open_launcher(target, Default::default(), win, cx);
        })
        .unwrap();
    click(t, connect, 0, cx);
    // The second click of a double click belongs to the menu. Any other one here closes the list.
    for (count, open) in [(2, true), (1, false)] {
        click(t, connect, count, cx);
        handle
            .update(cx, |app, win, cx| {
                assert_eq!(app.overlays.hosts.is_some(), open);
                if let Some(picker) = &app.overlays.hosts {
                    assert!(picker.new_terminal);
                } else {
                    let target = crate::workspace::LaunchTarget::Current(TMP.into());
                    app.open_launcher(target, Default::default(), win, cx);
                }
            })
            .unwrap();
    }
    click(t, location, 0, cx);
    let choosing = |app: &Workspace| {
        assert!(app.overlays.launcher.is_none());
        let picker = app.overlays.picker.as_ref().unwrap();
        assert_eq!((&picker.host, &picker.path), (&Host::Windows, &folder));
        app.picker_ready()
    };
    live::until(handle, cx, "the folders of Windows", choosing).await;
    t.press("enter", cx);
    // The folder has a terminal now, and the launcher starts another one in it.
    let first = handle
        .update(cx, |app, win, cx| {
            assert_eq!(app.project_root(), Some(root.as_str()));
            assert!(app.current().unwrap().agent.is_none() && app.error.is_none());
            let id = app.current().unwrap().id;
            let wsl = app.tabs.iter().find(|tab| tab.id != id).unwrap().id;
            app.activate(wsl, cx);
            let target = crate::workspace::LaunchTarget::Current(TMP.into());
            app.open_launcher(target, Default::default(), win, cx);
            id
        })
        .unwrap();
    t.gesture(location, location, cx);
    live::until(handle, cx, "the folders of Windows again", choosing).await;
    t.press("enter", cx);
    handle
        .update(cx, |app, _, cx| {
            let second = app.current().unwrap().id;
            assert_eq!(app.project_root(), Some(root.as_str()));
            assert_eq!(app.project_tabs(&root).len(), 2);
            assert_ne!(second, first);
            app.close_now(second, cx);
            assert_eq!(app.current().unwrap().id, first);
        })
        .unwrap();
    live::until(handle, cx, "the PowerShell prompt", |app| {
        live::screen(app.current().unwrap()).contains("PS ")
    })
    .await;
    let powershell = handle
        .update(cx, |app, _, _| {
            let tab = app.current().unwrap();
            tab.session.input(b"cd next\r".to_vec());
            tab.id
        })
        .unwrap();
    let next = format!("{folder}/next");
    live::until(handle, cx, "the folder of PowerShell", |app| {
        app.current().unwrap().cwd == next && app.directory() == next
    })
    .await;
    // Always asking offers the Command Prompt.
    handle
        .update(cx, |app, win, cx| {
            app.choose_launch_default(None, Some(LaunchDefault::Ask), cx);
            app.new_terminal(
                crate::workspace::LaunchTarget::Current(folder.clone()),
                gpui::Bounds::new(point(px(860.), px(60.)), Default::default()),
                win,
                cx,
            );
            assert!(app.overlays.launcher.is_some());
        })
        .unwrap();
    t.click(700., 158., cx);
    live::until(handle, cx, "the Command Prompt", |app| {
        let tab = app.current().unwrap();
        tab.cmd && live::screen(tab).contains("Microsoft Windows")
    })
    .await;
    live::until(handle, cx, "the folder of the Command Prompt", |app| {
        app.current().unwrap().cwd == folder
    })
    .await;
    // The sidebar has a heading for each location. Below it are the folder and its terminals.
    let rows = 2 + wsl.len() + 1 + 3;
    let row = t.sidebar_row(rows - 2, cx).center();
    t.gesture(row, row, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.active(), Some(powershell));
            // With the scrollbar.
            assert_eq!(app.scroll.children_count(), rows + 1);
        })
        .unwrap();
    // The folder tree and the preview read Windows files.
    handle
        .update(cx, |app, win, cx| {
            app.select_sidebar(crate::workspace::sidebar::SidebarView::Explorer, win, cx);
        })
        .unwrap();
    let file = format!("{folder}/note.txt");
    live::until(handle, cx, "the files of the folder", |app| {
        let tree = app.sidebar.tree.as_ref().unwrap();
        tree.model.rows.iter().any(|row| row.path == file)
    })
    .await;
    handle
        .update(cx, |app, win, cx| {
            app.preview_file(file.clone().into(), win, cx)
        })
        .unwrap();
    live::until(handle, cx, "the file preview", |app| {
        app.overlays
            .preview
            .as_ref()
            .is_some_and(|p| p.content.is_some())
    })
    .await;
    // A saved layout starts the same shells again, in the same groups.
    handle
        .update(cx, |app, win, cx| {
            app.close_preview(win, cx);
            app.select_sidebar(crate::workspace::sidebar::SidebarView::Workspace, win, cx);
            // A new workspace goes next to those of its host.
            assert_eq!(app.projects.ensure("/var"), wsl.len());
            let roots = wsl.iter().map(String::as_str).chain(["/var", &root]);
            assert!(app.project_roots().eq(roots));
            assert_eq!(app.project_root(), Some(root.as_str()));
            app.request_close_project("/var", cx);
        })
        .unwrap();
    let shells = |app: &Workspace| -> Vec<bool> {
        let tabs = app.project_tabs(&crate::root::join(&Host::Windows, &folder));
        tabs.iter().map(|tab| tab.cmd).collect()
    };
    handle
        .update(cx, |app, _, cx| {
            let saved = serde_json::to_value(restore::Snapshot::capture(app)).unwrap();
            assert_eq!(shells(app), [false, true]);
            for id in app.tabs.iter().map(|tab| tab.id).collect::<Vec<_>>() {
                app.close_now(id, cx);
            }
            assert!(app.restore_layout(serde_json::from_value(saved).ok(), cx));
            assert_eq!(shells(app), [false, true]);
            assert_eq!(app.project_root(), Some(root.as_str()));
        })
        .unwrap();
    live::until(handle, cx, "the restored shell", |app| {
        live::screen(app.current().unwrap()).contains("PS ")
    })
    .await;
    // Windows ignores case, so a folder typed in another one is the same.
    handle
        .update(cx, |app, win, cx| {
            let typed = folder.to_lowercase();
            assert_ne!(typed, folder);
            let count = app.project_roots().count();
            app.open_recent(crate::root::join(&Host::Windows, &typed), win, cx);
            assert!(app.overlays.launcher.is_none());
            app.launch_in_project(
                crate::root::join(&Host::Windows, &typed),
                typed,
                None,
                None,
                cx,
            );
            assert_eq!(app.project_roots().count(), count);
            assert_eq!(app.project_tabs(&root).len(), 3);
            // A pinned folder is not listed again as a recent one.
            let host = app.hosts.get_mut(&Host::Windows).unwrap();
            let pinned = std::mem::replace(&mut host.pinned, vec![folder.to_uppercase()]);
            assert!(!host.unpinned().any(|dir| dir.eq_ignore_ascii_case(&folder)));
            host.pinned = pinned;
        })
        .unwrap();
    // Windows cannot remove the folder that a shell is in, and a closed one ends a little later.
    handle
        .update(cx, |app, _, cx| {
            for id in app
                .project_tabs(&root)
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>()
            {
                app.close_now(id, cx);
            }
        })
        .unwrap();
    live::until(handle, cx, "the end of the shells", |_| {
        let _ = std::fs::remove_dir_all(temporary.path());
        !temporary.path().exists()
    })
    .await;
}
