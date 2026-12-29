use super::*;
use crate::settings::LaunchDefault;

impl Desktop {
    pub(super) fn new_shell(self, cx: &mut gpui::AsyncApp) {
        self.press(shortcut!("n"), cx);
        self.select_shell(cx);
    }

    pub(super) fn select_shell(self, cx: &mut gpui::AsyncApp) {
        self.handle
            .update(cx, |app, win, cx| {
                assert!(app.overlays.launcher.is_some());
                app.launch_from_launcher(None, win, cx);
            })
            .unwrap();
        self.window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
    }
}

/// How far the open dialog reaches below the middle of the window. Under it, the backdrop has
/// one color.
fn dialog_bottom(t: Desktop, cx: &mut gpui::AsyncApp) -> f32 {
    t.window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let image = win.render_to_image().unwrap();
            let (x, middle) = (image.width() / 2, image.height() / 2);
            let start = image.height() - (60. * win.scale_factor()) as u32;
            let backdrop = image.get_pixel(x, start);
            let bottom = (middle..start)
                .rfind(|&y| image.get_pixel(x, y) != backdrop)
                .expect("an open dialog");
            (bottom - middle) as f32 / win.scale_factor()
        })
        .unwrap()
}

fn ssh_host_key_prompt(t: Desktop, cx: &mut gpui::AsyncApp) {
    use crate::workspace::ssh::Prompt;
    use zoneterm_engine::host::ssh::{Kind, Question};
    for (key, trusted) in [("enter", true), ("escape", false)] {
        let kind = Kind::HostKey {
            server: "host".into(),
            algorithm: "ssh-ed25519".into(),
            fingerprint: "SHA256:x".into(),
        };
        let (question, answer) = Question::new("dev", kind, None);
        let text = Default::default();
        t.handle
            .update(cx, |app, _, cx| {
                app.overlays.prompt = Some(Prompt {
                    question,
                    text,
                    scroll: Default::default(),
                    grip: Default::default(),
                });
                cx.notify();
            })
            .unwrap();
        t.press(key, cx);
        assert_eq!(answer.try_recv().is_ok(), trusted, "{key}");
        t.handle
            .update(cx, |app, _, _| assert!(app.overlays.prompt.is_none()))
            .unwrap();
    }
    // Only a click agrees to a changed key.
    let ask = |cx: &mut gpui::AsyncApp| {
        let key = |fingerprint: &str| ("ssh-ed25519".to_owned(), fingerprint.to_owned());
        let kind = Kind::ChangedKey {
            server: "host".into(),
            old: key("SHA256:7fZl1pZJxUeN2bLJbQY0m0sV8b2vXyZ1c3D4e5F6g7H"),
            new: key("SHA256:Qm9vZ2llV29vZ2llMTIzNDU2Nzg5MGFiY2RlZmdoaWo"),
        };
        let (question, answer) = Question::new("dev", kind, None);
        let text = Default::default();
        t.handle
            .update(cx, |app, win, cx| {
                app.overlays.clicked = false;
                app.overlays.prompt = Some(Prompt {
                    question,
                    text,
                    scroll: Default::default(),
                    grip: Default::default(),
                });
                cx.notify();
                win.viewport_size()
            })
            .map(|size| (answer, size))
            .unwrap()
    };
    let (answer, size) = ask(cx);
    t.press("enter", cx);
    assert!(!answer.is_closed() && answer.is_empty());
    // No font is on every Linux system, and wider ones wrap the fingerprints.
    let below = if cfg!(target_os = "linux") {
        dialog_bottom(t, cx) - 40.
    } else {
        193.
    };
    let button = point(size.width / 2. + px(165.), size.height / 2. + px(below));
    t.gesture(button, button, cx);
    assert!(answer.try_recv().is_ok());
    let (answer, _) = ask(cx);
    let click = |x: f32, click_count: usize, cx: &mut gpui::AsyncApp| {
        let position = point(size.width / 2. + px(x), button.y);
        t.window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let button = MouseButton::Left;
                let down = gpui::MouseDownEvent {
                    button,
                    position,
                    click_count: click_count.max(1),
                    ..Default::default()
                };
                win.dispatch_event(PlatformInput::MouseDown(down), cx);
                let up = MouseUpEvent {
                    button,
                    position,
                    click_count,
                    ..Default::default()
                };
                win.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
    };
    // The second click of a double click belongs to the question before.
    for x in [165., 80.] {
        click(x, 2, cx);
        assert!(!answer.is_closed() && answer.is_empty());
    }
    // macOS counts a slow click as zero.
    click(165., 0, cx);
    assert!(answer.try_recv().is_ok());
    let (answer, _) = ask(cx);
    t.press("escape", cx);
    assert!(answer.is_closed());
}

