use super::*;
use gpui::WindowHandle;

type Handle = WindowHandle<Workspace>;

#[path = "restart.rs"]
pub(super) mod restart;

#[cfg(windows)]
#[path = "ime.rs"]
mod ime;

pub(super) async fn until(
    handle: Handle,
    cx: &mut gpui::AsyncApp,
    phase: &str,
    check: impl Fn(&Workspace) -> bool,
) {
    until_for(handle, cx, phase, Duration::from_secs(43), check).await;
}

async fn until_for(
    handle: Handle,
    cx: &mut gpui::AsyncApp,
    phase: &str,
    timeout: Duration,
    check: impl Fn(&Workspace) -> bool,
) {
    let start = Instant::now();
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(150))
            .await;
        if handle
            .update(cx, |app, _, _| {
                if start.elapsed() >= timeout {
                    for (index, t) in app.tabs.iter().enumerate() {
                        let text = screen(t);
                        eprintln!(
                            "pane {} {:?} {:?} id={} text={} error={}",
                            index + 1,
                            t.agent,
                            t.status,
                            t.thread.is_some(),
                            text.trim().len(),
                            text.contains("Error")
                        );
                        if t.agent == Some(Agent::OpenCode) {
                            let lower = text.to_ascii_lowercase();
                            let hints: Vec<_> = [
                                "error",
                                "network",
                                "timeout",
                                "connection",
                                "retry",
                                "quota",
                                "rate limit",
                                "unauthorized",
                                "login",
                                "api key",
                                "permission",
                                "trust",
                                "ctrl+p",
                                "build",
                            ]
                            .into_iter()
                            .filter(|&hint| lower.contains(hint))
                            .collect();
                            eprintln!(
                                "OpenCode signed={} home={} hints={hints:?}",
                                t.session.resume_target(None).is_some(),
                                text.contains("Ask anything")
                            );
                        }
                    }
                    panic!("{phase}: timed out, app error={}", app.error.is_some());
                }
                check(app)
            })
            .unwrap()
        {
            break;
        }
    }
}

pub(super) fn screen(tab: &Tab) -> String {
    tab.session
        .grid_lock()
        .grid()
        .display_iter()
        .map(|c| c.c)
        .collect()
}

// Never acknowledge permission or trust dialogs in a live test.
fn skip_codex_update(t: &Tab, skipped: &std::cell::Cell<bool>) {
    if t.agent == Some(Agent::Codex) && !skipped.get() && t.status == Status::Waiting {
        let text = screen(t);
        if text.contains("Update available")
            && text.contains("Skip until next version")
            && text.contains("esc skip")
        {
            t.session.input(vec![27]);
            skipped.set(true);
        }
    }
}

