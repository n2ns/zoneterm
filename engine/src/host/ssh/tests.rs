//! Logging in and opening terminals against a server on this machine.
use super::test_server::{CHANNELS, CODE, PASSWORD, Policy, Relay, Server, new_key, start_agent};
use super::*;
use crate::app_id;
use russh::keys::{Algorithm, EcdsaCurve, PrivateKey, key::safe_rng};
#[cfg(unix)]
use std::process::Command;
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
                    Kind::ChangedKey { server, old, new } => {
                        assert!(old.1 != new.1 && new.1.starts_with("SHA256:"));
                        format!("changed key of {server}{note}")
                    }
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
        let result = action.join().unwrap();
        assert!(answers.next().is_none(), "not asked: {asked:?}");
        (result, asked)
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
    let host = server.alias();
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
    let host = server.alias();
    let other = new_key().public_key().to_openssh().unwrap();
    let line = format!("[127.0.0.1]:{} {other}\n", server.port());

    std::fs::write(server.known_hosts(), &line).unwrap();
    let question = format!("changed key of [127.0.0.1]:{}", server.port());
    // Accepting every unknown key does not accept a changed one.
    for option in ["", "stricthostkeychecking no"] {
        server.configure(option);
        let (result, asked) = answering(&[None], || connect(&host));
        assert!(result.is_err());
        assert_eq!(asked, [question.as_str()]);
        assert_eq!(std::fs::read_to_string(server.known_hosts()).unwrap(), line);
    }

    // The configuration rules a new key out. The message names the line to delete.
    server.configure("stricthostkeychecking yes");
    let (result, _) = answering(&[], || connect(&host));
    assert!(result.unwrap_err().contains("known_hosts:1"));
    assert_eq!(std::fs::read_to_string(server.known_hosts()).unwrap(), line);

    std::fs::remove_file(server.known_hosts()).unwrap();
    assert!(answering(&[], || connect(&host)).0.is_err());
    assert!(server.log.lock().unwrap().passwords.is_empty());

    server.configure("stricthostkeychecking accept-new");
    assert!(answering(&[Some(PASSWORD)], || connect(&host)).0.is_ok());
    assert!(server.known_hosts().exists());
}

#[test]
fn a_changed_key_is_replaced_once_the_user_agrees() {
    let _turn = turn();
    let server = password_server();
    let host = server.alias();
    let old = new_key().public_key().to_openssh().unwrap();
    let name = format!("[127.0.0.1]:{}", server.port());
    std::fs::write(
        server.known_hosts(),
        format!("{name},lab {old}\nother {old}\n"),
    )
    .unwrap();
    // The login goes on by itself.
    let (result, asked) = answering(&[Some(""), Some(PASSWORD)], || connect(&host));
    assert_eq!(result, Ok(()));
    assert_eq!(asked[0], format!("changed key of {name}"));
    let recorded = std::fs::read_to_string(server.known_hosts()).unwrap();
    let kept = format!("lab {old}\nother {old}\n{name} ssh-ed25519 ");
    assert!(recorded.starts_with(&kept), "{recorded}");
}

