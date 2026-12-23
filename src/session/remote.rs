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
        host: String,
        directory: String,
        size: WindowSize,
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
        // The server never learns this key, so it cannot report a trusted AI session.
        proxy.state.lock().binding = Binding::new(protocol::token()?);
        std::thread::Builder::new()
            .name("SSH reader".into())
            .spawn(move || match ssh::open(&host, &directory, size) {
                Ok((input, reader)) => {
                    if proxy.attach(input) {
                        read(&term, &proxy, reader);
                    }
                }
                Err(message) => {
                    proxy.state.lock().update.disconnected = true;
                    proxy.fail(message);
                }
            })?;
        Ok((session, rx))
    }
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
mod tests {
    use super::*;
    use crate::host::ssh::test_server::{PASSWORD, Policy, Server};
    use crate::host::ssh::{questions, tests::turn};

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

    fn launch(host: &str) -> (Session, async_channel::Receiver<()>) {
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
}
