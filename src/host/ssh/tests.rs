//! Logging in and opening terminals against a server on this machine.
use super::test_server::{CHANNELS, CODE, PASSWORD, Policy, Relay, Server, new_key, start_agent};
use super::*;
use std::sync::MutexGuard;

const SIZE: WindowSize = WindowSize {
    num_lines: 24,
    num_cols: 80,
    cell_width: 8,
    cell_height: 16,
};

/// Questions are shared by the whole process, so tests that ask them take turns.
pub(crate) fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|error| error.into_inner())
}

/// Run `action` and answer its questions in order. `None` cancels. Returns the questions as
/// text, and fails when their number differs from the answers.
fn answering<T: Send>(
    answers: &[Option<&str>],
    action: impl FnOnce() -> T + Send,
) -> (T, Vec<String>) {
    let questions = questions();
    std::thread::scope(|scope| {
        let action = scope.spawn(action);
        let mut answers = answers.iter();
        let mut asked = Vec::new();
        while !action.is_finished() {
            if let Ok(question) = questions.try_recv() {
                let note = question.note.map_or("", |_| " (again)");
                asked.push(match &question.kind {
                    Kind::HostKey { server, .. } => format!("key of {server}{note}"),
                    Kind::Secret { label, echo } => format!("{label} {echo}{note}"),
                    Kind::Notice(text) => format!("notice {text}"),
                });
                match answers.next() {
                    Some(Some(answer)) => question.answer((*answer).to_owned().into()),
                    Some(None) => drop(question),
                    None => panic!("unexpected question: {asked:?}"),
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(answers.next().is_none(), "not asked: {asked:?}");
        (action.join().unwrap(), asked)
    })
}

fn password_server() -> Server {
    Server::start(Policy {
        password: true,
        ..Default::default()
    })
}

fn text(reader: &mut Reader, end: &str) -> String {
    let mut text = String::new();
    while !text.contains(end) {
        match reader.next(Some(Duration::from_secs(5))) {
            Some(Some(Output::Data(data))) => text.push_str(&String::from_utf8_lossy(&data)),
            _ => panic!("no {end:?} in {text:?}"),
        }
    }
    text
}

#[test]
fn a_new_server_is_recorded_only_after_confirmation() {
    let _turn = turn();
    let server = password_server();
    let host = server.host();
    let key = format!("key of [127.0.0.1]:{}", server.port());

    let (result, asked) = answering(&[None], || connect(&host));
    assert_eq!(asked, [key.as_str()]);
    assert!(result.is_err());
    assert!(!server.known_hosts().exists());

    let (result, asked) = answering(&[Some(""), Some(PASSWORD)], || connect(&host));
    assert_eq!(result, Ok(()));
    assert_eq!(asked[0], key);
    let recorded = std::fs::read_to_string(server.known_hosts()).unwrap();
    assert!(recorded.starts_with(&format!("[127.0.0.1]:{} ssh-ed25519 ", server.port())));

    // A connection is still open, so nothing is asked again.
    let (result, _) = answering(&[], || connect(&host));
    assert_eq!(result, Ok(()));
    assert_eq!(server.log.lock().unwrap().connections, 2);
}

#[test]
fn a_changed_or_unrecorded_key_never_receives_a_password() {
    let _turn = turn();
    let server = password_server();
    let host = server.host();
    let other = new_key().public_key().to_openssh().unwrap();
    let line = format!("[127.0.0.1]:{} {other}\n", server.port());

    std::fs::write(server.known_hosts(), &line).unwrap();
    let (result, _) = answering(&[], || connect(&host));
    // The message names the line to delete.
    assert!(result.unwrap_err().contains("known_hosts:1"));
    assert_eq!(std::fs::read_to_string(server.known_hosts()).unwrap(), line);

    // Accepting every unknown key does not accept a changed one.
    server.configure("stricthostkeychecking no");
    assert!(answering(&[], || connect(&host)).0.is_err());

    std::fs::remove_file(server.known_hosts()).unwrap();
    server.configure("stricthostkeychecking yes");
    assert!(answering(&[], || connect(&host)).0.is_err());
    assert!(server.log.lock().unwrap().passwords.is_empty());

    server.configure("stricthostkeychecking accept-new");
    assert!(answering(&[Some(PASSWORD)], || connect(&host)).0.is_ok());
    assert!(server.known_hosts().exists());
}

#[test]
fn a_password_is_asked_again_and_reused_within_the_window() {
    let _turn = turn();
    let server = password_server();
    server.configure("stricthostkeychecking accept-new");
    let host = server.host();

    let wrong = [Some("a"), Some("b"), Some("c")];
    let (result, asked) = answering(&wrong, || connect(&host));
    assert!(result.is_err());
    assert!(!asked[0].ends_with("(again)") && asked[2].ends_with("false (again)"));

    let (result, _) = answering(&[Some("a"), Some(PASSWORD)], || connect(&host));
    assert_eq!(result, Ok(()));

    // More terminals than one connection allows open another without asking.
    let (terminals, _) = answering(&[], || {
        (0..=CHANNELS)
            .map(|_| open(&host, "/", "", SIZE).unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(terminals.len(), CHANNELS + 1);
    assert_eq!(server.log.lock().unwrap().connections, 3);
    assert_eq!(
        server.log.lock().unwrap().passwords.last().unwrap(),
        PASSWORD
    );
}

#[test]
fn key_files_log_in_and_encrypted_ones_ask_for_the_passphrase() {
    let _turn = turn();
    let key = new_key();
    let policy = |key: &russh::keys::PrivateKey| Policy {
        password: true,
        key: Some(key.public_key().clone()),
        ..Default::default()
    };
    let save = |server: &Server, key: &russh::keys::PrivateKey| {
        let file = server.directory.join("id");
        let text = key.to_openssh(Default::default()).unwrap();
        std::fs::write(&file, text.as_bytes()).unwrap();
        server.configure(&format!(
            "stricthostkeychecking accept-new\nidentityfile {}\nidentityfile {}",
            server.directory.join("missing").display(),
            file.display()
        ));
    };
    let server = Server::start(policy(&key));
    save(&server, &key);
    assert_eq!(answering(&[], || connect(&server.host())).0, Ok(()));

    let locked = key
        .encrypt(&mut russh::keys::key::safe_rng(), "secret")
        .unwrap();
    let server = Server::start(policy(&key));
    save(&server, &locked);
    let host = server.host();
    let (result, asked) = answering(&[Some("wrong"), Some("secret")], || connect(&host));
    assert_eq!(result, Ok(()));
    assert!(asked[1].ends_with("false (again)"), "{asked:?}");
    // The decrypted key opens further connections.
    let (terminals, _) = answering(&[], || {
        (0..=CHANNELS)
            .map(|_| open(&host, "/", "", SIZE).unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(terminals.len(), CHANNELS + 1);
    assert_eq!(server.log.lock().unwrap().connections, 2);

    // The server does not know this key, so its passphrase is not asked for.
    let server = Server::start(policy(&new_key()));
    save(&server, &locked);
    let (result, asked) = answering(&[Some(PASSWORD)], || connect(&server.host()));
    assert_eq!(result, Ok(()));
    assert!(asked[0].contains("tester@127.0.0.1"), "{asked:?}");

    // Three wrong passphrases move on to the next method.
    let server = Server::start(policy(&key));
    save(&server, &locked);
    let answers = [Some("1"), Some("2"), Some("3"), Some(PASSWORD)];
    assert_eq!(answering(&answers, || connect(&server.host())).0, Ok(()));

    // Cancelling the passphrase ends the login.
    let server = Server::start(policy(&key));
    save(&server, &locked);
    assert!(answering(&[None], || connect(&server.host())).0.is_err());
}

#[test]
fn a_server_can_require_a_key_and_a_password() {
    let _turn = turn();
    let key = new_key();
    let server = Server::start(Policy {
        password: true,
        key: Some(key.public_key().clone()),
        key_and_password: true,
        ..Default::default()
    });
    let file = server.directory.join("id");
    std::fs::write(
        &file,
        key.to_openssh(Default::default()).unwrap().as_bytes(),
    )
    .unwrap();
    server.configure(&format!(
        "stricthostkeychecking accept-new\nidentityfile {}",
        file.display()
    ));
    let (result, asked) = answering(&[Some(PASSWORD)], || connect(&server.host()));
    assert_eq!((result, asked.len()), (Ok(()), 1));
}

#[test]
fn interactive_questions_reach_the_user_as_plain_text() {
    let _turn = turn();
    let server = Server::start(Policy {
        interactive: true,
        ..Default::default()
    });
    server.configure("stricthostkeychecking accept-new");
    let answers = [Some("0"), Some(PASSWORD), Some(CODE), Some(PASSWORD)];
    let (result, asked) = answering(&answers, || connect(&server.host()));
    assert_eq!(result, Ok(()));
    assert_eq!(
        asked,
        [
            "Two steps Code: true",
            "Two steps Password: false",
            "Two steps Code: true (again)",
            "Two steps Password: false"
        ]
    );
}

#[test]
fn each_login_method_has_its_own_attempts() {
    let _turn = turn();
    let server = Server::start(Policy {
        password: true,
        interactive: true,
        ..Default::default()
    });
    server.configure("stricthostkeychecking accept-new");
    let answers = [["0"; 6].as_slice(), &["wrong", PASSWORD]].concat();
    let answers: Vec<_> = answers.into_iter().map(Some).collect();
    let (result, asked) = answering(&answers, || connect(&server.host()));
    assert_eq!(result, Ok(()));
    assert!(asked[..6].iter().all(|a| a.starts_with("Two steps")));
    assert!(asked[6].contains("tester@127.0.0.1") && !asked[6].ends_with("(again)"));
}

#[test]
fn a_message_without_a_question_is_shown() {
    let _turn = turn();
    let server = Server::start(Policy {
        interactive: true,
        notice: true,
        ..Default::default()
    });
    server.configure("stricthostkeychecking accept-new");
    let (result, asked) = answering(&[Some("")], || connect(&server.host()));
    assert_eq!(result, Ok(()));
    assert_eq!(asked, ["notice Approve on your phone"]);
}

#[test]
fn a_public_key_file_selects_a_key_of_the_agent() {
    let _turn = turn();
    let key = new_key();
    let server = Server::start(Policy {
        key: Some(key.public_key().clone()),
        ..Default::default()
    });
    let file = server.directory.join("work.pub");
    std::fs::write(&file, key.public_key().to_openssh().unwrap()).unwrap();
    let (agent, _directory) = start_agent(key);
    server.configure(&format!(
        "stricthostkeychecking accept-new\nidentitiesonly yes\nidentityfile {}\nidentityagent {}",
        file.display(),
        agent.display()
    ));
    assert_eq!(answering(&[], || connect(&server.host())).0, Ok(()));
}

#[test]
fn a_reconnect_never_sends_the_password_to_another_server() {
    let _turn = turn();
    let (server, other) = (password_server(), password_server());
    let host = server.host();
    let settings = "stricthostkeychecking accept-new\nuserknownhostsfile none";
    let login = |extra: &str, answers| {
        server.configure(&format!("{settings}\n{extra}"));
        let (result, _) = answering(answers, || connect(&host));
        result.map(|()| {
            let (input, mut reader) = open(&host, "/", "", SIZE).unwrap();
            text(&mut reader, "ready");
            input.send("cut\r".into());
            assert!(matches!(reader.next(None), Some(None)));
        })
    };
    let password: &[_] = &[Some(PASSWORD)];
    let changed = format!("port {}", other.port());
    assert_eq!(login("hostkeyalias lab", password), Ok(()));
    assert_eq!(login("hostkeyalias lab", &[]), Ok(()));
    // The same name with a key that could not be recorded.
    assert!(login(&format!("hostkeyalias lab\n{changed}"), &[]).is_err());
    assert!(other.log.lock().unwrap().passwords.is_empty());
    // The configuration now names another server, so everything is asked again.
    assert_eq!(login(&changed, password), Ok(()));
}

#[test]
fn a_silent_server_times_out_after_an_answer() {
    let _turn = turn();
    let key = new_key();
    let locked = key
        .encrypt(&mut russh::keys::key::safe_rng(), "secret")
        .unwrap();
    let server = Server::start(Policy {
        key: Some(key.public_key().clone()),
        ..Default::default()
    });
    let relay = Relay::start(server.port());
    let file = server.directory.join("id");
    let locked = locked.to_openssh(Default::default()).unwrap();
    std::fs::write(&file, locked.as_bytes()).unwrap();
    for (policy, answer) in [("ask", ""), ("accept-new", "secret")] {
        server.configure(&format!(
            "port {}\nconnecttimeout 1\nstricthostkeychecking {policy}\nidentityfile {}",
            relay.port,
            file.display()
        ));
        let _ = std::fs::remove_file(server.known_hosts());
        relay.limit.send_replace(usize::MAX);
        let questions = questions();
        let host = server.host();
        let login = std::thread::spawn(move || connect(&host));
        let question = questions.recv_blocking().unwrap();
        relay.limit.send_replace(0);
        // The user may take longer than the server.
        std::thread::sleep(Duration::from_millis(3500));
        assert!(!login.is_finished());
        question.answer(answer.to_owned().into());
        let start = std::time::Instant::now();
        while !login.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(10), "{policy}");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(login.join().unwrap().is_err());
    }
}

#[test]
fn a_login_that_timed_out_asks_nothing() {
    let _turn = turn();
    let server = password_server();
    let relay = Relay::start(server.port());
    server.configure(&format!("port {}\nconnecttimeout 1", relay.port));
    // Only the server's version arrives in time.
    let greeting = {
        use std::io::{BufRead, BufReader};
        let stream = std::net::TcpStream::connect(("127.0.0.1", server.port())).unwrap();
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).unwrap()
    };
    relay.limit.send_replace(greeting);
    assert!(connect(&server.host()).is_err());
    relay.limit.send_replace(usize::MAX);
    std::thread::sleep(Duration::from_millis(500));
    assert!(questions().try_recv().is_err());
    assert!(!server.known_hosts().exists());
}

#[test]
fn a_terminal_carries_input_size_and_exit() {
    let _turn = turn();
    let server = password_server();
    server.configure("stricthostkeychecking accept-new");
    let host = server.host();
    let (directory, _) = answering(&[Some(PASSWORD)], || start_directory(&host, Some("/srv")));
    assert_eq!(directory.as_deref(), Some("/srv/data"));

    let (input, mut reader) = open(&host, "/srv", "", SIZE).unwrap();
    text(&mut reader, "ready 80x24\r\n");
    input.send("中文\x03".into());
    assert_eq!(text(&mut reader, "\x03"), "中文\x03");
    input.resize(WindowSize {
        num_cols: 100,
        ..SIZE
    });
    text(&mut reader, "size 100x24\r\n");
    // Nothing arrives within the timeout.
    assert!(reader.next(Some(Duration::from_millis(50))).is_none());
    // A paste larger than the channel's window arrives whole.
    input.send(format!("{}!", "x".repeat(4 << 20)).into());
    assert_eq!(text(&mut reader, "!"), format!("pasted {}!", (4 << 20) + 1));
    drop(input);
    let (input, mut reader) = open(&host, "/srv", "", SIZE).unwrap();
    text(&mut reader, "ready");
    input.send("exit\r".into());
    assert!(matches!(reader.next(None), Some(Some(Output::Exited))));

    // Closing a terminal frees its place on the connection.
    for _ in 0..CHANNELS * 2 {
        let (input, mut reader) = open(&host, "/", "", SIZE).unwrap();
        text(&mut reader, "ready");
        drop(input);
        assert!(matches!(reader.next(None), Some(None)));
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(server.log.lock().unwrap().connections, 1);
}

#[test]
fn a_lost_connection_is_not_an_exit_and_can_be_opened_again() {
    let _turn = turn();
    let server = password_server();
    server.configure("stricthostkeychecking accept-new");
    let host = server.host();
    assert_eq!(answering(&[Some(PASSWORD)], || connect(&host)).0, Ok(()));
    let mut terminals = [(); 2].map(|()| open(&host, "/", "", SIZE).unwrap());
    for (_, reader) in &mut terminals {
        text(reader, "ready");
    }
    terminals[0].0.send("cut\r".into());
    for (_, reader) in &mut terminals {
        assert!(matches!(reader.next(None), Some(None)));
    }
    let (result, _) = answering(&[], || connect(&host));
    assert_eq!(result, Ok(()));
    text(&mut open(&host, "/", "", SIZE).unwrap().1, "ready");
    assert_eq!(server.log.lock().unwrap().connections, 2);
}

/// A background command. It gets no output from this server, only a channel.
fn background(host: &str) -> std::io::Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    Process::spawn(&Default::default(), deadline, host, "").map(drop)
}

#[test]
fn work_in_the_background_never_asks_the_user() {
    let _turn = turn();
    // The second connection needs a code again.
    let server = Server::start(Policy {
        interactive: true,
        ..Default::default()
    });
    server.configure("stricthostkeychecking accept-new");
    let host = server.host();
    let code = [Some(CODE), Some(PASSWORD)];
    assert_eq!(answering(&code, || connect(&host)).0, Ok(()));
    let terminals = [(); CHANNELS].map(|()| open(&host, "/", "", SIZE).unwrap());
    assert!(answering(&[], || background(&host)).0.is_err());
    drop(terminals);
    assert_eq!(server.log.lock().unwrap().connections, 1);
}

#[test]
fn a_request_that_timed_out_frees_its_place_on_the_connection() {
    let _turn = turn();
    let server = password_server();
    let relay = Relay::start(server.port());
    server.configure(&format!(
        "port {}\nstricthostkeychecking accept-new",
        relay.port
    ));
    let host = server.host();
    assert_eq!(answering(&[Some(PASSWORD)], || connect(&host)).0, Ok(()));
    relay.limit.send_replace(0);
    assert!(background(&host).is_err());
    relay.limit.send_replace(usize::MAX);
    std::thread::sleep(Duration::from_millis(500));
    let _terminals = [(); CHANNELS].map(|()| open(&host, "/", "", SIZE).unwrap());
    assert_eq!(server.log.lock().unwrap().connections, 1);
}

#[test]
fn a_server_that_never_answers_times_out() {
    let _turn = turn();
    let server = password_server();
    let silent = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = silent.local_addr().unwrap().port();
    server.configure(&format!("port {port}\nconnecttimeout 1"));
    let start = std::time::Instant::now();
    assert!(
        connect(&server.host())
            .unwrap_err()
            .contains(&port.to_string())
    );
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
fn names_that_ssh_could_misread_are_refused() {
    for name in ["", "-oProxyCommand=x", "a b", "a\nb"] {
        assert!(connect(&host_name(name)).is_err(), "{name:?}");
    }
    assert!(connect("Ubuntu").is_err());
    assert!(super::super::command(&host_name("box"), "/").is_none());
}

#[test]
fn directories_are_quoted_for_every_login_shell() {
    assert_eq!(
        sh(&enter("/a b/'\"$(x)\\`!%中")),
        concat!(
            r#"exec /bin/sh -c 'eval "$(printf "cd -- \047/a b/\047\134\047\047"#,
            r#"\042\044(x)\134\140\041%%\344\270\255\047 2>/dev/null")"'"#
        )
    );
    // A terminal takes lines of up to 4095 bytes.
    let script = lines(&"中\n".repeat(1000));
    assert!(script.is_ascii() && script.split(|b| *b == b'\n').all(|line| line.len() <= 1000));
}
