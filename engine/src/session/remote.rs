//! Terminals on an SSH server. They have no local process or pseudoterminal, so their output
//! goes from the connection to the grid without Alacritty's event loop.
use super::*;
use crate::host::ssh::{self, Output, Reader};
use alacritty_terminal::term::{Config, Osc52};
use alacritty_terminal::vte::ansi::Processor;

/// Bytes parsed before the grid lock is released for a moment.
const MAX_LOCKED_READ: usize = u16::MAX as usize;

impl Session {
    pub(super) fn start_remote(
        alias: &str,
        directory: &str,
        size: WindowSize,
        args: &[String],
        policy: LaunchPolicy,
    ) -> io::Result<(Self, async_channel::Receiver<()>)> {
        let (session, rx) = Self::pending(size);
        let proxy = session.proxy.clone();
        let term = session.term.clone();
        // A server may write the clipboard, as local programs do, but not read what the user
        // copied elsewhere.
        term.lock().set_options(Config {
            osc52: Osc52::OnlyCopy,
            ..Default::default()
        });
        let agent = launcher(args);
        let token = protocol::token()?;
        let script = script(&token, args, policy, &host::ssh_helper_path(alias));
        proxy.state.lock().binding = Binding::new(token);
        let (alias, directory) = (alias.to_owned(), directory.to_owned());
        std::thread::Builder::new()
            .name("SSH reader".into())
            .spawn(
                move || match ssh::open(&alias, &directory, &script, size, agent) {
                    Ok((input, reader)) => {
                        if proxy.attach(input) {
                            read(&term, &proxy, reader);
                        }
                    }
                    Err(message) => {
                        proxy.state.lock().update.disconnected = true;
                        proxy.fail(message);
                    }
                },
            )?;
        Ok((session, rx))
    }
}

/// Expose only a compiled client name to the remote launcher's process list.
fn launcher(args: &[String]) -> Option<Agent> {
    let args = match args {
        [flag, _, args @ ..] if flag == "--return-to-shell" => args,
        args => args,
    };
    match args {
        [mode, name, ..] if matches!(mode.as_str(), "--agent" | "--restore-agent") => {
            Agent::from_command(name)
        }
        _ => None,
    }
}

/// The bridge that `monitored` runs on a local host, with its environment and `args`.
fn script(token: &str, args: &[String], policy: LaunchPolicy, helper: &str) -> String {
    let policy = LaunchPolicy {
        // Only WSL has them.
        #[cfg(windows)]
        append_windows_system_path: false,
        ..policy
    };
    let bridge = crate::ai::launch::script(policy, helper);
    let args = args.iter().map(|arg| ssh::quote(arg)).collect::<Vec<_>>();
    format!(
        "export N2N_PTY_TOKEN={token}\nset -- {}\n{bridge}",
        args.join(" ")
    )
}

impl Proxy {
    /// Send what was typed during the login. Returns whether the terminal is still open.
    fn attach(&self, input: ssh::Input) -> bool {
        let mut endpoint = self.endpoint.lock();
        let Writer::Starting(pending) = &mut endpoint.writer else {
            return false;
        };
        input.send(std::mem::take(pending));
        input.resize(endpoint.size);
        endpoint.writer = Writer::Remote(input);
        true
    }
}