// Live modes require explicit opt-in. The original mode submits only to Pi.
pub(super) async fn run(handle: Handle, cx: &mut gpui::AsyncApp) {
    #[cfg(windows)]
    if matches!(
        std::env::var("N2N_TEST_LIVE").as_deref(),
        Ok("ime" | "ime-stream")
    ) {
        return ime::run(handle, cx).await;
    }
    if std::env::var("N2N_TEST_LIVE").as_deref() == Ok("four") {
        return four(handle, cx).await;
    }
    let window: AnyWindowHandle = handle.into();
    let resume_tab = std::env::var("N2N_TEST_LIVE").as_deref() == Ok("resume-tab");
    let file_draft = std::env::var("N2N_TEST_LIVE").as_deref() == Ok("file-draft");
    until(handle, cx, "probe", |a| {
        a.host().agents.contains(&Agent::Pi)
            && (file_draft || resume_tab || a.host().agents.contains(&Agent::Codex))
    })
    .await;
    handle
        .update(cx, |app, _, cx| {
            app.settings.auto_allow.insert("pi".into(), false);
            assert_eq!(app.project_root(), Some(HOME.as_str()));
            app.launch_at(
                PROJECTS.clone(),
                None,
                Some(crate::session::Launch::New(Agent::Pi)),
                cx,
            );
        })
        .unwrap();
    until(handle, cx, "Pi startup", |app| {
        let tab = app.current().unwrap();
        tab.agent == Some(Agent::Pi) && tab.thread.is_some()
    })
    .await;
    cx.background_executor().timer(Duration::from_secs(2)).await;
    if file_draft {
        let desktop = Desktop { handle, window };
        desktop.open_explorer(cx);
        super::explorer::send_draft(desktop, true, cx).await;
        handle.update(cx, |_, win, _| win.remove_window()).unwrap();
        return;
    }
    handle
        .update(cx, |app, _, _| {
            app.active_session()
                .unwrap()
                .input(b"Reply only N2NLIVEOK. No tools or file access.".to_vec())
        })
        .unwrap();
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    handle
        .update(cx, |app, _, cx| {
            app.active_session().unwrap().input(b"\r".to_vec());
            app.activate(1, cx);
        })
        .unwrap();
    // Completion can precede the last PTY redraw. Hibernation requires
    // both a completed turn and a drained output queue.
    until(handle, cx, "Pi completion and idle launcher", |a| {
        let tab = &a.tabs[1];
        tab.status == Status::Done
            && tab
                .thread
                .as_ref()
                .is_some_and(|id| tab.session.idle_launcher(Agent::Pi, id).is_some())
    })
    .await;
    if resume_tab {
        super::activity::resume_pi(Desktop { handle, window }, cx).await;
        handle.update(cx, |_, win, _| win.remove_window()).unwrap();
        return;
    }
    let (thread, check) = handle
        .update(cx, |app, _, _| {
            assert!(app.alerts.inbox.unread() > 0);
            let thread = app.tabs[1].thread.clone().unwrap();
            assert!(app.tabs[1].display_name().contains("N2NLIVEOK"));
            let item = app
                .hosts
                .current()
                .history
                .entries()
                .iter()
                .find(|h| h.id == thread)
                .unwrap();
            assert_eq!(item.project_root(), *HOME);
            assert_eq!(item.directory, *PROJECTS);
            eprintln!("Pi completed in a child directory");
            assert!(app.test_idle(2).is_none());
            app.settings.hibernate = true;
            (
                thread,
                app.test_idle(2)
                    .expect("completed, idle, verified launcher"),
            )
        })
        .unwrap();
    let ok = check.check(
        &zoneterm_engine::host::Host::Wsl("Ubuntu_26".into()),
        &zoneterm_engine::host::Query::default(),
    );
    assert!(
        ok,
        "saved session with no child processes should be eligible"
    );
    handle
        .update(cx, |app, win, cx| {
            app.settings.toggle_auto_allow(Agent::Pi);
            assert!(app.settings.auto_allow(Agent::Pi));
            let original = app.tabs[1]
                .session
                .input_target(Some(Agent::Pi), Some(thread.clone()))
                .unwrap();
            app.hibernate(&check, cx);
            assert!(app.tabs[1].idle.sleeping);
            assert!(!original.matches(&app.tabs[1].session));
            eprintln!("Pi hibernated");
            // Waking an existing tab must not require startup restoration.
            app.settings.restore_ai = false;
            app.open_history(win, cx);
            app.commit(thread.as_str(), cx);
        })
        .unwrap();
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            win.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
        })
        .unwrap();
    until(handle, cx, "Pi resume", |a| {
        let t = a.current().unwrap();
        assert!(!t.launch_policy.auto_approves(Agent::Pi));
        !t.idle.sleeping && t.thread.as_ref() == Some(&thread) && screen(t).contains("N2NLIVEOK")
    })
    .await;
    // Inspect only the foreground Pi launched for this exact resume. No environment
    // values leave WSL. A copied policy on the tab alone does not prove it was used.
    let check_policy =
        zoneterm_engine::host::command(&zoneterm_engine::host::Host::Wsl("Ubuntu_26".into()), "~")
            .unwrap()
            .args([
                "/bin/sh",
                "-c",
                r#"
resume=$(printf 'zoneterm\n--restore-agent\npi\n%s/_projects\n--session\n%s' "$HOME" "$1")
for shell in /proc/[0-9]*; do
    case $(cat "$shell/comm" 2>/dev/null) in sh|dash|bash) ;; *) continue ;; esac
    [ "$(tr '\0' '\n' < "$shell/cmdline" 2>/dev/null | tail -n 6)" = "$resume" ] || continue
    stat=$(cat "$shell/stat" 2>/dev/null) || continue
    set -- ${stat##*) }
    [ "$(cat "/proc/$6/comm" 2>/dev/null)" = pi ] || continue
    tr '\0' '\n' < "/proc/$6/environ" | grep -qx N2N_PI_AUTO=0
    exit
done
exit 2
"#,
                "n2n-check",
            ])
            .arg(thread.as_str())
            .status()
            .unwrap();
    assert!(check_policy.success(), "resumed Pi policy: {check_policy}");
    eprintln!("Pi resumed, original permissions and history verified");
    handle
        .update(cx, |app, win, cx| {
            use alacritty_terminal::{
                index::Side,
                selection::{Selection, SelectionType},
            };
            let mut term = app.active_session().unwrap().grid_lock();
            let cells: Vec<_> = term.grid().display_iter().collect();
            let found = cells
                .windows(9)
                .find(|cells| cells.iter().map(|c| c.c).eq("N2NLIVEOK".chars()))
                .unwrap();
            let mut s = Selection::new(SelectionType::Simple, found[0].point, Side::Left);
            s.update(found[8].point, Side::Right);
            term.selection = Some(s);
            drop(term);
            app.open_handoff(win, cx);
            assert!(app.overlays.handoff.is_some());
            let source = app.tabs.active;
            app.open_from_notification(1, win, cx);
            assert_eq!(app.tabs.active, source);
            app.confirm_handoff(&handoff::HandoffStep::Create, win, cx);
            let target = app.tabs.active;
            assert_ne!(target, source);
            app.open_from_notification(1, win, cx);
            assert_eq!(app.tabs.active, target);
        })
        .unwrap();
    let skipped = std::cell::Cell::new(false);
    until(handle, cx, "Codex startup", |a| {
        if let Some(t) = a.current() {
            skip_codex_update(t, &skipped);
        }
        a.current()
            .is_some_and(|t| t.agent == Some(Agent::Codex) && t.thread.is_some())
    })
    .await;
    cx.background_executor().timer(Duration::from_secs(3)).await;
    handle
        .update(cx, |app, win, cx| {
            let step = app
                .overlays
                .handoff
                .as_ref()
                .unwrap()
                .step(app.current())
                .unwrap();
            app.confirm_handoff(&step, win, cx);
            assert!(app.overlays.handoff.is_none());
        })
        .unwrap();
    until(handle, cx, "Codex draft", |a| {
        screen(a.current().unwrap()).contains("N2NLIVEOK")
    })
    .await;
    handle
        .update(cx, |app, win, cx| {
            assert_ne!(app.current().unwrap().status, Status::Running);
            let target = app.tabs.active.unwrap();
            app.split_right(target, 1, cx);
            app.open(TMP.into(), cx);
            app.activate(target, cx);
            assert_eq!(app.project_roots().count(), 2);
            app.settings.restore_ai = false;
            app.save_layout();
            let count = app.tabs.len();
            let layout = app.panes().len();
            eprintln!("handoff verified; restoring {count} tabs in {layout} panes");
            while let Some(id) = app.tabs.last().map(|tab| tab.id) {
                app.close_now(id, cx);
            }
            app.storage.flush();
            let snapshot = crate::workspace::restore::Snapshot::load(&app.hosts.current().id);
            assert!(app.restore_layout(snapshot, cx));
            assert_eq!((app.tabs.len(), app.panes().len()), (count, layout));
            assert_eq!(app.project_roots().count(), 2);
            assert_eq!(app.project_root(), Some(HOME.as_str()));
            assert!(app.tabs.iter().all(|t| t.agent.is_none()));
            // Confirm twice before the PTY worker can report the new identity.
            let directory = app
                .hosts
                .current()
                .history
                .entries()
                .iter()
                .find(|h| h.id == thread)
                .unwrap()
                .directory
                .clone();
            app.restore_history(directory.clone(), Agent::Pi, thread.clone(), cx);
            let pending = app.tabs.active;
            assert_eq!(app.tabs.len(), count + 1);
            assert_eq!(app.current().unwrap().thread, None);
            let other = app.tabs[0].id;
            app.open_from_notification(other, win, cx);
            assert_eq!(app.tabs.active, Some(other));
            app.restore_history(directory, Agent::Pi, thread.clone(), cx);
            assert_eq!(app.tabs.active, pending);
            assert_eq!(app.tabs.len(), count + 1);
        })
        .unwrap();
    until(handle, cx, "duplicate history request", |app| {
        app.current().unwrap().thread.as_ref() == Some(&thread)
            && app.project_root() == Some(HOME.as_str())
            && app.current().unwrap().cwd == *PROJECTS
    })
    .await;
    handle
        .update(cx, |app, _, cx| {
            eprintln!("History restored the original workspace and child cwd");
            app.sidebar.width = Some(275.);
            app.open_project_tree(cx);
            while app.project_roots().next().is_some() {
                app.close_project(0, cx);
            }
            app.save_layout();
            app.storage.flush();
            app.sidebar.width = None;
            app.sidebar.tree = None;
            let saved = restore::Snapshot::load(&app.hosts.current().id);
            assert!(app.restore_layout(saved, cx));
            assert_eq!(app.sidebar.width, Some(275.));
            assert!(app.sidebar.tree.is_some());
            assert_eq!(app.tabs.len(), 1);
            eprintln!("Empty layout retained sidebar width and directory tree");
        })
        .unwrap();
    handle.update(cx, |_, win, _| win.remove_window()).unwrap();
}