/// Choose folders on two SSH hosts that do not exist: this window stays the only one, asks
/// for each login on its own and offers to try again.
pub(super) async fn ssh_hosts(t: Desktop, cx: &mut gpui::AsyncApp) {
    use crate::workspace::ssh::HostPicker;
    use zoneterm_engine::host::{
        Host,
        ssh::{Kind, Question},
    };
    // Names below .invalid never resolve.
    let names = ["n2n-one.invalid", "n2n-two.invalid"];
    let failed = |app: &Workspace| {
        let picker = app.overlays.picker.as_ref();
        picker.is_some_and(|p| p.connecting && p.error.is_some())
    };
    // Every name of a host is shown, on more lines if needed, and the selected host is in view.
    let mut hosts = vec![vec!["short.invalid".to_owned(), "192.0.2.1".into()]; 12];
    hosts[1] = (0..9)
        .map(|i| format!("name-{i}.example.invalid"))
        .collect();
    // A long name next to another one, and one that is longer than a line.
    hosts[2] = vec!["n".repeat(30), "m".repeat(70)];
    hosts[3] = vec!["n".repeat(160)];
    let scroll = t
        .handle
        .update(cx, |app, _, cx| {
            let picker = HostPicker::of(hosts);
            let scroll = picker.scroll.clone();
            app.overlays.hosts = Some(picker);
            cx.notify();
            scroll
        })
        .unwrap();
    let draw = |cx: &mut gpui::AsyncApp| {
        t.window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
    };
    draw(cx);
    let height = |i| scroll.bounds_for_item(i).unwrap().size.height;
    assert!((1..4).all(|i| height(i) > height(0)) && height(4) == height(0));
    for _ in 1..12 {
        t.press("down", cx);
    }
    draw(cx);
    let last = scroll.bounds_for_item(11).unwrap() + scroll.offset();
    assert!(last.bottom() <= scroll.bounds().bottom() + px(1.));
    assert!(last.top() >= scroll.bounds().top());
    fit_viewport(t.window, 670., 360., cx).await;
    draw(cx);
    // In a low window the list gets shorter, so that the title and the close button stay.
    assert!(scroll.bounds().top() > px(40.) && scroll.bounds().bottom() < px(340.));
    fit_viewport(t.window, 1160., 740., cx).await;
    let tabs = t
        .handle
        .update(cx, |app, _, cx| {
            let mut picker = HostPicker::of(names.map(|name| vec![name.into()]).to_vec());
            picker.new_terminal = true;
            app.overlays.hosts = Some(picker);
            cx.notify();
            app.tabs.len()
        })
        .unwrap();
    t.press("down", cx);
    t.press("enter", cx);
    t.handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.hosts.is_none());
            let picker = app.overlays.picker.as_ref().unwrap();
            assert_eq!(picker.host, Host::Ssh(names[1].into()));
            assert!(picker.new_terminal);
        })
        .unwrap();
    live::until(t.handle, cx, "the failed login", failed).await;
    t.press("enter", cx);
    t.handle
        .update(cx, |app, _, _| {
            let picker = app.overlays.picker.as_ref().unwrap();
            assert!(picker.connecting && picker.loading && picker.error.is_none());
        })
        .unwrap();
    // Its folders cannot be listed before the login.
    t.handle
        .update(cx, |app, _, cx| {
            app.browse("/srv".into(), cx);
            assert!(app.overlays.picker.as_ref().unwrap().connecting);
        })
        .unwrap();
    live::until(t.handle, cx, "the second failed login", failed).await;
    // The list of hosts closes on its own and keeps other keys from the folder picker.
    let (left, top) = t
        .handle
        .update(cx, |app, win, _| {
            let (window, picker) = (win.viewport_size(), app.dialog_size(win));
            (
                f32::from(window.width - picker.width) / 2.,
                f32::from(window.height - picker.height) / 2.,
            )
        })
        .unwrap();
    let choosing = |app: &Workspace| app.overlays.picker.as_ref().unwrap().choosing_host;
    t.click(left + 45., top + 69., cx);
    t.press("enter", cx);
    t.handle
        .update(cx, |app, _, _| assert!(choosing(app) && failed(app)))
        .unwrap();
    t.press("escape", cx);
    t.handle
        .update(cx, |app, _, _| assert!(!choosing(app) && failed(app)))
        .unwrap();
    t.click(left + 45., top + 69., cx);
    t.click(left + 400., top + 250., cx);
    t.handle
        .update(cx, |app, _, _| assert!(!choosing(app) && failed(app)))
        .unwrap();
    // Only the host that the picker waits for may ask.
    let question = |alias: &str| {
        let kind = Kind::Secret {
            label: "Password".into(),
            echo: false,
        };
        Question::new(alias, kind, None)
    };
    let (unwanted, dropped) = question(names[0]);
    let (first, answer) = question(names[1]);
    let (second, later) = question(names[1]);
    t.handle
        .update(cx, |app, _, cx| {
            app.overlays.questions.extend([unwanted, first, second]);
            app.next_prompt(cx);
            assert_eq!(
                app.overlays.prompt.as_ref().unwrap().question.alias,
                names[1]
            );
        })
        .unwrap();
    assert!(dropped.try_recv().is_err_and(|e| e.is_closed()));
    t.press("enter", cx);
    assert!(answer.try_recv().is_ok());
    t.press("escape", cx);
    assert!(later.try_recv().is_err_and(|e| e.is_closed()));
    // The window's own host is the first one in the list, below Windows itself.
    let own = if cfg!(windows) { 148. } else { 114. };
    t.click(left + 45., top + 69., cx);
    t.click(left + 60., top + own, cx);
    t.handle
        .update(cx, |app, _, _| {
            let picker = app.overlays.picker.as_ref().unwrap();
            assert_eq!(picker.host, app.hosts.own().id);
            assert!(!picker.choosing_host && !picker.connecting);
        })
        .unwrap();
    // The folder picker behind the host dialog has the same close button, which must not take
    // the click.
    let close = t
        .handle
        .update(cx, |app, win, cx| {
            app.overlays.hosts = Some(HostPicker::of(names.map(|name| vec![name.into()]).to_vec()));
            cx.notify();
            let (window, dialog) = (win.viewport_size(), app.dialog_size(win));
            (
                f32::from(window.width + dialog.width) / 2. - 32.,
                f32::from(window.height - dialog.height) / 2. + 34.,
            )
        })
        .unwrap();
    t.window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    t.click(close.0, close.1, cx);
    t.handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.hosts.is_none() && app.overlays.picker.is_some());
        })
        .unwrap();
    // The folders that a finished login lists leave it open.
    t.click(left + 45., top + 69., cx);
    t.handle
        .update(cx, |app, _, cx| {
            app.browse_host(app.hosts.own().id.clone(), cx);
            assert!(choosing(app));
        })
        .unwrap();
    t.press("escape", cx);
    t.press("escape", cx);
    t.handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.prompt.is_none() && app.overlays.picker.is_none());
            assert_eq!(app.tabs.len(), tabs);
        })
        .unwrap();
    // A restored terminal logs in only when it is shown. A failed login is not repeated.
    let root = crate::root::join(&Host::Ssh(names[0].into()), "/srv");
    let id = t
        .handle
        .update(cx, |app, _, cx| {
            app.hosts.ensure(&Host::Ssh(names[0].into()));
            let id = app
                .register_session(root.clone(), "/srv".into(), None, cx)
                .unwrap();
            assert!(app.tabs.get(id).unwrap().idle.sleeping);
            assert!(!app.hosts.of(&root).connecting);
            app.rebuild_projects(&root, cx);
            assert_eq!(app.project_root(), Some(root.as_str()));
            assert!(app.hosts.of(&root).connecting);
            id
        })
        .unwrap();
    live::until(t.handle, cx, "the lost terminal", |app| {
        app.tabs.get(id).unwrap().disconnected && !app.reconnecting(id)
    })
    .await;
    t.handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.hosts.current().id, Host::Ssh(names[0].into()));
            app.sync_visible_tabs(cx);
            assert!(!app.reconnecting(id));
            app.reconnect(id, cx);
            assert!(app.reconnecting(id));
            app.close_now(id, cx);
            app.request_close_project(&root, cx);
            assert_eq!(app.hosts.current().id, app.hosts.own().id);
            assert_eq!(app.tabs.len(), tabs);
        })
        .unwrap();
}

