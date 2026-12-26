//! Windows PTY exit ordering and final output delivery.
use super::{EventLoop, Msg, Notifier, Session, Status, WindowSize, Writer, job, tty};
use alacritty_terminal::{
    event::OnResize,
    tty::{EventedPty, EventedReadWrite},
};
use polling::{
    Event, Events, PollMode, Poller,
    os::iocp::{CompletionPacket, PollerIocpExt},
};
use std::{
    io::{self, Cursor, Read, Write},
    sync::Arc,
    time::Duration,
};

#[test]
fn pipe_workers_report_errors_without_another_packet() {
    struct Broken;
    impl Read for Broken {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }
    impl Write for Broken {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let assert_failure = |poll: &Poller| {
        let mut events = Events::new();
        let end = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            events.clear();
            let wait = end
                .checked_duration_since(std::time::Instant::now())
                .expect("missing IOCP failure");
            poll.wait(&mut events, Some(wait)).unwrap();
            if events.iter().any(|e| e.key == tty::PTY_PIPE_ERROR_TOKEN) {
                break;
            }
        }
    };
    let event = Event::readable(tty::PTY_READ_WRITE_TOKEN);
    let poll = Arc::new(Poller::new().unwrap());
    let mut reader = tty::UnblockedReader::new(Broken, 64);
    reader.register(&poll, event, PollMode::Level);
    assert_failure(&poll);

    let poll = Arc::new(Poller::new().unwrap());
    let mut writer = tty::UnblockedWriter::new(Broken, 64);
    writer.register(&poll, event, PollMode::Level);
    while writer.write(b"x").unwrap() == 0 {}
    assert_failure(&poll);
}