pub(super) type Clients = &'static [(Agent, &'static str)];

// Each pane has its own marker, including when the same CLI runs twice.
pub(super) const CODEX_PAIR: [(Agent, &str); 2] =
    [(Agent::Codex, "CEDAR"), (Agent::Codex, "LOTUS")];
pub(super) const OPENCODE_PAIR: [(Agent, &str); 2] =
    [(Agent::OpenCode, "CEDAR"), (Agent::OpenCode, "LOTUS")];
pub(super) const FOUR_CLIENTS: [(Agent, &str); 4] = [
    (Agent::Codex, "MAPLE"),
    (Agent::Claude, "CORAL"),
    (Agent::Pi, "BIRCH"),
    (Agent::Antigravity, "DUNE"),
];

fn clients_available(clients: Clients, installed: &[Agent]) -> bool {
    clients.iter().all(|(agent, _)| installed.contains(agent))
}

fn layout_for(clients: Clients) -> crate::panes::Arrangement {
    if clients.len() == 4 {
        crate::panes::Arrangement::Grid
    } else {
        crate::panes::Arrangement::Columns
    }
}

#[test]
fn live_grid_requires_the_named_clients_regardless_of_count_or_order() {
    let mut installed = FOUR_CLIENTS.map(|(agent, _)| agent).to_vec();
    installed.reverse();
    installed.push(Agent::Codex);
    assert!(clients_available(&FOUR_CLIENTS, &installed));
    installed.remove(0);
    assert!(!clients_available(&FOUR_CLIENTS, &installed));
    assert!(!clients_available(&OPENCODE_PAIR, &installed));
    assert!(clients_available(&OPENCODE_PAIR, &[Agent::OpenCode]));
}

