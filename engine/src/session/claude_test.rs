use super::*;
use std::time::{Duration, Instant};

fn screen(session: &Session) -> String {
    session
        .term
        .lock()
        .grid()
        .display_iter()
        .map(|cell| cell.c)
        .collect()
}

fn until(session: &Session, what: &str, predicate: impl Fn(&Activity) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let _ = session.take_update(&crate::colors::DARK);
        {
            let state = session.proxy.state.lock();
            if predicate(&state.activity) {
                return;
            }
            assert!(
                Instant::now() < end,
                "{what}: agent={:?} id={:?} status={:?} screen={}",
                state.activity.agent(),
                state.activity.session_id(),
                state.activity.current(),
                screen(session).trim_end()
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn signed_id(session: &Session) -> SessionId {
    until(session, "signed Claude session", |a| {
        a.agent() == Some(Agent::Claude) && a.signed_id().is_some()
    });
    session
        .proxy
        .state
        .lock()
        .activity
        .signed_id()
        .unwrap()
        .clone()
}

fn exit(session: &Session) {
    session.input(b"/exit".to_vec());
    std::thread::sleep(Duration::from_millis(500));
    session.input(b"\r".to_vec());
    until(session, "Claude exit", |a| a.agent().is_none());
}

// A directory the user already trusts in Claude and Codex, so no trust dialog appears.
pub(super) fn trusted_directory() -> String {
    #[cfg(windows)]
    return format!(
        "{}/_projects",
        crate::host::start_directory(&crate::host::test_host(), None).unwrap()
    );
    #[cfg(not(windows))]
    return std::env::home_dir()
        .unwrap()
        .join("_projects")
        .to_str()
        .unwrap()
        .into();
}

#[test]
#[ignore = "requires real interactive Claude in a trusted directory and sends one short prompt"]
fn claude_hooks_report_status_and_the_session_restores_by_id() {
    status_and_restore(&crate::host::test_host());
}

#[test]
#[cfg(windows)]
#[ignore = "requires real interactive Claude in a trusted directory and sends one short prompt"]
fn claude_reports_status_and_restores_over_ssh() {
    let _turn = crate::host::ssh::tests::turn();
    let linux = remote::tests::Linux::start("");
    status_and_restore(&linux.server.host());
}

fn status_and_restore(host: &crate::host::Host) {
    let size = WindowSize {
        num_cols: 130,
        num_lines: 36,
        cell_width: 8,
        cell_height: 16,
    };
    let directory = trusted_directory();
    let launch = |launch| {
        Session::launch(host, &directory, size, Some(launch), &Default::default())
            .unwrap()
            .0
    };
    // The SessionStart hook signs the session ID through the per-terminal plugin.
    let first = launch(Launch::New(Agent::Claude));
    let id = signed_id(&first);
    eprintln!("started={id}");
    first.input(b"Reply with only the word pong.".to_vec());
    std::thread::sleep(Duration::from_millis(500));
    first.input(b"\r".to_vec());
    until(&first, "running", |a| a.current() == Status::Running);
    until(&first, "done", |a| a.current() == Status::Done);
    assert_eq!(signed_id(&first), id);
    exit(&first);
    assert!(
        crate::ai::recovery::check_session(
            host,
            &directory,
            Agent::Claude,
            &id,
            &crate::host::Query::default(),
            None,
        )
        .unwrap()
    );
    // Restore resumes the exact ID through the guarded wrapper.
    let restored = launch(Launch::Restore(Agent::Claude, id.clone()));
    assert_eq!(signed_id(&restored), id);
    // The ID arrives before Claude has drawn the restored conversation.
    // Read the screen without the state lock: output holds the grid lock while it reports.
    let end = Instant::now() + Duration::from_secs(60);
    while !screen(&restored).contains("pong") {
        assert!(
            Instant::now() < end,
            "restored reply: {}",
            screen(&restored)
        );
        let _ = restored.take_update(&crate::colors::DARK);
        std::thread::sleep(Duration::from_millis(50));
    }
    exit(&restored);
}