/// Without its own host the window starts nothing on it.
pub(super) fn missing_own_host(t: Desktop, cx: &mut gpui::AsyncApp) {
    t.handle
        .update(cx, |app, win, cx| {
            let name = app.hosts.own().id.clone();
            let own = std::mem::take(app.hosts.get_mut(&name).unwrap());
            app.hosts.start(
                crate::workspace::hosts::HostContext {
                    loaded: true,
                    ..Default::default()
                },
                Vec::new(),
            );
            let tabs = app.tabs.len();
            let started = app.register_session(String::new(), String::new(), None, cx);
            let error = app.error.take();
            app.choose_folder(win, cx);
            let folders = app.overlays.picker.take().map(|picker| picker.host);
            let hosts = app.overlays.hosts.take().is_some();
            let windows = app.hosts.locations().next().map(|host| host.id.clone());
            app.hosts.start(own, Vec::new());
            assert!(started.is_none() && app.tabs.len() == tabs);
            assert!(error.is_some());
            // Windows itself still has folders.
            assert_eq!(folders, windows);
            assert_eq!(hosts, folders.is_none());
        })
        .unwrap();
}

/// Two panes on a host whose connection is gone share one login, and a hidden terminal
/// neither asks for one nor counts as waiting.
pub(super) async fn lost_ssh_host(t: Desktop, cx: &mut gpui::AsyncApp) {
    use zoneterm_engine::host::{
        Host,
        ssh::{Kind, Question},
    };
    let alias = "n2n-lost.invalid";
    let root = crate::root::join(&Host::Ssh(alias.into()), "/srv");
    let hidden_root = crate::root::join(&Host::Ssh(alias.into()), "/hidden");
    let own_root = t
        .handle
        .update(cx, |app, _, _| app.project_root().unwrap().to_owned())
        .unwrap();
    // The menu of a host without a connection logs in, so that it can list the AI clients.
    t.handle
        .update(cx, |app, win, cx| {
            use crate::settings::LaunchDefault;
            app.hosts.ensure(&Host::Ssh(alias.into()));
            app.choose_launch_default(None, Some(LaunchDefault::Ask), cx);
            app.open_recent(root.clone(), win, cx);
            assert!(app.overlays.launcher.is_some());
            assert!(app.hosts.get(&Host::Ssh(alias.into())).unwrap().connecting);
            // Its login may ask questions.
            let kind = Kind::Notice("n".into());
            let (question, _answer) = Question::new(alias, kind, None);
            app.overlays.questions.push_back(question);
            app.next_prompt(cx);
            assert!(app.overlays.prompt.take().is_some());
            app.choose_launch_default(None, Some(LaunchDefault::Shell), cx);
        })
        .unwrap();
    live::until(t.handle, cx, "the failed login of the menu", |app| {
        !app.hosts.get(&Host::Ssh(alias.into())).unwrap().connecting && app.error.is_some()
    })
    .await;
    t.handle
        .update(cx, |app, _, cx| app.close_launcher(cx))
        .unwrap();
    let (first, second, hidden) = t
        .handle
        .update(cx, |app, _, cx| {
            app.hosts.ensure(&Host::Ssh(alias.into()));
            let mut add = |root: &str| {
                app.register_session(root.into(), "/srv".into(), None, cx)
                    .unwrap()
            };
            let ids = (add(&root), add(&root), add(&hidden_root));
            // Nobody waits for the host while its terminals are hidden.
            app.rebuild_projects(&own_root, cx);
            assert_eq!(app.project_root(), Some(own_root.as_str()));
            ids
        })
        .unwrap();
    live::until(t.handle, cx, "the login of the first look", |app| {
        !app.reconnecting(hidden)
    })
    .await;
    t.handle
        .update(cx, |app, win, cx| {
            for id in [first, second, hidden] {
                let tab = app.tabs.get_mut(id).unwrap();
                tab.disconnected = false;
                tab.exited = false;
                tab.idle.sleeping = true;
            }
            let kind = Kind::Notice("n".into());
            let (question, answer) = Question::new(alias, kind, None);
            // Neither a terminal that has not started nor one that lost its connection asks.
            app.tabs.get_mut(first).unwrap().idle.sleeping = false;
            app.tabs.get_mut(first).unwrap().disconnected = true;
            app.overlays.questions.push_back(question);
            app.next_prompt(cx);
            assert!(app.overlays.prompt.is_none(), "a hidden terminal asked");
            app.tabs.get_mut(first).unwrap().idle.sleeping = true;
            app.tabs.get_mut(first).unwrap().disconnected = false;
            assert!(answer.try_recv().is_err());
            // The host was logged in to before, and its connection is gone.
            app.hosts.get_mut(&Host::Ssh(alias.into())).unwrap().loaded = true;
            app.switch_project(&root, cx);
            app.arrange(crate::panes::Arrangement::Columns, win, cx);
            assert!(app.reconnecting(first));
            assert!(app.tabs.get(first).unwrap().idle.sleeping, "its own login");
        })
        .unwrap();
    live::until(t.handle, cx, "the one failed login", |app| {
        !app.reconnecting(first)
    })
    .await;
    t.handle
        .update(cx, |app, _, cx| {
            let visible = app.panes().visible().to_vec();
            assert!(visible.contains(&second) || visible.contains(&first));
            for id in visible {
                assert!(app.tabs.get(id).unwrap().disconnected);
            }
            // A session chosen from the history resumes after the login, whatever the setting.
            let policy = app.settings.launch_policy();
            let session =
                crate::SessionId::parse(Agent::Claude, "00000000-0000-0000-0000-000000000005");
            let resume = crate::session::Launch::Resume(Agent::Claude, session.unwrap());
            let chosen = app
                .tabs
                .defer_launch(root.clone(), "/srv".into(), policy, Some(resume));
            assert!(app.tabs.get(chosen).unwrap().idle.manual_resume);
            app.close_now(chosen, cx);
            // It starts when it is shown, not with the next login.
            let tab = app.tabs.get(hidden).unwrap();
            assert!(tab.idle.sleeping && !tab.disconnected);
            app.sync_visible_tabs(cx);
            assert!(!app.reconnecting(first));
            for root in [&root, &hidden_root] {
                let ids: Vec<_> = app.project_tabs(root).iter().map(|t| t.id).collect();
                for id in ids {
                    app.close_now(id, cx);
                }
                app.request_close_project(root, cx);
            }
            app.switch_project(&own_root, cx);
        })
        .unwrap();
}

