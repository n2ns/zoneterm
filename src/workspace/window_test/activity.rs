use super::*;
use crate::tabs::activity::summary;

// Opt-in live mode: a single real Pi turn, then a restart with no additional prompt.
pub(super) async fn resume_pi(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    t.open_activity(cx);
    t.click(120., 130., cx);
    let (thread, shell) = handle
        .update(cx, |app, win, _| {
            assert!(app.sidebar.activity && app.focus.is_focused(win));
            assert_eq!(app.active(), Some(2));
            let tab = app.current().unwrap();
            assert!(
                tab.reply_preview
                    .as_deref()
                    .is_some_and(|s| s.contains("N2NLIVEOK"))
            );
            assert!(app.tabs[0].reply_preview.is_none());
            eprintln!("Pi reply preview and live activity selection verified");
            (tab.thread.clone().unwrap(), tab.session.identity())
        })
        .unwrap();
    t.press("ctrl-d", cx);
    live::until(handle, cx, "Pi exit and restart offer", |a| {
        a.current()
            .unwrap()
            .restart_offer()
            .is_some_and(|r| r.visible && r.thread.as_ref() == Some(&thread))
    })
    .await;
    let (x, y) = handle
        .update(cx, |app, _, _| {
            let tab = app.current().unwrap();
            assert!(tab.reply_preview.is_none());
            assert!(shell.matches(&tab.session));
            let bounds = tab.view.bounds;
            (
                f32::from(bounds.right()) - 33. - 1.5 * f32::from(app.settings.ui_extent(80.)),
                f32::from(bounds.top()) + 14.,
            )
        })
        .unwrap();
    t.click(x, y, cx);
    live::until(handle, cx, "Pi resume in place", |a| {
        let tab = a.current().unwrap();
        tab.agent == Some(Agent::Pi)
            && tab.thread.as_ref() == Some(&thread)
            && live::screen(tab).contains("N2NLIVEOK")
    })
    .await;
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.active(), Some(2));
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.project_root(), Some(HOME.as_str()));
            let tab = app.current().unwrap();
            assert_eq!(tab.cwd, PROJECTS.as_str());
            assert!(!tab.launch_policy.auto_approves(Agent::Pi));
            assert!(app.focus.is_focused(win));
            assert!(tab.shell.is_some());
            eprintln!("Same Pi ID, transcript, directory, launch policy and tab verified");
        })
        .unwrap();
    t.press("ctrl-d", cx);
    live::until(handle, cx, "original shell restored", |app| {
        let tab = app.current().unwrap();
        tab.shell.is_none() && !tab.exited && shell.matches(&tab.session) && tab.agent.is_none()
    })
    .await;
    eprintln!("Original shell PTY restored");
}

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let (original, second) = handle
        .update(cx, |app, _, cx| {
            let original = app.active().unwrap();
            app.open(VAR_TMP.into(), cx);
            (original, app.active().unwrap())
        })
        .unwrap();
    live::until(handle, cx, "second workspace", |app| {
        let tab = app.current().unwrap();
        tab.cwd == VAR_TMP && live::screen(tab).contains(*PROMPT)
    })
    .await;
    // Split the term in the command so its echo cannot count as a result.
    handle
        .update(cx, |app, _, _| {
            app.active_session().unwrap().input(
                b" printf 'N2N%s-1\\n' FIND; seq 1 120; printf 'N2N%s-2\\n' FIND\r".to_vec(),
            );
        })
        .unwrap();
    live::until(handle, cx, "scrollback", |app| {
        live::screen(app.current().unwrap()).contains("N2NFIND-2")
    })
    .await;
    t.press(shortcut!("f"), cx);
    handle
        .update(cx, |app, _, cx| app.commit("N2NFIND", cx))
        .unwrap();
    live::until(handle, cx, "find both matches", |app| {
        app.overlays
            .find
            .as_ref()
            .is_some_and(|f| f.matches.len() == 2)
    })
    .await;
    t.press("up", cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.find.as_ref().unwrap().selected, 0);
            assert!(live::screen(app.current().unwrap()).contains("N2NFIND-1"));
        })
        .unwrap();
    t.press("down", cx);
    let (right, _) = t.viewport(cx);
    let caption = t.caption(cx);
    t.click(right - 101., 55., cx);
    handle
        .update(cx, |app, _, cx| {
            assert!(app.overlays.find.as_ref().unwrap().regex);
            app.commit("-[2]", cx);
        })
        .unwrap();
    live::until(handle, cx, "regex narrows results", |app| {
        app.overlays
            .find
            .as_ref()
            .is_some_and(|f| f.matches.len() == 1)
    })
    .await;
    t.press("escape", cx);
    let (first_index, second_index) = handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.find.is_none() && app.focus.is_focused(win));
            assert!(live::screen(app.current().unwrap()).contains("N2NFIND-2"));
            (
                app.tabs.index_of(original).unwrap(),
                app.tabs.index_of(second).unwrap(),
            )
        })
        .unwrap();

    // Controlled foreground clients give us simultaneous failure and permission states.
    t.foreground(first_index, Some(Agent::Claude), cx).await;
    t.foreground(second_index, Some(Agent::Codex), cx).await;
    t.send_title(first_index, "Claude Code · Waiting for input", cx);
    t.send_title(second_index, "Codex · Failed", cx);
    live::until(handle, cx, "pending in two workspaces", |app| {
        app.tabs[first_index].status == Status::Waiting
            && app.tabs[second_index].status == Status::Failed
    })
    .await;
    handle
        .update(cx, |app, win, cx| {
            assert_eq!(summary(&app.tabs), Some(Status::Waiting));
            assert_eq!(summary(app.project_tabs(VAR_TMP)), Some(Status::Failed));
            let root = app.tabs[first_index].directory.clone();
            if !app.sidebar.collapsed.contains(&root) {
                app.toggle_group(&root, win, cx);
            }
        })
        .unwrap();
    t.open_activity(cx);
    compact_interface(t, original, second, cx);
    // A failed turn must not be selected even after visiting the only decision.
    for _ in 0..2 {
        t.press("f9", cx);
        handle
            .update(cx, |app, win, _| {
                assert_eq!(app.active(), Some(original));
                assert!(app.sidebar.activity && !app.sidebar.hidden);
                assert!(
                    !app.sidebar
                        .collapsed
                        .contains(&app.current().unwrap().directory)
                );
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
    }
    t.click(120., 130., cx);
    t.send_title(first_index, "Claude Code · Done", cx);
    live::until(handle, cx, "no remaining decisions", |app| {
        app.tabs[first_index].status == Status::Done
    })
    .await;
    t.press("f9", cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.next_pending().is_none());
            assert_eq!(app.active(), Some(original));
        })
        .unwrap();

    // The second workspace starts waiting first, reversing the tab order.
    t.send_title(second_index, "Codex · Waiting for input", cx);
    live::until(handle, cx, "older decision", |app| {
        app.tabs[second_index].status == Status::Waiting
    })
    .await;
    t.send_title(first_index, "Claude Code · Waiting for input", cx);
    live::until(handle, cx, "two decisions", |app| {
        app.tabs[first_index].status == Status::Waiting
    })
    .await;
    let decisions = right - 174. + caption;
    t.click(decisions, 19., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.menu == Some(crate::workspace::Menu::Tasks(Status::Waiting)));
            assert_eq!(app.active(), Some(original));
        })
        .unwrap();
    t.click(right - 240. + caption, 99., cx);
    for id in [second, original, second] {
        handle
            .update(cx, |app, win, _| {
                assert!(app.overlays.menu.is_none() && app.focus.is_focused(win));
                assert_eq!(app.active(), Some(id));
            })
            .unwrap();
        t.press("f9", cx);
    }
    let width = handle
        .update(cx, |app, win, _| {
            assert_eq!(app.active(), Some(original));
            assert!(app.focus.is_focused(win));
            assert!(app.sidebar.activity_clock.is_some());
            app.pane_area(win).left
        })
        .unwrap();
    t.click(width - 20., 55., cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.active(), Some(second)))
        .unwrap();
    t.open_activity(cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.sidebar.hidden && app.sidebar.activity_clock.is_none());
        })
        .unwrap();
    t.send_title(second_index, "Codex · Failed", cx);
    live::until(handle, cx, "only one decision", |app| {
        app.tabs[second_index].status == Status::Failed
    })
    .await;
    t.click(decisions, 19., cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.sidebar.hidden);
            assert!(app.overlays.menu.is_none() && app.focus.is_focused(win));
            assert_eq!(app.active(), Some(original));
        })
        .unwrap();
    // A failed turn is not a completion. Both shortcuts work with the sidebar hidden.
    t.press("f8", cx);
    handle
        .update(cx, |app, _, _| assert_eq!(app.active(), Some(original)))
        .unwrap();
    t.send_title(second_index, "Codex · Done", cx);
    live::until(handle, cx, "one completion", |app| {
        app.tabs[second_index].status == Status::Done
    })
    .await;
    for (key, id) in [("f8", second), ("f9", original)] {
        t.press(key, cx);
        handle
            .update(cx, |app, win, _| {
                assert!(app.sidebar.hidden && app.focus.is_focused(win));
                assert_eq!(app.active(), Some(id));
            })
            .unwrap();
    }
    t.send_title(first_index, "Claude Code · Done", cx);
    live::until(handle, cx, "two completions", |app| {
        app.tabs[first_index].status == Status::Done
    })
    .await;
    for id in [second, original] {
        t.press("f8", cx);
        handle
            .update(cx, |app, win, _| {
                assert!(app.focus.is_focused(win));
                assert_eq!(app.active(), Some(id));
            })
            .unwrap();
    }
    t.foreground(first_index, None, cx).await;
    t.foreground(second_index, None, cx).await;
    handle
        .update(cx, |app, _, _| assert!(app.next_pending().is_none()))
        .unwrap();
    refused_restart(t, original, cx).await;
}

