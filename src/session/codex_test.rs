use super::*;
use std::time::{Duration, Instant};

fn until(session: &Session, predicate: impl Fn(&Activity) -> bool) {
    let end = Instant::now() + Duration::from_secs(22);
    loop {
        let _ = session.take_update(&crate::colors::DARK);
        {
            let state = session.proxy.state.lock();
            if predicate(&state.activity) {
                return;
            }
            assert!(
                Instant::now() < end,
                "agent={:?} id={:?} status={:?}",
                state.activity.agent(),
                state.activity.session_id(),
                state.activity.current()
            );
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn id(session: &Session) -> String {
    until(session, |a| a.signed_id().is_some());
    let state = session.proxy.state.lock();
    assert_eq!(state.activity.agent(), Some(Agent::Codex));
    state.activity.signed_id().unwrap().to_string()
}

fn quit(session: &Session) {
    session.input(b"\x03".to_vec());
    std::thread::sleep(Duration::from_millis(200));
    session.input(b"\x03".to_vec());
    until(session, |a| a.agent().is_none() && a.session_id().is_none());
}

fn slash(session: &Session, command: &str) {
    session.input(command.as_bytes().to_vec());
    std::thread::sleep(Duration::from_millis(400));
    session.input(b"\r".to_vec());
    std::thread::sleep(Duration::from_millis(800));
}

// Check against Codex's own /status dialog, without sending a model prompt.
fn verify_status(session: &Session, expected: &str) {
    fn contains(session: &Session, text: &str) -> bool {
        session
            .term
            .lock()
            .grid()
            .display_iter()
            .map(|cell| cell.c)
            .collect::<String>()
            .contains(text)
    }
    std::thread::sleep(Duration::from_secs(2));
    slash(session, "/status");
    for _ in 0..4 {
        if contains(session, expected) {
            session.input(b"\x1b".to_vec());
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(id(session), expected);
            return;
        }
        session.input(b"\x1b[C".to_vec());
        std::thread::sleep(Duration::from_millis(400));
    }
    panic!("Codex /status did not show expected thread {expected}");
}

#[test]
#[ignore = "requires Ubuntu_26 and real interactive Codex with an existing trusted workspace"]
fn same_directory_codex_sessions_are_independent() {
    let size = WindowSize {
        num_cols: 130,
        num_lines: 36,
        cell_width: 8,
        cell_height: 16,
    };
    let launch = |agent| {
        Session::launch(
            "Ubuntu_26",
            "/home/user/_projects",
            size,
            agent,
            &Default::default(),
        )
        .unwrap()
        .0
    };
    let first = launch(None);
    let second = launch(Some(Launch::New(Agent::Codex)));
    first.input(b"codex\r".to_vec());
    let a = id(&first);
    let b = id(&second);
    eprintln!("manual={a} launcher={b}");
    assert_ne!(a, b);
    verify_status(&first, &a);
    verify_status(&second, &b);
    slash(&first, "/rename N2N identity test");
    quit(&first);
    assert_eq!(id(&second), b);
    first.input(b"codex\r".to_vec());
    let c = id(&first);
    eprintln!("relaunch={c}");
    verify_status(&first, &c);
    assert_ne!(a, c);
    assert_ne!(b, c);
    assert_eq!(id(&second), b);
    quit(&first);
    first.input(format!("codex resume {a}\r").into_bytes());
    assert_eq!(id(&first), a);
    verify_status(&first, &a);
    eprintln!("resumed={a}");
    slash(&first, "/new");
    until(&first, |activity| {
        activity.agent() == Some(Agent::Codex) && activity.session_id() != Some(a.as_str())
    });
    assert_eq!(id(&second), b);
    quit(&first);
    quit(&second);
}