#[test]
fn full_ring_rearms_writes_when_the_next_packet_arrives() {
    struct GatedSink(Option<std::sync::mpsc::Receiver<()>>);
    impl Write for GatedSink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if let Some(gate) = self.0.take() {
                let _ = gate.recv();
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    const CAPACITY: usize = 64 * 1024;
    let (release, gate) = std::sync::mpsc::channel();
    let mut writer = tty::UnblockedWriter::new(GatedSink(Some(gate)), CAPACITY);
    let poll = Arc::new(Poller::new().unwrap());
    let packet = vec![b'x'; CAPACITY];
    // Piper can voluntarily yield before copying any bytes.
    let written = loop {
        let count = writer.write(&packet).unwrap();
        if count != 0 {
            break count;
        }
    };
    assert_eq!(written, CAPACITY);
    writer.register(&poll, Event::readable(2), PollMode::Level);
    writer.register(&poll, Event::writable(2), PollMode::Level);
    release.send(()).unwrap();
    let mut events = Events::new();
    poll.wait(&mut events, Some(Duration::from_secs(2)))
        .unwrap();
    assert!(events.iter().any(|event| event.writable));
}

#[test]
#[ignore = "requires Windows ConPTY"]
fn register_after_child_exit_still_receives_notification() {
    let config = tty::Options {
        shell: Some(tty::Shell::new(
            "cmd.exe".into(),
            vec!["/d".into(), "/c".into(), "exit".into()],
        )),
        ..Default::default()
    };
    let size = WindowSize {
        num_lines: 5,
        num_cols: 40,
        cell_width: 8,
        cell_height: 16,
    };
    let pty = tty::new(&config, size, 0).unwrap();
    let watcher = pty.child_watcher();
    // Wait for the actual exit callback before registering, without timing a process launch.
    let exit = watcher
        .event_rx()
        .recv_timeout(Duration::from_secs(5))
        .unwrap();
    assert!(matches!(exit, tty::ChildEvent::Exited(Some(status)) if status.success()));
    let poll = Arc::new(Poller::new().unwrap());
    watcher.register(&poll, Event::readable(tty::PTY_CHILD_EVENT_TOKEN));
    let mut events = Events::new();
    poll.wait(&mut events, Some(Duration::from_secs(1)))
        .unwrap();
    assert!(
        events
            .iter()
            .any(|event| event.key == tty::PTY_CHILD_EVENT_TOKEN)
    );
}

#[derive(Clone, Copy, Debug)]
enum Failure {
    Register,
    Read,
    Pipe,
    PipeAtExit,
    Resize,
    Panic,
}

// Normally deliver the exit first, followed by a delayed read larger than a single parser budget.
struct Tail {
    data: Cursor<Vec<u8>>,
    sink: io::Sink,
    pending: Option<Arc<Poller>>,
    read_started: Option<std::sync::mpsc::Sender<()>>,
    failure: Option<Failure>,
}

impl Read for Tail {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if matches!(self.failure, Some(Failure::Read)) {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        // With contention, delay the second batch until after the lock is released.
        // Without contention the first read is pending instead.
        if let Some(tx) = self.read_started.take() {
            tx.send(()).unwrap();
        } else if let Some(poll) = self.pending.take() {
            poll.post(CompletionPacket::new(Event::readable(
                tty::PTY_READ_WRITE_TOKEN,
            )))?;
            return Err(io::ErrorKind::WouldBlock.into());
        }
        self.data.read(buf)
    }
}

impl EventedReadWrite for Tail {
    type Reader = Self;
    type Writer = io::Sink;

    unsafe fn register(&mut self, poll: &Arc<Poller>, _: Event, _: PollMode) -> io::Result<()> {
        match self.failure {
            Some(Failure::Register) => return Err(io::Error::other("registration failed")),
            Some(Failure::Pipe | Failure::PipeAtExit) => {
                return poll.post(CompletionPacket::new(Event::readable(
                    tty::PTY_PIPE_ERROR_TOKEN,
                )));
            }
            Some(Failure::Read) => {
                return poll.post(CompletionPacket::new(Event::readable(
                    tty::PTY_READ_WRITE_TOKEN,
                )));
            }
            _ => {}
        }
        self.pending = Some(poll.clone());
        poll.post(CompletionPacket::new(Event::readable(
            tty::PTY_CHILD_EVENT_TOKEN,
        )))
    }

    fn reregister(&mut self, _: &Arc<Poller>, _: Event, _: PollMode) -> io::Result<()> {
        unreachable!()
    }

    fn deregister(&mut self, _: &Arc<Poller>) -> io::Result<()> {
        Ok(())
    }

    fn reader(&mut self) -> &mut Self::Reader {
        self
    }

    fn writer(&mut self) -> &mut Self::Writer {
        &mut self.sink
    }
}

impl EventedPty for Tail {
    fn next_child_event(&mut self) -> Option<tty::ChildEvent> {
        if matches!(self.failure, Some(Failure::Pipe)) {
            None
        } else {
            Some(tty::ChildEvent::Exited(None))
        }
    }
}

impl OnResize for Tail {
    fn on_resize(&mut self, _: WindowSize) {}

    fn try_on_resize(&mut self, _: WindowSize) -> io::Result<()> {
        match self.failure {
            Some(Failure::Resize) => Err(io::Error::other("resize failed")),
            Some(Failure::Panic) => panic!("resize panicked"),
            _ => Ok(()),
        }
    }
}

const SIZE: WindowSize = WindowSize {
    num_cols: 80,
    num_lines: 5,
    cell_width: 8,
    cell_height: 16,
};

#[test]
fn failed_pty_loop_closes_endpoint_and_wakes_ui_before_pty_drop() {
    for failure in [
        Failure::Register,
        Failure::Read,
        Failure::Pipe,
        Failure::Resize,
        Failure::Panic,
    ] {
        let (session, rx) = Session::pending(SIZE);
        let pty = Tail {
            data: Cursor::default(),
            sink: io::sink(),
            pending: None,
            read_started: None,
            failure: Some(failure),
        };
        let mut io = EventLoop::new(
            session.term.clone(),
            session.proxy.clone(),
            pty,
            true,
            false,
        )
        .unwrap();
        let channel = io.channel();
        session.proxy.endpoint.lock().writer = Writer::Ready {
            writer: Notifier(channel.clone()),
            _job: job::Job::new().unwrap(),
        };
        if matches!(failure, Failure::Resize | Failure::Panic) {
            channel.send(Msg::Resize(SIZE)).unwrap();
        }
        io.run();
        rx.try_recv().unwrap();
        let update = session.take_update(&crate::colors::DARK).unwrap();
        assert!(update.exited, "{failure:?}");
        assert_eq!(update.status, Status::Failed, "{failure:?}");
        assert!(matches!(
            session.proxy.endpoint.lock().writer,
            Writer::Closed
        ));
    }
}

#[test]
fn exit_flushes_pending_reads_and_unterminated_sync_frame() {
    check_final_frame(false, None);
}

#[test]
fn queued_child_exit_takes_priority_over_a_pipe_error() {
    check_final_frame(false, Some(Failure::PipeAtExit));
}

#[test]
fn grid_contention_does_not_consume_the_conpty_wait_budget() {
    check_final_frame(true, None);
}

fn check_final_frame(contended: bool, failure: Option<Failure>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut data = vec![b'x'; 130_000];
    data.extend_from_slice(b"\r\n\x1b[?2026hFINAL");
    let tail = Tail {
        data: Cursor::new(data),
        sink: io::sink(),
        pending: None,
        read_started: contended.then_some(tx),
        failure,
    };
    let (session, _) = Session::pending(SIZE);
    let term = session.term.clone();
    let lock = contended.then(|| term.lock());
    let reader = EventLoop::new(term.clone(), session.proxy.clone(), tail, true, false)
        .unwrap()
        .spawn();
    if contended {
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        std::thread::sleep(Duration::from_millis(300));
    }
    drop(lock);
    reader.join().unwrap();
    let update = session.take_update(&crate::colors::DARK).unwrap();
    assert!(update.exited);
    assert_ne!(update.status, Status::Failed);
    let view: String = term
        .lock()
        .grid()
        .display_iter()
        .map(|cell| cell.c)
        .collect();
    assert!(view.trim_end().ends_with("FINAL"));
}