#[cfg(windows)]
async fn open_four(handle: Handle, cx: &mut gpui::AsyncApp) {
    open_clients(handle, cx, &FOUR_CLIENTS).await;
}

async fn open_clients(handle: Handle, cx: &mut gpui::AsyncApp, clients: Clients) {
    until(handle, cx, "CLI discovery", |app| {
        clients_available(clients, &app.hosts.current().agents)
    })
    .await;
    handle
        .update(cx, |app, win, cx| {
            while let Some(id) = app.tabs.active {
                app.close_now(id, cx);
            }
            for &(agent, _) in clients {
                app.launch_at(
                    app.hosts.current().directory.clone(),
                    app.tabs.active,
                    Some(crate::session::Launch::New(agent)),
                    cx,
                );
            }
            assert_eq!(app.panes().len(), clients.len());
            assert_eq!(app.tabs.len(), clients.len());
            app.arrange_with(layout_for(clients), None, win, cx);
        })
        .unwrap();
    let skipped = std::cell::Cell::new(false);
    let ready = |app: &Workspace| {
        for tab in &app.tabs {
            skip_codex_update(tab, &skipped);
        }
        app.tabs.len() == clients.len()
            && app.tabs.iter().zip(clients).all(|(tab, &(agent, _))| {
                let text = screen(tab);
                tab.agent == Some(agent)
                    && tab.status != Status::Waiting
                    && text.trim().len() > 48
                    && (agent != Agent::OpenCode || text.contains("Ask anything"))
            })
    };
    until(handle, cx, "CLI startup", &ready).await;
    cx.background_executor().timer(Duration::from_secs(3)).await;
    // An update prompt can arrive after the first interactive frame.
    until(handle, cx, "clients ready for drafts", ready).await;
}