fn read(term: &FairMutex<Term<Proxy>>, proxy: &Proxy, mut reader: Reader) {
    let mut parser: Processor = Processor::new();
    let exited = loop {
        // A program that begins a synchronized update may never end it.
        let timeout = parser.sync_timeout().sync_timeout();
        let timeout = timeout.map(|end| end.saturating_duration_since(Instant::now()));
        match reader.next(timeout) {
            Some(Some(Output::Data(bytes))) => {
                for bytes in bytes.chunks(MAX_LOCKED_READ) {
                    parser.advance(&mut *term.lock(), bytes);
                }
                if parser.sync_bytes_count() < bytes.len() {
                    proxy.send_event(Event::Wakeup);
                }
            }
            Some(Some(Output::Exited)) => break true,
            Some(None) => break false,
            None => {
                parser.stop_sync(&mut *term.lock());
                proxy.send_event(Event::Wakeup);
            }
        }
    };
    parser.stop_sync(&mut *term.lock());
    proxy.send_event(Event::Wakeup);
    if exited {
        term.lock().exit();
    } else {
        proxy.state.lock().update.disconnected = true;
        proxy.send_event(Event::PtyError);
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::host::ssh::test_server::{PASSWORD, Policy, Server};
    use crate::host::ssh::{questions, tests::turn};

    #[test]
    fn only_client_launches_have_a_launcher() {
        let args = Launch::New(Agent::Codex).arguments("/tmp").unwrap();
        assert_eq!(launcher(&args), Some(Agent::Codex));
        let mut overlay = vec!["--return-to-shell".into(), "/tmp".into()];
        overlay.extend(args);
        assert_eq!(launcher(&overlay), Some(Agent::Codex));
        assert_eq!(launcher(&[]), None);
    }

    const SIZE: WindowSize = WindowSize {
        num_lines: 10,
        num_cols: 60,
        cell_width: 8,
        cell_height: 16,
    };

    fn screen(session: &Session) -> String {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        let term = session.term.lock();
        let end = Point::new(term.bottommost_line(), term.last_column());
        term.bounds_to_string(Point::new(Line(0), Column(0)), end)
    }

    /// Collect updates until `done`.
    fn wait(
        session: &Session,
        rx: &async_channel::Receiver<()>,
        done: impl Fn(&Update) -> bool,
    ) -> Update {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if rx.try_recv().is_ok()
                && let Some(update) = session.take_update(&crate::colors::DARK)
                && done(&update)
            {
                return update;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no update, screen: {}", screen(session));
    }

    fn wait_for(session: &Session, text: &str) {
        let end = Instant::now() + Duration::from_secs(10);
        while !screen(session).contains(text) {
            assert!(Instant::now() < end, "no {text}: {}", screen(session));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn launch(host: &Host) -> (Session, async_channel::Receiver<()>) {
        Session::launch(host, "/srv", SIZE, None, &LaunchPolicy::default()).unwrap()
    }

    #[test]
    fn remote_terminals_run_exit_and_report_a_lost_connection() {
        let _turn = turn();
        let server = Server::start(Policy {
            password: true,
            ..Default::default()
        });
        server.configure("stricthostkeychecking accept-new");
        let host = server.host();
        let (session, rx) = launch(&host);
        // Input typed during the login is kept, and the latest size applies.
        session.input(b"early".to_vec());
        session.resize(WindowSize {
            num_cols: 50,
            ..SIZE
        });
        questions()
            .recv_blocking()
            .unwrap()
            .answer(PASSWORD.to_owned().into());
        for text in ["ready 60x10", "early", "size 50x10"] {
            wait_for(&session, text);
        }

        // An unfinished synchronized update is shown after its timeout.
        session.input(b"\x1b[?2026hheld".to_vec());
        wait_for(&session, "held");
        // The server may set the clipboard but not read it.
        session.input(b"\x1b]52;c;?\x07\x1b]52;c;aGk=\x07read".to_vec());
        let update = wait(&session, &rx, |update| update.copy.is_some());
        assert_eq!(update.copy.as_deref(), Some("hi"));
        wait_for(&session, "read");

        session.input(b"exit\r".to_vec());
        let update = wait(&session, &rx, |update| update.exited);
        assert!(!update.disconnected && update.start_error.is_none());

        let (session, rx) = launch(&host);
        wait_for(&session, "ready");
        session.input(b"cut\r".to_vec());
        let update = wait(&session, &rx, |update| update.exited);
        assert!(update.disconnected);
        assert!(screen(&session).contains("ready"));
    }

    #[test]
    fn a_refused_login_reports_why_the_terminal_did_not_start() {
        let _turn = turn();
        let server = Server::start(Policy {
            password: true,
            ..Default::default()
        });
        let (session, rx) = launch(&server.host());
        drop(questions().recv_blocking().unwrap());
        let update = wait(&session, &rx, |update| update.exited);
        assert!(update.start_error.is_some() && update.disconnected);
    }

    /// A server whose commands run in WSL. An empty home is the user's own.
    #[cfg(windows)]
    pub(in crate::session) struct Linux {
        pub server: Server,
        home: String,
    }

    #[cfg(windows)]
    fn wsl(script: &str) -> String {
        let mut command = host::command(&host::test_host(), "/").unwrap();
        let output = command.args(["/bin/sh", "-c", script]).output().unwrap();
        assert!(output.status.success(), "{script}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    #[cfg(windows)]
    impl Linux {
        pub fn start(home: &str) -> Self {
            let linux = Self::log_in(home, |port| port);
            host::start_helper(&linux.server.host());
            linux
        }

        /// Log in through the port that `route` returns for the server's port.
        fn log_in(home: &str, route: impl FnOnce(u16) -> u16) -> Self {
            let server = Server::start(Policy {
                password: true,
                // As small as that of Dropbear.
                window: Some(24 * 1024),
                linux: Some(home.to_owned()),
                ..Default::default()
            });
            let port = route(server.port());
            server.configure(&format!("stricthostkeychecking accept-new\nport {port}"));
            let home = home.to_owned();
            let linux = Self { server, home };
            let host = linux.server.host();
            let login = std::thread::spawn(move || ssh::connect(host.alias().unwrap()));
            let question = questions().recv_blocking().unwrap();
            question.answer(PASSWORD.to_owned().into());
            assert_eq!(login.join().unwrap(), Ok(()));
            linux
        }
    }

    #[cfg(windows)]
    impl Drop for Linux {
        fn drop(&mut self) {
            if self.home.starts_with("/tmp/n2n-ssh-test.") {
                wsl(&format!("rm -rf '{}'", self.home));
            }
        }
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution with Python"]
    fn an_ssh_helper_command_can_run_longer_than_other_requests() {
        let _turn = turn();
        let home = wsl("mktemp -d /tmp/n2n-ssh-test.XXXXXXXXXX");
        let linux = Linux::log_in(home.trim(), |port| port);
        // The alias led to a Mac before.
        host::remember_mac(&linux.server.alias());
        let command = ["time-limit", "60", "/bin/sh", "-c", "sleep 31; echo done"];
        let (query, timeout) = (host::Query::default(), Duration::from_secs(60));
        let output = host::run_helper(&query, &linux.server.host(), &command, timeout).unwrap();
        assert_eq!(output.as_deref(), Some(&b"done\n"[..]));
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution with Python"]
    fn a_host_that_cannot_run_the_helper_is_not_taken_for_a_lost_connection() {
        let _turn = turn();
        // The helper cannot be installed in place of a file.
        let home =
            wsl("d=$(mktemp -d /tmp/n2n-ssh-test.XXXXXXXXXX) && touch $d/.n2n-server && echo $d");
        // The installation fails while ZoneTerm is still sending the helper.
        let linux = Linux::log_in(home.trim(), slow_link);
        let host = linux.server.host();
        let id = SessionId::parse(Agent::Claude, "00000000-0000-0000-0000-000000000005").unwrap();
        let check = || {
            let query = host::Query::default();
            crate::ai::recovery::check_session(&host, "/tmp", Agent::Claude, &id, &query, None)
        };
        assert_eq!(check().unwrap_err().kind(), io::ErrorKind::NotFound);
        // Terminals open anyway.
        let (session, _rx) = launch(&host);
        wait_for(&session, "$");
        drop(session);
        let offline = Server::start(Policy::default());
        let query = host::Query::default();
        let error = crate::ai::recovery::check_session(
            &offline.host(),
            "/tmp",
            Agent::Claude,
            &id,
            &query,
            None,
        )
        .unwrap_err();
        assert_ne!(error.kind(), io::ErrorKind::NotFound);
    }

    /// A port that forwards 40 KB/s from ZoneTerm to `target`.
    #[cfg(windows)]
    fn slow_link(target: u16) -> u16 {
        use std::io::{Read, Write};
        use std::net::{Shutdown, TcpListener, TcpStream};
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut near, _) = listener.accept().unwrap();
            let mut far = TcpStream::connect(("127.0.0.1", target)).unwrap();
            let (mut back, mut reply) = (near.try_clone().unwrap(), far.try_clone().unwrap());
            std::thread::spawn(move || io::copy(&mut reply, &mut back));
            let mut data = [0; 4096];
            while let Ok(size @ 1..) = near.read(&mut data) {
                if far.write_all(&data[..size]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = far.shutdown(Shutdown::Both);
        });
        port
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution with Python"]
    fn the_helper_installs_over_a_slow_link() {
        let _turn = turn();
        let home = wsl("mktemp -d /tmp/n2n-ssh-test.XXXXXXXXXX");
        let linux = Linux::log_in(home.trim(), slow_link);
        let host = linux.server.host();
        let begin = Instant::now();
        host::start_helper(&host);
        println!("installed after {:?}", begin.elapsed());
        let id = SessionId::parse(Agent::Claude, "00000000-0000-0000-0000-000000000005").unwrap();
        let query = host::Query::default();
        let check =
            crate::ai::recovery::check_session(&host, "/tmp", Agent::Claude, &id, &query, None);
        assert!(!check.unwrap());
        assert!(begin.elapsed() > Duration::from_secs(30));
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution with Python"]
    fn ssh_ai_launch_requires_its_directory_and_has_a_verifiable_launcher() {
        let _turn = turn();
        let home = wsl("mktemp -d /tmp/n2n-ssh-test.XXXXXXXXXX");
        let home = home.trim();
        let linux = Linux::start(home);
        let host = linux.server.host();
        let id = "00000000-0000-0000-0000-000000000005";
        let thread = SessionId::parse(Agent::Claude, id).unwrap();
        let project = home.replace(['/', '.'], "-");
        // The foreground script waits for a line without starting any subprocesses.
        wsl(&format!(
            r#"cd {home} && mkdir -p .claude/projects/{project} &&
            echo 'export PATH="$HOME:/usr/bin:/bin"' > .bash_profile &&
            printf '%s\n' '#!/bin/bash' 'echo fixture-ready' 'read -r line' > claude &&
            chmod +x claude &&
            echo '{{"type":"user","sessionId":"{id}","cwd":"{home}"}}' > .claude/projects/{project}/{id}.jsonl"#
        ));
        let launch = |cwd: &str, overlay| {
            Session::launch_in_tab(
                &host,
                cwd,
                SIZE,
                Some(Launch::New(Agent::Claude)),
                &LaunchPolicy::default(),
                overlay,
            )
            .unwrap()
        };
        let (missing, rx) = launch(&format!("{home}/missing"), true);
        wait(&missing, &rx, |u| u.exited);
        assert!(!screen(&missing).contains("fixture-ready"));
        for overlay in [false, true] {
            let (session, rx) = launch(home, overlay);
            wait_for(&session, "fixture-ready");
            wait(&session, &rx, |_| {
                session.proxy.state.lock().launcher.is_some()
            });
            let launcher = session.proxy.state.lock().launcher.unwrap();
            assert!(
                crate::ai::recovery::check_session(
                    &host,
                    home,
                    Agent::Claude,
                    &thread,
                    &host::Query::default(),
                    Some(launcher)
                )
                .unwrap()
            );
            session.input(b"done\r".to_vec());
            wait(&session, &rx, |u| u.command_exited || u.exited);
        }
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution with Python"]
    fn a_linux_server_lists_reads_and_reports_ai_clients() {
        use crate::host::{FileRead, Query, read_file};
        let _turn = turn();
        let home = wsl(
            r#"d=$(mktemp -d /tmp/n2n-ssh-test.XXXXXXXXXX) && echo 'echo noise' > "$d/.bashrc" && echo "$d""#,
        );
        let linux = Linux::start(home.trim());
        let (host, home) = (linux.server.host(), &linux.home);
        let id = "00000000-0000-0000-0000-000000000005";
        // A client that prints its arguments and waits for a line.
        wsl(&format!(
            r#"cd {home} && mkdir -p '.local/bin' "it's 目录/sub" && printf 'hello' > "it's 目录/a b" &&
            printf '%s\n' '#!/bin/bash' 'printf "args:%s\\n" "$*"' 'exec -a claude sleep 60' > .local/bin/claude &&
            chmod +x .local/bin/claude"#
        ));

        let directory = format!("{home}/it's 目录");
        let entries = crate::dirs::entries(&host, &directory).unwrap();
        let entries: Vec<_> = entries
            .iter()
            .map(|e| (e.name.as_str(), e.is_dir))
            .collect();
        assert_eq!(entries, [("sub", true), ("a b", false)]);
        assert_eq!(crate::dirs::list(&host, &directory).unwrap(), ["sub"]);
        assert!(crate::dirs::list(&host, "/missing").is_err());
        let read = |path: &str, limit| read_file(&Query::default(), &host, path, limit);
        let file = format!("{directory}/a b");
        assert!(matches!(read(&file, 5), FileRead::Data(data) if data == b"hello"));
        assert!(matches!(read(&file, 4), FileRead::TooLarge));
        assert!(matches!(read(&directory, 5), FileRead::NotFile));
        assert!(
            crate::cli::probe(&host)
                .unwrap()
                .agents
                .contains(&Agent::Claude)
        );

        // A terminal starts in its directory, follows `cd` and shows no part of its script.
        let size = WindowSize {
            num_cols: 100,
            num_lines: 24,
            ..SIZE
        };
        let launch = |launch| {
            Session::launch(&host, &directory, size, launch, &LaunchPolicy::default()).unwrap()
        };
        let (session, rx) = launch(None);
        session.input(b"printf '<%s>' \"$PWD\" \"${N2N_PTY_TOKEN-none}\"; cd sub\r".to_vec());
        wait_for(&session, &format!("<{directory}><none>"));
        assert!(!screen(&session).contains("n2n_"), "{}", screen(&session));
        wait(&session, &rx, |update| {
            update.cwd.as_deref() == Some(&format!("{directory}/sub"))
        });
        session.input(b"claude\r".to_vec());
        wait(&session, &rx, |update| update.agent == Some(Agent::Claude));
        session.input(b"\x03".to_vec());
        let update = wait(&session, &rx, |update| update.ended.is_some());
        assert_eq!(update.ended.unwrap().agent, Agent::Claude);
        session.input(b"exit\r".to_vec());
        assert!(!wait(&session, &rx, |update| update.exited).disconnected);

        // Ctrl+C typed during the start does not end the terminal.
        let (session, _rx) = launch(None);
        session.input(b"\x03".to_vec());
        std::thread::sleep(Duration::from_secs(1));
        session.input(b"echo ali''ve\r".to_vec());
        wait_for(&session, "alive");
        drop(session);

        // Only a session with a record in this home can be restored.
        let thread = SessionId::parse(Agent::Claude, id).unwrap();
        let valid = |cwd: &str| {
            let query = Query::default();
            crate::ai::recovery::check_session(&host, cwd, Agent::Claude, &thread, &query, None)
                .unwrap()
        };
        assert!(!valid(home));
        let project = home.replace(['/', '.'], "-");
        wsl(&format!(
            r#"cd {home} && mkdir -p '.claude/projects/{project}' &&
            printf '{{"type":"user","sessionId":"{id}","cwd":"{home}"}}\n' > '.claude/projects/{project}/{id}.jsonl'"#
        ));
        assert!(valid(home));
        let restore = Some(Launch::Restore(Agent::Claude, thread.clone()));
        let (session, rx) =
            Session::launch(&host, home, size, restore, &LaunchPolicy::default()).unwrap();
        wait(&session, &rx, |update| update.agent == Some(Agent::Claude));
        wait_for(&session, id);

        // Closing a terminal ends its programs and removes its private directory.
        drop(session);
        let end = Instant::now() + Duration::from_secs(10);
        let left = format!(
            "for p in /proc/[0-9]*; do tr '\\0' '\\n' < $p/environ 2>/dev/null | \
             grep -qx 'HOME={home}' && tr '\\0' ' ' < $p/cmdline && echo; done; true"
        );
        while wsl(&left).contains("claude") {
            assert!(Instant::now() < end, "{}", wsl(&left));
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}