/// A session of this computer that could not be checked is kept, and trying again needs no login.
pub(super) async fn unchecked_session(t: Desktop, cx: &mut gpui::AsyncApp) {
    let id = t
        .handle
        .update(cx, |app, _, cx| {
            let root = app.project_root().unwrap().to_owned();
            let id = app
                .register_session(root.clone(), "/tmp".into(), None, cx)
                .unwrap();
            let thread =
                crate::SessionId::parse(Agent::Claude, "00000000-0000-0000-0000-000000000006");
            let index = app.tabs.index_of(id).unwrap();
            app.tabs[index].lose(Agent::Claude, thread.unwrap());
            app.return_to_shell(index, cx);
            app.rebuild_projects(&root, cx);
            let tab = app.tabs.get(id).unwrap();
            assert!(tab.disconnected && tab.lost_ai().is_some());
            app.error = None;
            app.reconnect(id, cx);
            assert!(!app.reconnecting(id));
            assert!(!app.tabs.get(id).unwrap().disconnected);
            id
        })
        .unwrap();
    // The session does not exist, so a shell opens and the window says why.
    live::until(t.handle, cx, "the shell after the second check", |app| {
        let tab = app.tabs.get(id).unwrap();
        !tab.idle.sleeping && !tab.exited && !tab.disconnected && app.error.is_some()
    })
    .await;
    t.handle
        .update(cx, |app, _, cx| {
            app.error = None;
            app.close_now(id, cx);
        })
        .unwrap();
}

