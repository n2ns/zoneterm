//! Host integration fixtures. Never change HOME for the test runner or target
//! processes by name. Each test owns one temporary directory and server slot.
use super::*;
use crate::app_id;
use crate::host::test_host;
use std::cell::RefCell;
use std::process::Command;

thread_local! {
    static ACTIVE: RefCell<Option<(String, Slot)>> = const { RefCell::new(None) };
}

/// As if `host` had been a Mac so far.
#[cfg(windows)]
pub(in crate::host) fn remember_mac(alias: &str) {
    SSH_BUILDS.lock().unwrap().insert(alias.to_owned(), &MAC);
}

pub(super) fn isolated_slot() -> Option<Slot> {
    ACTIVE.with_borrow(|owned| owned.as_ref().map(|(_, slot)| slot.clone()))
}

pub(super) fn isolate(mut command: Command) -> Command {
    ACTIVE.with_borrow(|owned| {
        if let Some((home, _)) = owned {
            command.args(["/usr/bin/env", &format!("HOME={home}")]);
        }
    });
    command
}

struct Fixture(String);

impl Fixture {
    fn new() -> Self {
        // macOS resolves /tmp to /private/tmp in the process list.
        let root = if cfg!(target_os = "macos") {
            "/private/tmp"
        } else {
            "/tmp"
        };
        let prefix = format!("{root}/n2n-server-test.");
        let output = crate::host::command(&test_host(), "/")
            .unwrap()
            .args(["mktemp", "-d", &format!("{prefix}XXXXXXXXXX")])
            .output()
            .unwrap();
        assert!(output.status.success());
        let home = String::from_utf8(output.stdout).unwrap().trim().to_owned();
        let suffix = home.strip_prefix(&prefix).unwrap();
        assert!(suffix.len() == 10 && suffix.bytes().all(|c| c.is_ascii_alphanumeric()));
        assert!(
            ACTIVE
                .replace(Some((home.clone(), Slot::default())))
                .is_none()
        );
        Self(home)
    }