// The switch moves the rows at once, and the terminals keep their place and size.
fn compact_interface(t: Desktop, original: usize, second: usize, cx: &mut gpui::AsyncApp) {
    let toggle = |cx: &mut gpui::AsyncApp| {
        t.handle
            .update(cx, |app, _, cx| app.toggle_compact_ui(cx))
            .unwrap();
        t.window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
        t.handle
            .update(cx, |app, _, _| {
                assert_eq!(app.active(), Some(second));
                app.current().unwrap().view.bounds
            })
            .unwrap()
    };
    let compact = toggle(cx);
    // In the standard interface the lower position is on the heading of the second group.
    for (y, id) in [(118., original), (172., second)] {
        t.click(120., y, cx);
        t.handle
            .update(cx, |app, _, _| assert_eq!(app.active(), Some(id), "{y}"))
            .unwrap();
    }
    // In the standard interface this is on the heading of the second folder.
    let (right, bottom) = t.viewport(cx);
    t.open_terminals(cx);
    t.click(right - 200., bottom - 93., cx);
    t.handle
        .update(cx, |app, _, cx| {
            assert!(app.overlays.menu.is_none());
            assert_eq!(app.active(), Some(original));
            app.activate(second, cx);
        })
        .unwrap();
    assert_eq!(toggle(cx), compact);
}