/// The menu bar of macOS stays available while the search is open.
fn menu_commands_close_the_search(t: Desktop, cx: &mut gpui::AsyncApp) {
    t.handle
        .update(cx, |app, win, cx| {
            app.open_search(win, cx);
            app.run_menu_command(Action::Paste, win, cx);
            assert!(app.overlays.search.is_some());
            app.run_menu_command(Action::Find, win, cx);
            assert!(app.overlays.search.is_none());
            assert!(app.overlays.find.is_some());
            app.close_find(cx);
        })
        .unwrap();
}

/// The next tab of a pane moves under the second click of a double click, which closes nothing.
fn pane_header_closes_one_tab(t: Desktop, cx: &mut gpui::AsyncApp) {
    t.handle
        .update(cx, |app, _, cx| {
            let root = app.project_root().unwrap().to_owned();
            for _ in 0..2 {
                app.launch_in_project(root.clone(), TMP.into(), None, None, cx);
            }
        })
        .unwrap();
    t.window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    for (click_count, closed) in [(2, 0), (1, 1)] {
        let (count, right) = t
            .handle
            .update(cx, |app, _, _| {
                let view = app.current().unwrap().view.bounds;
                (app.tabs.len(), view.right())
            })
            .unwrap();
        // The button for more actions stands right of the close button.
        recent::click(t, point(right - px(26.), px(55.)), click_count, cx);
        t.handle
            .update(cx, |app, _, _| assert_eq!(app.tabs.len(), count - closed))
            .unwrap();
    }
}