#[test]
fn a_login_goes_on_when_the_server_did_not_wait_for_the_decision() {
    let _turn = turn();
    let server = Server::start(Policy {
        password: true,
        patience: Some(Duration::from_secs(1)),
        ..Default::default()
    });
    let host = server.alias();
    let old = new_key().public_key().to_openssh().unwrap();
    let line = format!("[127.0.0.1]:{} {old}\n", server.port());
    std::fs::write(server.known_hosts(), line).unwrap();
    let questions = questions();
    let login = std::thread::spawn(move || connect(&host));
    let question = questions.recv_blocking().unwrap();
    assert!(matches!(question.kind, Kind::ChangedKey { .. }));
    std::thread::sleep(Duration::from_secs(2));
    question.answer(Default::default());
    // The key is not asked again.
    while !login.is_finished() {
        if let Ok(question) = questions.try_recv() {
            assert!(matches!(question.kind, Kind::Secret { .. }));
            question.answer(PASSWORD.to_owned().into());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(login.join().unwrap(), Ok(()));
    assert_eq!(server.log.lock().unwrap().connections, 2);
}

#[test]
fn a_changed_key_in_a_file_of_the_system_is_refused() {
    let _turn = turn();
    let server = password_server();
    let host = server.alias();
    let old = new_key().public_key().to_openssh().unwrap();
    // The message names the line there.
    let global = server.known_hosts().with_file_name("global");
    let line = format!("[127.0.0.1]:{} {old}\n", server.port());
    std::fs::write(&global, &line).unwrap();
    server.configure(&format!("globalknownhostsfile {}", global.display()));
    let (result, _) = answering(&[], || connect(&host));
    assert!(result.unwrap_err().contains("global:1"));
    assert_eq!(std::fs::read_to_string(&global).unwrap(), line);
}

#[test]
fn a_key_recorded_without_the_port_is_trusted() {
    let _turn = turn();
    let key = new_key();
    let known = key.public_key().to_openssh().unwrap();
    let other = new_key().public_key().to_openssh().unwrap();
    let policy = Policy {
        password: true,
        ..Default::default()
    };
    let server = Server::with_key(policy, key);
    let host = server.alias();
    let question = format!("key of [127.0.0.1]:{}", server.port());

    // Another key without the port may belong to another server at this address.
    std::fs::write(server.known_hosts(), format!("127.0.0.1 {other}\n")).unwrap();
    let (result, asked) = answering(&[None], || connect(&host));
    assert!(result.is_err());
    assert_eq!(asked, [question.as_str()]);

    // An alias replaces the address, so the address alone does not count.
    let line = format!("127.0.0.1 {known}\n");
    std::fs::write(server.known_hosts(), &line).unwrap();
    server.configure("hostkeyalias lab");
    let (result, asked) = answering(&[None], || connect(&host));
    assert!(result.is_err());
    assert_eq!(asked, ["key of lab"]);

    // A record with the port comes first.
    let changed = format!("{line}[127.0.0.1]:{} {other}\n", server.port());
    std::fs::write(server.known_hosts(), changed).unwrap();
    server.configure("");
    let (result, asked) = answering(&[None], || connect(&host));
    assert!(result.is_err());
    assert_eq!(asked, [format!("changed {question}")]);

    std::fs::write(server.known_hosts(), &line).unwrap();
    server.configure("stricthostkeychecking yes");
    let (result, _) = answering(&[Some(PASSWORD)], || connect(&host));
    assert_eq!(result, Ok(()));
    assert_eq!(std::fs::read_to_string(server.known_hosts()).unwrap(), line);
}

#[test]
fn a_revoked_key_is_refused_even_if_it_is_known() {
    let _turn = turn();
    let key = new_key();
    let known = key.public_key().to_openssh().unwrap();
    let other = new_key().public_key().to_openssh().unwrap();
    let policy = Policy {
        password: true,
        ..Default::default()
    };
    let server = Server::with_key(policy, key);
    let host = server.alias();
    let line = format!("[127.0.0.1]:{} {known}\n", server.port());
    std::fs::write(server.known_hosts(), &line).unwrap();
    let file = server.known_hosts().with_file_name("revoked");
    server.configure(&format!("revokedhostkeys {}", file.display()));

    let refused = |text: Option<&[u8]>| {
        if let Some(text) = text {
            std::fs::write(&file, text).unwrap();
        }
        let (result, _) = answering(&[], || connect(&host));
        assert!(result.unwrap_err().contains("revoked"));
    };
    // A list that is missing or in a form that cannot be checked lets no server through.
    refused(None);
    refused(Some(b"SSHKRL\n\0\0\0"));
    // Windows PowerShell writes text files like these.
    refused(Some(format!("\u{feff}{other}\n").as_bytes()));
    let wide: Vec<u8> = other.encode_utf16().flat_map(u16::to_le_bytes).collect();
    refused(Some(&wide));
    refused(Some(format!("{other}\n{known} old laptop\n").as_bytes()));
    let certificate = "ssh-ed25519-cert-v01@openssh.com AAAA";
    let text = format!("# {known}\n\n{certificate}\n{other}\n");
    std::fs::write(&file, text).unwrap();
    let (result, _) = answering(&[Some(PASSWORD)], || connect(&host));
    assert_eq!(result, Ok(()));
}

#[test]
fn a_server_shows_the_key_that_is_recorded_without_the_port() {
    let _turn = turn();
    let curve = EcdsaCurve::NistP256;
    let ecdsa = PrivateKey::random(&mut safe_rng(), Algorithm::Ecdsa { curve }).unwrap();
    let known = ecdsa.public_key().to_openssh().unwrap();
    let policy = Policy {
        password: true,
        ..Default::default()
    };
    let server = Server::with_keys(policy, vec![new_key(), ecdsa]);
    std::fs::write(server.known_hosts(), format!("127.0.0.1 {known}\n")).unwrap();
    server.configure("stricthostkeychecking yes");
    let (result, _) = answering(&[Some(PASSWORD)], || connect(&server.alias()));
    assert_eq!(result, Ok(()));
}

#[test]
fn a_password_is_asked_again_and_reused_within_the_window() {
    let _turn = turn();
    let server = password_server();
    server.configure("stricthostkeychecking accept-new");
    let host = server.alias();

    let wrong = [Some("a"), Some("b"), Some("c")];
    let (result, asked) = answering(&wrong, || connect(&host));
    assert!(result.is_err());
    assert!(!asked[0].ends_with("(again)") && asked[2].ends_with("false (again)"));

    let (result, _) = answering(&[Some("a"), Some(PASSWORD)], || connect(&host));
    assert_eq!(result, Ok(()));

    // More terminals than one connection allows open another without asking.
    let (terminals, _) = answering(&[], || {
        (0..=CHANNELS)
            .map(|_| open(&host, "/", "", SIZE, None).unwrap())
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
    assert_eq!(answering(&[], || connect(&server.alias())).0, Ok(()));

    let locked = key
        .encrypt(&mut russh::keys::key::safe_rng(), "secret")
        .unwrap();
    let server = Server::start(policy(&key));
    save(&server, &locked);
    let host = server.alias();
    let (result, asked) = answering(&[Some("wrong"), Some("secret")], || connect(&host));
    assert_eq!(result, Ok(()));
    assert!(asked[1].ends_with("false (again)"), "{asked:?}");
    // The decrypted key opens further connections.
    let (terminals, _) = answering(&[], || {
        (0..=CHANNELS)
            .map(|_| open(&host, "/", "", SIZE, None).unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(terminals.len(), CHANNELS + 1);
    assert_eq!(server.log.lock().unwrap().connections, 2);

    // The server does not know this key, so its passphrase is not asked for.
    let server = Server::start(policy(&new_key()));
    save(&server, &locked);
    let (result, asked) = answering(&[Some(PASSWORD)], || connect(&server.alias()));
    assert_eq!(result, Ok(()));
    assert!(asked[0].contains("tester@127.0.0.1"), "{asked:?}");

    // Three wrong passphrases move on to the next method.
    let server = Server::start(policy(&key));
    save(&server, &locked);
    let answers = [Some("1"), Some("2"), Some("3"), Some(PASSWORD)];
    assert_eq!(answering(&answers, || connect(&server.alias())).0, Ok(()));

    // ZoneTerm cannot sign with the file of a hardware key, so the next method follows.
    use russh::keys::ssh_key::{private, public};
    let signer = new_key();
    let point = *signer.public_key().key_data().ed25519().unwrap();
    let hardware = public::SkEd25519::new(point, "ssh:");
    let hardware = private::SkEd25519::new(hardware, 1, vec![7; 64]).unwrap();
    let hardware = russh::keys::PrivateKey::new(hardware.into(), "").unwrap();
    let server = Server::start(policy(&hardware));
    save(&server, &hardware);
    let (result, asked) = answering(&[Some(PASSWORD)], || connect(&server.alias()));
    assert_eq!(result, Ok(()));
    assert!(asked[0].contains("tester@127.0.0.1"), "{asked:?}");

    // Cancelling the passphrase ends the login.
    let server = Server::start(policy(&key));
    save(&server, &locked);
    assert!(answering(&[None], || connect(&server.alias())).0.is_err());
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
    let (result, asked) = answering(&[Some(PASSWORD)], || connect(&server.alias()));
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
    let (result, asked) = answering(&answers, || connect(&server.alias()));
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
    let (result, asked) = answering(&answers, || connect(&server.alias()));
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
    let (result, asked) = answering(&[Some("")], || connect(&server.alias()));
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
    assert_eq!(answering(&[], || connect(&server.alias())).0, Ok(()));
}

#[test]
fn a_reconnect_never_sends_the_password_to_another_server() {
    let _turn = turn();
    let (server, other) = (password_server(), password_server());
    let host = server.alias();
    let settings = "stricthostkeychecking accept-new\nuserknownhostsfile none";
    let login = |extra: &str, answers| {
        server.configure(&format!("{settings}\n{extra}"));
        let (result, _) = answering(answers, || connect(&host));
        result.map(|()| {
            let (input, mut reader) = open(&host, "/", "", SIZE, None).unwrap();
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
    assert!(login(&format!("hostkeyalias lab\n{changed}"), &[None]).is_err());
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
        let host = server.alias();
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
    assert!(connect(&server.alias()).is_err());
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
    let host = server.alias();
    let (directory, _) = answering(&[Some(PASSWORD)], || start_directory(&host, Some("/srv")));
    assert_eq!(directory.as_deref(), Some("/srv/data"));

    let (input, mut reader) = open(&host, "/srv", "", SIZE, None).unwrap();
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
    let (input, mut reader) = open(&host, "/srv", "", SIZE, None).unwrap();
    text(&mut reader, "ready");
    input.send("exit\r".into());
    assert!(matches!(reader.next(None), Some(Some(Output::Exited))));

    // Closing a terminal frees its place on the connection.
    for _ in 0..CHANNELS * 2 {
        let (input, mut reader) = open(&host, "/", "", SIZE, None).unwrap();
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
    let host = server.alias();
    assert_eq!(answering(&[Some(PASSWORD)], || connect(&host)).0, Ok(()));
    let mut terminals = [(); 2].map(|()| open(&host, "/", "", SIZE, None).unwrap());
    for (_, reader) in &mut terminals {
        text(reader, "ready");
    }
    terminals[0].0.send("cut\r".into());
    for (_, reader) in &mut terminals {
        assert!(matches!(reader.next(None), Some(None)));
    }
    let (result, _) = answering(&[], || connect(&host));
    assert_eq!(result, Ok(()));
    text(&mut open(&host, "/", "", SIZE, None).unwrap().1, "ready");
    assert_eq!(server.log.lock().unwrap().connections, 2);
}

fn jump_server(policy: Policy) -> Server {
    let server = Server::start(Policy {
        forwards: true,
        ..policy
    });
    server.configure("stricthostkeychecking accept-new");
    server
}

#[test]
fn a_jump_host_checks_keys_and_logs_in_at_every_hop() {
    let _turn = turn();
    let policy = || Policy {
        password: true,
        ..Default::default()
    };
    let (gate, target) = (jump_server(policy()), password_server());
    gate.configure("");
    target.configure(&format!("proxyjump {}", gate.alias()));
    let host = target.alias();
    let key = |server: &Server| format!("key of [127.0.0.1]:{}", server.port());

    // Refusing the key of the jump host leaves the target alone.
    let (result, asked) = answering(&[None], || connect(&host));
    assert!(result.unwrap_err().contains(&gate.alias()));
    assert_eq!(asked, [key(&gate)]);
    assert_eq!(target.log.lock().unwrap().connections, 0);

    let answers = [Some(""), Some(PASSWORD), Some(""), Some(PASSWORD)];
    let (result, asked) = answering(&answers, || connect(&host));
    assert_eq!(result, Ok(()));
    assert_eq!([&asked[0], &asked[2]], [&key(&gate), &key(&target)]);
    for server in [&gate, &target] {
        let recorded = std::fs::read_to_string(server.known_hosts()).unwrap();
        assert_eq!(recorded.lines().count(), 1);
        assert!(recorded.contains(&server.port().to_string()));
    }

    // Terminals run on the target. Those that need another connection share the jump host's.
    let (terminals, _) = answering(&[], || {
        [(); CHANNELS + 1].map(|()| open(&host, "/", "", SIZE, None).unwrap())
    });
    for (_, mut reader) in terminals {
        text(&mut reader, "ready");
    }
    // The jump host is connected as a host of its own too.
    assert!(connected(&gate.alias()));
    assert_eq!(answering(&[], || connect(&gate.alias())).0, Ok(()));
    assert_eq!(gate.log.lock().unwrap().connections, 2);
    assert_eq!(gate.log.lock().unwrap().forwarded.len(), 2);
    assert_eq!(target.log.lock().unwrap().connections, 2);
}

#[test]
fn a_changed_key_behind_a_jump_host_receives_no_password() {
    let _turn = turn();
    let gate = jump_server(Policy {
        password: true,
        ..Default::default()
    });
    let target = password_server();
    target.configure(&format!(
        "stricthostkeychecking yes\nproxyjump {}",
        gate.alias()
    ));
    let other = new_key().public_key().to_openssh().unwrap();
    let line = format!("[127.0.0.1]:{} {other}\n", target.port());
    std::fs::write(target.known_hosts(), line).unwrap();
    let (result, _) = answering(&[Some(PASSWORD)], || connect(&target.alias()));
    assert!(result.unwrap_err().contains("known_hosts:1"));
    assert!(target.log.lock().unwrap().passwords.is_empty());
}

#[test]
fn jump_hosts_form_a_chain_and_a_loop_is_refused() {
    let _turn = turn();
    let policy = || Policy {
        password: true,
        ..Default::default()
    };
    let (first, second) = (jump_server(policy()), jump_server(policy()));
    let target = password_server();
    let accept = "stricthostkeychecking accept-new";
    let list = format!("{},me@{}", first.alias(), second.alias());
    target.configure(&format!("{accept}\nproxyjump {list}"));
    let passwords = [Some(PASSWORD); 3];
    let (result, asked) = answering(&passwords, || connect(&target.alias()));
    assert_eq!(result, Ok(()));
    assert!(asked[1].contains("me@127.0.0.1"), "{asked:?}");
    let to = |server: &Server| vec![format!("127.0.0.1:{}", server.port())];
    assert_eq!(first.log.lock().unwrap().forwarded, to(&second));
    assert_eq!(second.log.lock().unwrap().forwarded, to(&target));

    // Losing the first connection loses all, and one login brings them back.
    let (_input, mut reader) = open(&target.alias(), "/", "", SIZE, None).unwrap();
    text(&mut reader, "ready");
    let (input, _reader) = open(&first.alias(), "/", "", SIZE, None).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    input.send("cut\r".into());
    assert!(matches!(
        reader.next(Some(Duration::from_secs(5))),
        Some(None)
    ));
    let (result, _) = answering(&[], || connect(&target.alias()));
    assert_eq!(result, Ok(()));

    first.configure(&format!("{accept}\nproxyjump {}", second.alias()));
    second.configure(&format!("{accept}\nproxyjump {}", first.alias()));
    let error = connect(&second.alias()).unwrap_err();
    assert!(error.contains(&second.alias()), "{error}");
}

#[test]
fn a_jump_host_reports_why_it_cannot_connect() {
    let _turn = turn();
    let target = password_server();
    let accept = "stricthostkeychecking accept-new";
    for (forwards, expected) in [(false, "TCP"), (true, "127.0.0.1:1")] {
        let gate = Server::start(Policy {
            password: true,
            forwards,
            ..Default::default()
        });
        gate.configure(accept);
        target.configure(&format!("{accept}\nport 1\nproxyjump {}", gate.alias()));
        let (result, _) = answering(&[Some(PASSWORD)], || connect(&target.alias()));
        let error = result.unwrap_err();
        assert!(
            error.contains(&gate.alias()) && error.contains(expected),
            "{error}"
        );
    }
}

/// The command moves bytes with Python, like `nc`.
#[cfg(unix)]
#[test]
fn a_proxy_command_carries_the_connection() {
    let _turn = turn();
    let server = password_server();
    let script = server.directory.join("connect.py");
    std::fs::write(
        &script,
        r#"import os, socket, sys, threading
s = socket.create_connection((sys.argv[1], int(sys.argv[2])))
def send():
    while data := os.read(0, 65536):
        s.sendall(data)
    s.shutdown(socket.SHUT_WR)
threading.Thread(target=send, daemon=True).start()
while data := s.recv(65536):
    os.write(1, data)
open(sys.argv[0] + ".ended", "w").close()
"#,
    )
    .unwrap();
    let accept = "stricthostkeychecking accept-new";
    let command = format!("proxycommand python3 '{}' %h %p", script.display());
    server.configure(&format!("{accept}\n{command}"));
    let host = server.alias();
    let (result, _) = answering(&[Some(PASSWORD)], || connect(&host));
    assert_eq!(result, Ok(()));
    let (input, mut reader) = open(&host, "/", "", SIZE, None).unwrap();
    text(&mut reader, "ready");
    input.send(format!("{}!", "x".repeat(4 << 20)).into());
    assert_eq!(text(&mut reader, "!"), format!("pasted {}!", (4 << 20) + 1));
    // The command ends with its connection.
    input.send("cut\r".into());
    assert!(matches!(reader.next(None), Some(None)));
    let start = std::time::Instant::now();
    while !server.directory.join("connect.py.ended").exists() {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(10));
    }

    // What the command complains about says why it failed.
    server.configure("proxycommand echo no route to %h >&2; exit 1");
    let error = connect(&host).unwrap_err();
    assert!(error.ends_with("no route to 127.0.0.1"), "{error}");
    // One that does nothing times out and is not left behind.
    let pid = server.directory.join("pid");
    server.configure(&format!(
        "connecttimeout 1\nproxycommand sh -c 'echo $$ > {}; exec sleep 60'",
        pid.display()
    ));
    assert!(connect(&host).is_err());
    let pid = std::fs::read_to_string(pid).unwrap();
    let start = std::time::Instant::now();
    while Command::new("kill")
        .args(["-0", pid.trim()])
        .status()
        .unwrap()
        .success()
    {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(50));
    }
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
    let host = server.alias();
    let code = [Some(CODE), Some(PASSWORD)];
    assert_eq!(answering(&code, || connect(&host)).0, Ok(()));
    let terminals = [(); CHANNELS].map(|()| open(&host, "/", "", SIZE, None).unwrap());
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
    let host = server.alias();
    assert_eq!(answering(&[Some(PASSWORD)], || connect(&host)).0, Ok(()));
    relay.limit.send_replace(0);
    assert!(background(&host).is_err());
    relay.limit.send_replace(usize::MAX);
    std::thread::sleep(Duration::from_millis(500));
    let _terminals = [(); CHANNELS].map(|()| open(&host, "/", "", SIZE, None).unwrap());
    assert_eq!(server.log.lock().unwrap().connections, 1);
}

#[test]
fn an_address_that_does_not_answer_leaves_time_for_the_next() {
    // Windows tries a closed port for two seconds.
    let closed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let dead = closed.local_addr().unwrap();
    drop(closed);
    let open = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addresses = [dead, open.local_addr().unwrap()];
    let limit = Duration::from_millis(500);
    let stream = RUNTIME.block_on(login::connect_any(addresses, limit));
    assert_eq!(stream.unwrap().unwrap().peer_addr().unwrap(), addresses[1]);
    let stream = RUNTIME.block_on(login::connect_any([dead], limit));
    assert!(!matches!(stream, Some(Ok(_))));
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
        connect(&server.alias())
            .unwrap_err()
            .contains(&port.to_string())
    );
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
fn names_that_ssh_could_misread_are_refused() {
    for name in ["", "-oProxyCommand=x", "a b", "a\nb"] {
        assert!(connect(name).is_err(), "{name:?}");
    }
    assert!(super::super::command(&crate::host::Host::Ssh("box".into()), "/").is_none());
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

#[test]
fn ssh_launcher_identifies_only_the_client_and_requires_its_directory() {
    let (command, script) = terminal("/srv/a b", "private", Some(crate::Agent::Codex));
    assert!(command.ends_with(concat!(" ", app_id!(), " --agent codex")));
    assert!(!command.contains("/srv/a b") && !command.contains("private"));
    assert_eq!(script, lines("cd -- '/srv/a b' || exit 1\nprivate"));
    let (shell, _) = terminal("/srv", "private", None);
    assert_eq!(shell, sh(RECEIVE));
}

#[test]
fn startup_bounds_the_banner_and_total_wait_only_before_ready() {
    RUNTIME.block_on(async {
        let mut startup = Startup::new();
        assert_eq!(startup.push(&vec![b'x'; MAX_BANNER]), Ok(None));
        assert_eq!(startup.push(&READY[..5]), Ok(None));
        let tail = [&READY[5..], b"after"].concat();
        assert_eq!(startup.push(&tail), Ok(Some(MAX_BANNER)));
        assert!(startup.banner.ends_with(b"after"));
        assert!(
            startup
                .wait(async { Some(ChannelMsg::Close) })
                .await
                .is_some()
        );

        let mut startup = Startup::new();
        assert!(startup.push(&vec![b'x'; MAX_BANNER + READY.len()]).is_err());
        let mut startup = Startup::new();
        startup.deadline = Some(tokio::time::Instant::now());
        assert!(
            startup
                .wait(async { Some(ChannelMsg::Close) })
                .await
                .is_none()
        );
    });
}