    // A real pipe peer that announces readiness, then follows a fixed reply
    // schedule. It exits on EOF even when a test panics.
    fn peer(&self, script: &str) {
        shell(&format!(
            r#"set -e
dir="$HOME/.n2n-server/$1"
mkdir -p "$dir"
cat > "$dir/n2n-server" <<'EOF'
#!/bin/sh
printf '\005\000\000\000\000\000\000\000\000'
{script}
EOF
chmod 755 "$dir/n2n-server""#
        ));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // The idle watcher also owns the slot. Release the server now,
        // before unlinking its executable, rather than waiting for IDLE.
        if let Some((_, slot)) = ACTIVE.replace(None) {
            slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
        let _ = crate::host::command(&test_host(), "/")
            .unwrap()
            .args(["/bin/rm", "-rf", &self.0])
            .status();
    }
}

fn shell(script: &str) -> Vec<u8> {
    assert!(isolated_slot().is_some());
    let output = server_command(&test_host())
        .unwrap()
        .args(["/bin/sh", "-c", script, "sh", LOCAL.id])
        .stderr(Stdio::inherit())
        .output()
        .unwrap();
    assert!(output.status.success(), "{script}");
    output.stdout
}

fn connect() -> Arc<Server> {
    Server::get(
        &test_host(),
        &Query::default(),
        Instant::now() + Duration::from_secs(30),
    )
    .unwrap()
}

#[test]
fn queued_requests_obey_deadlines_and_cancellation() {
    let lock = Mutex::new(());
    let _held = lock.lock().unwrap();
    let deadline = Instant::now() + Duration::from_millis(10);
    assert_eq!(
        lock_before(&lock, &Query::default(), deadline)
            .unwrap_err()
            .kind(),
        io::ErrorKind::TimedOut
    );
    let (owner, query) = Query::cancellable();
    drop(owner);
    assert_eq!(
        lock_before(&lock, &query, Instant::now() + Duration::from_secs(1))
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
#[ignore = "requires a native host or WSL"]
fn two_requests_can_complete_out_of_order() {
    let fixture = Fixture::new();
    fixture.peer(
        r#"dd bs=1 count=18 of=/dev/null 2>/dev/null
printf '\006\000\000\000\002\000\000\000\000B'
printf '\006\000\000\000\001\000\000\000\000A'
exec cat >/dev/null"#,
    );
    let server = connect();
    let send = |operation| {
        server.call(
            &Query::default(),
            Instant::now() + Duration::from_secs(4),
            operation,
            &[],
        )
    };
    std::thread::scope(|scope| {
        let read = scope.spawn(|| send(READ_FILE));
        // The first ID is assigned under the writer lock.
        let start = Instant::now();
        while server.next.load(Ordering::Relaxed) == 1 {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(send(CHECK_SESSION).unwrap(), (DATA, b"B".to_vec()));
        assert_eq!(read.join().unwrap().unwrap(), (DATA, b"A".to_vec()));
    });
}

#[test]
#[ignore = "requires a native host or WSL"]
fn a_peer_that_never_reads_cannot_block_the_writer() {
    let fixture = Fixture::new();
    fixture.peer("exec sleep 5");
    let server = connect();
    shell(r#"rm "$HOME/.n2n-server/$1/n2n-server""#);
    let payload = vec![0; 4 * 1024 * 1024];
    let start = Instant::now();
    let error = server
        .call(
            &Query::default(),
            start + Duration::from_millis(400),
            READ_FILE,
            &payload,
        )
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(start.elapsed() < Duration::from_secs(3));
    assert!(server.pending.lock().unwrap().is_none());
    assert!(!Arc::ptr_eq(&server, &connect()));
}

#[test]
#[ignore = "requires a native host or WSL"]
fn a_stuck_server_is_replaced() {
    let fixture = Fixture::new();
    // Closing its output would count as an exit. In WSL, wsl.exe keeps the pipe open anyway.
    fixture.peer("exec cat 3>&1 >/dev/null");
    let server = connect();
    shell(r#"rm "$HOME/.n2n-server/$1/n2n-server""#);
    let start = Instant::now();
    assert!(
        !check_session(
            &Query::default(),
            &test_host(),
            "claude",
            "00000000-0000-0000-0000-000000000000",
            "/tmp",
            &[],
            None,
        )
        .is_ok()
    );
    let elapsed = start.elapsed();
    assert!(
        (Duration::from_secs(5)..Duration::from_secs(8)).contains(&elapsed),
        "{elapsed:?}"
    );
    assert!(!Arc::ptr_eq(&server, &connect()));
}

#[test]
#[ignore = "requires a native host or WSL"]
fn records_that_cannot_be_read_now_are_an_error() {
    let fixture = Fixture::new();
    fixture.peer(
        r#"dd bs=1 count=9 of=/dev/null 2>/dev/null
printf '\005\000\000\000\001\000\000\000\003'
exec cat >/dev/null"#,
    );
    let query = Query::default();
    let id = "00000000-0000-0000-0000-000000000000";
    let start = Instant::now();
    check_session(&query, &test_host(), "claude", id, "/tmp", &[], None).unwrap_err();
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
#[ignore = "requires a native host or WSL"]
fn an_install_removes_only_old_copies_that_no_process_runs() {
    let _fixture = Fixture::new();
    // The path in the home directory can lead through a link.
    shell(r#"mkdir "$HOME/linked" && ln -s linked "$HOME/.n2n-server""#);
    connect();
    shell(
        r#"set -e
        for build in running idle installed; do
            mkdir -p "$HOME/.n2n-server/$build"
            cp "$HOME/.n2n-server/$1/n2n-server" "$HOME/.n2n-server/$build/"
        done
        # Another window has just installed the third one and is about to start it.
        touch -t 202601010000 "$HOME/.n2n-server/running" "$HOME/.n2n-server/idle""#,
    );
    let mut other = server_command(&test_host())
        .unwrap()
        .args([
            "/bin/sh",
            "-c",
            r#"exec "$HOME/.n2n-server/running/n2n-server""#,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = other.stdout.take().unwrap();
    assert!(matches!(read_frame(&mut output), Ok(Some((0, DATA, _)))));
    slot_of(&test_host()).lock().unwrap().take();
    shell(r#"rm "$HOME/.n2n-server/$1/n2n-server""#);
    connect();
    let left = shell(r#"ls "$HOME/.n2n-server""#);
    drop(other.stdin.take());
    let _ = other.wait();
    assert_eq!(
        String::from_utf8(left).unwrap(),
        format!("{}\ninstalled\nrunning\n", LOCAL.id)
    );
}

#[test]
#[ignore = "requires a native host or WSL"]
fn a_cancelled_request_starts_nothing() {
    let _fixture = Fixture::new();
    let (owner, query) = Query::cancellable();
    drop(owner);
    let start = Instant::now();
    let result = request(&query, &test_host(), READ_FILE, &[], Duration::from_secs(1));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert!(start.elapsed() < Duration::from_millis(100));
    shell(r#"[ ! -e "$HOME/.n2n-server" ]"#);
}

#[cfg(windows)]
#[test]
#[ignore = "requires WSL and Ubuntu_26"]
fn installs_the_server_and_reads_through_it() {
    let fixture = Fixture::new();
    let read = |name: &str| {
        read_file(
            &Query::default(),
            &test_host(),
            &format!("{}/{}", fixture.0, name),
            8,
        )
    };
    shell(
        r#"cd "$HOME" && printf 'hello\n' > 示例.txt && mkfifo fifo && head -c 9 /dev/zero > large"#,
    );
    assert!(matches!(read("示例.txt"), FileRead::Data(d) if d == b"hello\n"));
    shell(r#"[ -x "$HOME/.n2n-server/$1/n2n-server" ]"#);
    assert!(matches!(read(""), FileRead::NotFile));
    assert!(matches!(read("fifo"), FileRead::NotFile));
    assert!(matches!(
        read_file(&Query::default(), &test_host(), "/dev/zero", 8),
        FileRead::NotFile
    ));
    assert!(matches!(read("large"), FileRead::TooLarge));
    assert!(matches!(read("missing"), FileRead::Unavailable));
    connect().peer.lock().unwrap().kill();
    let start = Instant::now();
    while !matches!(read("示例.txt"), FileRead::Data(_)) {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "server not restarted"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "requires a native host or WSL; waits for the server to go idle"]
fn an_idle_server_stops() {
    let _fixture = Fixture::new();
    let first = Arc::downgrade(&connect());
    assert!(first.upgrade().is_some());
    std::thread::sleep(IDLE + Duration::from_secs(10));
    assert!(first.upgrade().is_none());
    connect();
}

#[cfg(not(windows))]
#[test]
#[ignore = "requires a local host"]
fn helper_commands_run_the_installed_server() {
    let fixture = Fixture::new();
    let mut command = crate::host::command(&test_host(), "/").unwrap();
    command.env("HOME", &fixture.0);
    let output = crate::host::time_limit(&mut command, &["5"])
        .args(["/bin/echo", "limited"])
        .output()
        .unwrap();
    assert_eq!(output.stdout, b"limited\n");
    shell(r#"[ -x "$HOME/.n2n-server/$1/n2n-server" ]"#);
    let report = shell(&format!(
        "N2N_PTY_TOKEN=key {} report 7506 x",
        helper_path()
    ));
    assert!(report.starts_with(b"\x1b]7506;"), "{report:?}");
}

#[test]
#[ignore = "requires a native host or WSL"]
fn saves_files_through_the_server() {
    let fixture = Fixture::new();
    let path = format!("{}/示例.sh", fixture.0);
    let write = |expected: Option<&[u8]>, data: &[u8]| {
        write_file(
            &Query::default(),
            &test_host(),
            &path,
            expected.map(n2n_protocol::files::digest),
            data,
        )
    };
    let read = || match read_file(&Query::default(), &test_host(), &path, 99) {
        FileRead::Data(data) => data,
        _ => panic!("could not read the file"),
    };
    let file = r#"cd "$HOME" && printf 'one\r\n' > 示例.sh && chmod 751 示例.sh"#;
    shell(file);
    assert_eq!(write(Some(b"one\r\n"), b"two\r\n"), FileWritten::Done);
    assert_eq!(read(), b"two\r\n");
    assert!(shell(r#"ls -l "$HOME/示例.sh""#).starts_with(b"-rwxr-x--x"));
    assert_eq!(write(Some(b"one\r\n"), b"three"), FileWritten::Changed);
    assert_eq!(read(), b"two\r\n");
    shell(r#"rm "$HOME/示例.sh""#);
    assert_eq!(write(Some(b"two\r\n"), b"three"), FileWritten::Changed);
    assert_eq!(write(None, b"three"), FileWritten::Done);
    assert_eq!(read(), b"three");
}

#[test]
#[ignore = "requires a native host or WSL"]
fn uploads_a_file_in_parts() {
    let fixture = Fixture::new();
    let data: Vec<u8> = (0..(2 << 20) + 7).map(|i| (i % 251) as u8).collect();
    let send = |name: &str, mut data: &[u8]| {
        upload(&Query::default(), &test_host(), name, &mut data).unwrap()
    };
    let path = send("图 1.bin", &data);
    let folder = format!(concat!("{}/.cache/", app_id!(), "/drops/"), fixture.0);
    assert!(path.starts_with(&folder) && path.ends_with("/图 1.bin"));
    let read = |path: &str| match read_file(&Query::default(), &test_host(), path, 4 << 20) {
        FileRead::Data(data) => data,
        _ => panic!("could not read {path}"),
    };
    assert!(read(&path) == data);
    let empty = send("图 1.bin", &[]);
    assert_ne!(empty, path);
    assert_eq!(read(&empty), b"");
}