/// A login shell too slow for the detection does not mean that the client is missing.
async fn resume_without_detection(t: Desktop, cx: &mut gpui::AsyncApp) {
    live::until(t.handle, cx, "the detection", |app| {
        app.hosts.current().clients.probed() && !app.hosts.current().clients.checking
    })
    .await;
    let id = t
        .handle
        .update(cx, |app, _, cx| {
            app.hosts.current_mut().clients.available = Some(false);
            app.hosts.current_mut().agents.clear();
            let session =
                crate::SessionId::parse(Agent::Claude, "00000000-0000-0000-0000-000000000005");
            let root = app.project_root().unwrap().to_owned();
            let resume = crate::session::Launch::Resume(Agent::Claude, session.unwrap());
            // AI History does not know this session, so it must ask before it acts.
            let policy = app.hosts.of(&root).policy_for(&app.settings, Some(&resume));
            assert!(!policy.auto_approves(Agent::Claude));
            let new = crate::session::Launch::New(Agent::Claude);
            assert!(
                app.hosts
                    .of(&root)
                    .policy_for(&app.settings, Some(&new))
                    .auto_approves(Agent::Claude)
            );
            let id = app
                .tabs
                .defer_launch(root, TMP.into(), policy, Some(resume));
            app.activate(id, cx);
            let tab = app.current().unwrap();
            assert!(tab.idle.sleeping && app.error.is_none());
            id
        })
        .unwrap();
    // There is no such session, so a shell starts, and the clients are detected again.
    live::until(t.handle, cx, "the shell", |app| {
        let tab = app.tabs.get(id).unwrap();
        !tab.idle.sleeping && live::screen(tab).contains(*PROMPT)
    })
    .await;
    live::until(t.handle, cx, "the next detection", |app| {
        !app.hosts.current().clients.unavailable()
    })
    .await;
    t.handle
        .update(cx, |app, _, cx| app.close_now(id, cx))
        .unwrap();
}

fn launcher_closes_with_its_pane(t: Desktop, cx: &mut gpui::AsyncApp) {
    t.handle
        .update(cx, |app, win, cx| {
            app.choose_launch_default(None, Some(LaunchDefault::Ask), cx);
            let id = app.active().unwrap();
            app.split_in_direction(id, false, win, cx);
            assert!(app.overlays.launcher.is_some());
            app.close_now(id, cx);
            assert!(app.overlays.launcher.is_none());
        })
        .unwrap();
}

