//! Two separate application processes. Only the first sends model prompts.
use super::*;
use std::{fs, sync::OnceLock};

const EXPECTED: &str = "expected-panes.json";

// Some clients put spaces around the requested dash. Never match the prompt itself.
fn has_reply(text: &str, word: &str, nonce: u32) -> bool {
    let number = nonce.to_string();
    text.split(word).skip(1).any(|tail| {
        tail.trim_start()
            .strip_prefix('-')
            .and_then(|s| s.trim_start().strip_prefix(&number))
            .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
    })
}

#[test]
fn reply_requires_both_the_pane_marker_and_the_run_number() {
    assert!(has_reply("BIRCH - 36220", "BIRCH", 36220));
    assert!(has_reply("BIRCH-36220", "BIRCH", 36220));
    assert!(!has_reply(
        "BIRCH followed by a dash then 36220",
        "BIRCH",
        36220
    ));
    assert!(!has_reply("BIRCH-362201", "BIRCH", 36220));
    assert!(!has_reply("MAPLE-36220", "BIRCH", 36220));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    Save,
    Load,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Evidence {
    nonce: u32,
    panes: Vec<(Agent, crate::SessionId)>,
}

async fn complete_turns(handle: Handle, cx: &mut gpui::AsyncApp, clients: Clients, nonce: u32) {
    let count = clients.len();
    prepare_client_turns(handle, cx, clients, |word| {
        if clients == CODEX_PAIR && word == clients[0].1 {
            return format!("Spawn one subagent to reply OK without tools. Wait for its reply. Then reply only with {word} followed by a dash then {nonce}. No files or shell commands.");
        }
        format!("Reply only with {word} followed by a dash then {nonce}. No tools or files.")
    })
    .await;
    if clients == OPENCODE_PAIR {
        // The untouched pane must not inherit the other client's first turn.
        let running = |tab: &crate::Tab| {
            tab.status == Status::Running
                && tab.thread.is_some()
                && tab.session.resume_target(None).is_some()
        };
        submit_turns(handle, cx, [0]);
        until(handle, cx, "first OpenCode turn", |app| {
            assert_eq!(app.tabs[1].status, Status::Idle);
            assert!(app.tabs[1].thread.is_none());
            running(&app.tabs[0])
        })
        .await;
        eprintln!("First OpenCode pane running independently");
        submit_turns(handle, cx, [1]);
        until(handle, cx, "second OpenCode turn", |app| {
            running(&app.tabs[1])
        })
        .await;
    } else {
        submit_turns(handle, cx, 0..count);
    }
    let previous = std::cell::RefCell::new(vec![None; count]);
    until_for(
        handle,
        cx,
        "distinct saved conversations",
        Duration::from_secs(120),
        |app| {
            let mut states = previous.borrow_mut();
            for (index, (tab, &(agent, word))) in app.tabs.iter().zip(clients).enumerate() {
                assert_eq!(tab.agent, Some(agent));
                let reply = has_reply(&screen(tab), word, nonce);
                let state = (tab.status, tab.thread.is_some(), reply);
                if states[index] != Some(state) {
                    eprintln!(
                        "pane {} {agent:?}: {:?}, id={}, signed={}, reply={reply}",
                        index + 1,
                        state.0,
                        state.1,
                        tab.session.resume_target(None).is_some(),
                    );
                    states[index] = Some(state);
                }
            }
            states
                .iter()
                .all(|s| *s == Some((Status::Done, true, true)))
        },
    )
    .await;
}

impl Phase {
    pub(crate) fn directory(self) -> PathBuf {
        static DIR: OnceLock<PathBuf> = OnceLock::new();
        DIR.get_or_init(|| {
            let dir = PathBuf::from(
                std::env::var_os("N2N_TEST_RESTART_DIR").expect("set N2N_TEST_RESTART_DIR"),
            );
            let temp = std::env::temp_dir().canonicalize().unwrap();
            assert_eq!(dir.parent().unwrap().canonicalize().unwrap(), temp);
            assert!(
                dir.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("n2n-restart-")
            );
            match self {
                Self::Save => fs::create_dir(&dir).expect("use a fresh restart test directory"),
                Self::Load => {
                    assert_eq!(dir.canonicalize().unwrap().parent(), Some(temp.as_path()));
                    assert!(dir.join(EXPECTED).is_file());
                }
            }
            dir
        })
        .clone()
    }

    /// Whether `dir` waits for the second process.
    pub(crate) fn keeps(self, dir: &Path) -> bool {
        self == Self::Save && dir.join(EXPECTED).is_file()
    }

    pub(crate) async fn run(self, handle: Handle, cx: &mut gpui::AsyncApp, clients: Clients) {
        let file = self.directory().join(EXPECTED);
        let count = clients.len();
        let pair = clients == OPENCODE_PAIR;
        let check_lazy = self == Self::Load && clients == FOUR_CLIENTS;
        let expected = match self {
            Self::Save => {
                until(handle, cx, "initial shell", |app| app.current().is_some()).await;
                handle
                    .update(cx, |app, _, cx| {
                        assert!(app.settings.restore_ai);
                        // Fit readable conversation transcripts on the test desktop.
                        app.zoom_terminal(-6, cx);
                    })
                    .unwrap();
                let nonce = std::process::id();
                complete_turns(handle, cx, clients, nonce).await;
                // OpenCode generates the session title independently of the reply.
                if pair {
                    until(handle, cx, "OpenCode session titles", |app| {
                        app.tabs.iter().all(|tab| tab.conversation_title.is_some())
                    })
                    .await;
                }
                handle
                    .update(cx, |app, _, _| {
                        let mut ids = std::collections::HashSet::new();
                        for (tab, &(agent, marker)) in app.tabs.iter().zip(clients) {
                            assert_eq!(tab.agent, Some(agent));
                            let thread = tab.thread.as_ref().unwrap();
                            assert!(ids.insert(thread));
                            if pair {
                                assert!(thread.as_str().starts_with("ses_"));
                            }
                            assert!(tab.display_name() != agent.label());
                            for &(_, word) in clients {
                                if word != marker {
                                    assert!(!tab.display_name().contains(word));
                                }
                            }
                        }
                        let panes = app
                            .panes()
                            .visible()
                            .iter()
                            .map(|id| {
                                let tab = app.tabs.get(*id).unwrap();
                                (tab.agent.unwrap(), tab.thread.clone().unwrap())
                            })
                            .collect();
                        Evidence { nonce, panes }
                    })
                    .unwrap()
            }
            Self::Load => serde_json::from_slice(&fs::read(&file).unwrap()).unwrap(),
        };
        assert_eq!(expected.panes.len(), count);
        for ((agent, _), (required, _)) in expected.panes.iter().zip(clients) {
            assert_eq!(agent, required);
        }
        let skipped = std::cell::Cell::new(false);
        let reported = std::cell::Cell::new(false);
        let started = Instant::now();
        until(handle, cx, "pane identities and replies", |app| {
            if started.elapsed().as_secs() >= 7 && !reported.replace(true) {
                for (index, (id, (agent, thread))) in app
                    .panes()
                    .visible()
                    .iter()
                    .zip(&expected.panes)
                    .enumerate()
                {
                    let tab = app.tabs.get(*id).unwrap();
                    let word = clients[index].1;
                    eprintln!(
                        "pane {} {agent:?} exact={}, signed={}, reply={}",
                        index + 1,
                        tab.thread.as_ref() == Some(thread),
                        tab.session.resume_target(None).is_some(),
                        has_reply(&screen(tab), word, expected.nonce)
                    );
                }
            }
            for tab in &app.tabs {
                skip_codex_update(tab, &skipped);
            }
            app.panes().visible().len() == count
                && app
                    .panes()
                    .visible()
                    .iter()
                    .zip(&expected.panes)
                    .enumerate()
                    .all(|(index, (id, (agent, thread)))| {
                        let tab = app.tabs.get(*id).unwrap();
                        let text = screen(tab);
                        let word = clients[index].1;
                        tab.session
                            .resume_target(None)
                            .is_some_and(|(a, id, _)| a == *agent && &id == thread)
                            && tab.agent == Some(*agent)
                            && tab.thread.as_ref() == Some(thread)
                            && has_reply(&text, word, expected.nonce)
                    })
        })
        .await;
        if self == Self::Load {
            // Some clients briefly report work while loading the old transcript.
            until(handle, cx, "restored clients ready for input", |app| {
                for tab in &app.tabs {
                    skip_codex_update(tab, &skipped);
                }
                app.tabs
                    .iter()
                    .all(|tab| matches!(tab.status, Status::Idle | Status::Done))
            })
            .await;
            eprintln!("All {count} restored conversations settled before input");
            // Route a distinct unsent draft through the active terminal on every switch.
            let window: AnyWindowHandle = handle.into();
            for _ in clients {
                window
                    .update(cx, |_, win, cx| {
                        assert!(win.dispatch_keystroke(Keystroke::parse("ctrl-tab").unwrap(), cx));
                        win.draw(cx).clear(cx);
                    })
                    .unwrap();
                handle
                    .update(cx, |app, win, cx| {
                        assert!(app.focus.is_focused(win));
                        let index = app.tabs.index_of(app.tabs.active.unwrap()).unwrap();
                        app.commit(&format!("N2Ncheck{index}"), cx);
                    })
                    .unwrap();
            }
            until(handle, cx, "independent restored inputs", |app| {
                app.tabs.iter().enumerate().all(|(index, tab)| {
                    let text = screen(tab);
                    (0..count).all(|i| text.contains(&format!("N2Ncheck{i}")) == (i == index))
                })
            })
            .await;
            eprintln!("Ctrl+Tab and {count} isolated unsent drafts verified");
        }
        let confirmed = handle
            .update(cx, |app, win, cx| {
                assert!(app.settings.restore_ai);
                assert_eq!(app.tabs.len(), count);
                assert_eq!(app.project_root(), Some(PROJECTS.as_str()));
                assert!(app.panes().layout().mode() == layout_for(clients));
                for (index, id) in app.panes().visible().iter().enumerate() {
                    let tab = app.tabs.get(*id).unwrap();
                    assert_eq!(tab.cwd, *PROJECTS);
                    assert!(!tab.exited);
                    let text = screen(tab);
                    assert!(tab.thread.as_ref() == Some(&expected.panes[index].1));
                    for (other, &(_, word)) in clients.iter().enumerate() {
                        assert_eq!(text.contains(word), other == index);
                    }
                    eprintln!(
                        "pane {} {:?}: verified ID, cwd and isolated reply",
                        index + 1,
                        tab.agent.unwrap()
                    );
                }
                if !app.request_window_close(win, cx) {
                    assert!(self == Self::Load);
                    assert!(app.overlays.pending_close == Some(CloseTarget::Window));
                    let protected: Vec<_> = app
                        .tabs
                        .iter()
                        .filter(|tab| tab.protected())
                        .map(|tab| (tab.agent, tab.status))
                        .collect();
                    assert!(!protected.is_empty());
                    eprintln!("Confirming protected window close: {protected:?}");
                    app.confirm_close(CloseTarget::Window, win, cx);
                    app.storage.flush();
                    return true;
                }
                app.storage.flush();
                if self == Self::Save {
                    fs::write(&file, serde_json::to_vec(&expected).unwrap()).unwrap();
                }
                if check_lazy {
                    app.zoom_pane(app.tabs[2].id, win, cx);
                    let layout = crate::workspace::restore::Snapshot::capture(app);
                    while let Some(id) = app.tabs.active {
                        app.close_now(id, cx);
                    }
                    assert!(app.restore_layout(Some(layout), cx));
                    assert!(app.active_session().is_none());
                }
                false
            })
            .unwrap();
        if confirmed {
            return;
        }
        if pair && self == Self::Load {
            verify_opencode_history(handle, cx, &expected.panes[0].1).await;
        }
        if check_lazy {
            until(handle, cx, "visible Pi in zoomed layout", |app| {
                app.current().unwrap().thread.as_ref() == Some(&expected.panes[2].1)
            })
            .await;
            let claude = &expected.panes[1].1;
            handle
                .update(cx, |app, _, cx| {
                    assert_eq!(app.tabs.iter().filter(|t| t.idle.sleeping).count(), 3);
                    app.settings.restore_ai = false;
                    app.restore_history(PROJECTS.clone(), Agent::Claude, claude.clone(), cx);
                    assert_eq!(app.tabs.len(), count);
                })
                .unwrap();
            until(
                handle,
                cx,
                "manual history after disabling startup restore",
                |app| app.current().unwrap().thread.as_ref() == Some(claude),
            )
            .await;
            eprintln!("Lazy restore, blocked placeholder input and explicit history verified");
        }
        handle.update(cx, |_, win, _| win.remove_window()).unwrap();
    }
}

async fn verify_opencode_history(
    handle: Handle,
    cx: &mut gpui::AsyncApp,
    thread: &crate::SessionId,
) {
    let agent = Agent::OpenCode;
    handle
        .update(cx, |app, _, cx| {
            app.settings.restore_ai = false;
            let id = app.tabs[0].id;
            app.close_now(id, cx);
            app.restore_history(PROJECTS.clone(), agent, thread.clone(), cx);
            assert!(app.active_session().is_none());
        })
        .unwrap();
    until(handle, cx, "verified OpenCode history", |app| {
        app.current().is_some_and(|t| {
            t.thread.as_ref() == Some(thread) && t.session.resume_target(None).is_some()
        })
    })
    .await;
    let missing = crate::SessionId::parse(agent, "ses_000000000000MissingSession").unwrap();
    handle
        .update(cx, |app, _, cx| {
            app.restore_history(PROJECTS.clone(), agent, missing, cx);
            assert!(app.active_session().is_none());
        })
        .unwrap();
    until(
        handle,
        cx,
        "missing OpenCode record falls back to shell",
        |app| {
            app.current().is_some_and(|t| {
                !t.idle.sleeping
                    && t.pending_resume().is_none()
                    && t.agent.is_none()
                    && !screen(t).trim().is_empty()
            })
        },
    )
    .await;
    eprintln!("Verified OpenCode history and missing record fallback");
}