// A new client can start before its update reaches the window. A click on the old offer must then
// say why nothing starts.
async fn refused_restart(t: Desktop, id: usize, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    live::until(handle, cx, "restart offer", |app| {
        app.tabs.get(id).unwrap().restart_offer().is_some()
    })
    .await;
    handle
        .update(cx, |app, win, cx| {
            assert!(app.error.is_none(), "{:?}", app.error);
            app.hosts.current_mut().agents = vec![Agent::Claude];
            let session = &app.tabs.get(id).unwrap().session;
            session.input(b" /bin/bash -c 'exec -a claude /bin/sleep 300'\r".to_vec());
            // Updates cannot reach the window during this call.
            let start = Instant::now();
            while session.can_restart() {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "client did not start"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            app.restart_ai(id, false, win, cx);
            assert!(app.tabs.get(id).unwrap().shell.is_none());
            assert!(app.error.take().is_some(), "the refusal was silent");
        })
        .unwrap();
    let index = handle
        .update(cx, |app, _, _| app.tabs.index_of(id).unwrap())
        .unwrap();
    live::until(handle, cx, "client in front", |app| {
        app.tabs[index].agent == Some(Agent::Claude)
    })
    .await;
    t.foreground(index, None, cx).await;
    // The same client can also appear while Resume still verifies the session.
    live::until(handle, cx, "second restart offer", |app| {
        app.tabs[index].restart_offer().is_some()
    })
    .await;
    handle
        .update(cx, |app, win, cx| {
            let tab = app.tabs.get_mut(id).unwrap();
            let thread = uuid::Uuid::from_u128(42).to_string();
            tab.restart.as_mut().unwrap().thread = crate::SessionId::parse(Agent::Claude, &thread);
            let tab = app.tabs.get(id).unwrap();
            tab.session
                .input(b" /bin/bash -c 'exec -a claude /bin/sleep 300'\r".to_vec());
            let start = Instant::now();
            while tab.session.can_restart() {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "client did not start"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
            app.restart_ai(id, true, win, cx);
            assert!(
                app.tabs
                    .get(id)
                    .unwrap()
                    .restart_offer()
                    .unwrap()
                    .checking()
            );
            assert!(app.error.is_none(), "{:?}", app.error);
        })
        .unwrap();
    live::until(handle, cx, "client in front again", |app| {
        app.tabs[index].agent == Some(Agent::Claude)
    })
    .await;
    handle
        .update(cx, |app, _, _| {
            let error = app.error.take();
            assert!(error.is_some(), "the lost check was silent");
        })
        .unwrap();
    t.foreground(index, None, cx).await;
}