pub(super) async fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    ssh_host_key_prompt(t, cx);
    t.press(shortcut!("n"), cx);
    let root = handle
        .update(cx, |app, _, cx| {
            assert!(matches!(
                app.overlays.launcher,
                Some((crate::workspace::LaunchTarget::Current(_), _))
            ));
            assert_eq!(app.tabs.len(), 1);
            app.choose_launch_default(None, Some(LaunchDefault::Shell), cx);
            app.project_root().unwrap().to_owned()
        })
        .unwrap();
    t.press("escape", cx);
    let plus = point(px(230.), px(86.));
    t.mouse_gesture(MouseButton::Right, plus, plus, cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                crate::workspace::LaunchTarget::Workspace(root.clone())
            );
            assert_eq!(app.tabs.len(), 1);
        })
        .unwrap();
    t.press("escape", cx);
    t.gesture(plus, plus, cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.current().unwrap().cwd, root);
            app.choose_launch_default(Some(&root), Some(LaunchDefault::Ask), cx);
        })
        .unwrap();
    t.open_root_launcher(cx);
    t.press("escape", cx);
    handle
        .update(cx, |app, _, cx| {
            app.hosts.current_mut().agents.clear();
            app.choose_launch_default(Some(&root), Some(LaunchDefault::Agent(Agent::Pi)), cx);
        })
        .unwrap();
    t.open_root_launcher(cx);
    t.press("escape", cx);
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.tabs.len(), 2);
            app.choose_launch_default(Some(&root), None, cx);
        })
        .unwrap();
    t.press(shortcut!("n"), cx);
    handle
        .update(cx, |app, _, _| {
            assert_eq!(app.tabs.len(), 3);
            assert!(app.overlays.launcher.is_none());
            assert_eq!(app.active(), Some(3));
        })
        .unwrap();
    launcher_closes_with_its_pane(t, cx);
    menu_commands_close_the_search(t, cx);
    pane_header_closes_one_tab(t, cx);
    resume_without_detection(t, cx).await;
}

pub(super) async fn live_agent(t: Desktop, cx: &mut gpui::AsyncApp) {
    let h = t.handle;
    live::until(h, cx, "Pi detection", |app| {
        app.hosts.current().agents.contains(&Agent::Pi)
    })
    .await;
    h.update(cx, |app, _, cx| {
        let root = app.project_root().unwrap().to_owned();
        app.choose_launch_default(Some(&root), Some(LaunchDefault::Agent(Agent::Pi)), cx);
    })
    .unwrap();
    t.click(230., 86., cx);
    live::until(h, cx, "workspace Pi launch", |app| {
        app.tabs.len() == 2
            && app.tabs[0].agent.is_none()
            && app.tabs[1].agent == Some(Agent::Pi)
            && app.tabs[1].directory == app.tabs[0].directory
            && app.active() == Some(2)
    })
    .await;
    // A new workspace starts the global default.
    h.update(cx, |app, win, cx| {
        app.choose_launch_default(None, Some(LaunchDefault::Agent(Agent::Pi)), cx);
        app.new_in_workspace(TMP.into(), win, cx);
        assert_eq!(app.project_root(), Some(TMP));
    })
    .unwrap();
    live::until(h, cx, "new workspace Pi launch", |app| {
        app.tabs.len() == 3 && app.current().unwrap().agent == Some(Agent::Pi)
    })
    .await;
    // So do a split and every pane an arrangement adds.
    h.update(cx, |app, win, cx| {
        app.split_in_direction(app.active().unwrap(), false, win, cx);
        assert_eq!(app.panes().len(), 2);
        app.arrange(crate::panes::Arrangement::Grid, win, cx);
        assert_eq!(app.panes().len(), 4);
    })
    .unwrap();
    live::until(h, cx, "Pi in every pane", |app| {
        app.panes()
            .iter()
            .all(|&id| app.tabs.get(id).unwrap().agent == Some(Agent::Pi))
    })
    .await;
}