async fn prepare_turns(handle: Handle, cx: &mut gpui::AsyncApp, prompt: impl Fn(&str) -> String) {
    prepare_client_turns(handle, cx, &FOUR_CLIENTS, prompt).await;
}

async fn prepare_client_turns(
    handle: Handle,
    cx: &mut gpui::AsyncApp,
    clients: Clients,
    prompt: impl Fn(&str) -> String,
) {
    open_clients(handle, cx, clients).await;
    handle
        .update(cx, |app, _, _| {
            for (tab, &(_, word)) in app.tabs.iter().zip(clients) {
                assert!(
                    !tab.exited && tab.status != Status::Waiting,
                    "{:?} not ready for a draft",
                    tab.agent
                );
                tab.session.input(prompt(word).into_bytes());
            }
        })
        .unwrap();
    until(handle, cx, "isolated drafts", |app| {
        app.tabs
            .iter()
            .zip(clients)
            .all(|(tab, &(agent, word))| tab.agent == Some(agent) && screen(tab).contains(word))
    })
    .await;
    // Let paste detection settle before Enter, especially in Codex.
    cx.background_executor().timer(Duration::from_secs(1)).await;
}

fn submit_turns(handle: Handle, cx: &mut gpui::AsyncApp, indices: impl IntoIterator<Item = usize>) {
    handle
        .update(cx, |app, _, _| {
            for i in indices {
                assert!(!app.tabs[i].exited && app.tabs[i].status != Status::Waiting);
                app.tabs[i].session.input(vec![b'\r']);
            }
        })
        .unwrap();
}

// Exercise independent streams with real clients. No tools, approvals or retries.
async fn four(handle: Handle, cx: &mut gpui::AsyncApp) {
    let window: AnyWindowHandle = handle.into();
    prepare_turns(handle, cx, |word| {
        format!("Reply only with {word} repeated twice joined by a single dash. No tools or files.")
    })
    .await;
    submit_turns(handle, cx, 0..FOUR_CLIENTS.len());
    switches(handle, window, cx).await;
    until(handle, cx, "four independent completions", |app| {
        app.tabs.iter().zip(FOUR_CLIENTS).all(|(tab, (_, word))| {
            tab.status == Status::Done && screen(tab).contains(&format!("{word}-{word}"))
        })
    })
    .await;
    switches(handle, window, cx).await;
    handle
        .update(cx, |app, win, _| {
            let mut ids = std::collections::HashSet::new();
            for (tab, (agent, word)) in app.tabs.iter().zip(FOUR_CLIENTS) {
                assert_eq!(tab.agent, Some(agent));
                assert_eq!(tab.status, Status::Done);
                assert!(ids.insert(tab.thread.as_ref().expect("missing session ID")));
                assert_ne!(tab.display_name(), agent.label());
                for (_, other) in FOUR_CLIENTS {
                    if word != other {
                        assert!(
                            !screen(tab).contains(other) && !tab.display_name().contains(other)
                        );
                    }
                }
                eprintln!(
                    "{agent:?}: done, id={}, title={}",
                    tab.thread.is_some(),
                    tab.display_name() != agent.label()
                );
            }
            win.remove_window();
        })
        .unwrap();
}

async fn switches(handle: Handle, window: AnyWindowHandle, cx: &mut gpui::AsyncApp) {
    let mut times = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..40 {
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
        let start = Instant::now();
        window
            .update(cx, |_, win, cx| {
                assert!(win.dispatch_keystroke(Keystroke::parse("ctrl-tab").unwrap(), cx));
                win.draw(cx).clear(cx);
            })
            .unwrap();
        times.push(start.elapsed());
        handle
            .update(cx, |app, win, _| {
                assert!(app.focus.is_focused(win));
                assert!(seen.insert(app.tabs.active.unwrap()));
                if seen.len() == FOUR_CLIENTS.len() {
                    seen.clear();
                }
            })
            .unwrap();
    }
    times.sort_unstable();
    eprintln!(
        "Ctrl+Tab dispatch and draw: median {:?}, p95 {:?}",
        times[19], times[37]
    );
}
