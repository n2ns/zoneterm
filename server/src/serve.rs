//! The server loop and file reads.
use crate::{drops, process};
use n2n_protocol::{files, frames::*};
use n2n_server::session;
use std::ffi::OsStr;
#[cfg(target_os = "linux")]
use std::ffi::{CString, c_char, c_int};
use std::fs::{File, Metadata};
use std::io::{self, Read};
#[cfg(target_os = "linux")]
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

pub fn main() {
    // Launch shells run helper commands. ZoneTerm itself talks over standard input and output.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(n2n_server::helper(&args));
    }
    let output = Arc::new(Mutex::new(io::stdout()));
    if write_frame(&mut *output.lock().unwrap(), 0, DATA, &[]).is_err() {
        return;
    }
    let mut input = io::stdin().lock();
    while let Ok(Some((id, operation, payload))) = read_frame(&mut input) {
        // A slow request must not hold up the others.
        let output = output.clone();
        std::thread::spawn(move || {
            let (status, data) = handle(operation, &payload);
            let _ = write_frame(&mut *output.lock().unwrap(), id, status, &data);
        });
    }
}

fn handle(operation: u8, payload: &[u8]) -> (u8, Vec<u8>) {
    match operation {
        READ_FILE if payload.len() >= 8 => {
            let limit = u64::from_le_bytes(payload[..8].try_into().unwrap());
            read_file(OsStr::from_bytes(&payload[8..]), limit)
        }
        CHECK_SESSION => match SessionCheck::decode(payload) {
            Some(check) => match check_session(&check) {
                Ok(valid) => (DATA, vec![u8::from(valid)]),
                Err(_) => (UNAVAILABLE, Vec::new()),
            },
            None => (UNAVAILABLE, Vec::new()),
        },
        RUN_HELPER => run_helper(payload),
        WRITE_FILE => {
            let status = FileWrite::decode(payload).map_or(UNAVAILABLE, |write| {
                let path = Path::new(OsStr::from_bytes(write.path));
                files::write(path, write.expected.as_ref(), write.data)
            });
            (status, Vec::new())
        }
        START_DROP => drops::start(payload),
        APPEND_DROP => (drops::append(payload), Vec::new()),
        _ => (UNAVAILABLE, Vec::new()),
    }
}

/// In a process of its own, which a helper command such as `time-limit` may end.
fn run_helper(args: &[u8]) -> (u8, Vec<u8>) {
    let output = std::env::current_exe().and_then(|server| {
        let mut command = Command::new(server);
        command
            .args(args.split(|&byte| byte == 0).map(OsStr::from_bytes))
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: setsid is async-signal-safe. An interactive shell would stop in the
        // background of a terminal that this server was started from.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            })
        };
        command.output()
    });
    match output {
        Ok(output) if output.status.success() => (DATA, output.stdout),
        _ => (UNAVAILABLE, Vec::new()),
    }
}

fn check_session(check: &SessionCheck) -> io::Result<bool> {
    // Compare with the resolved directory, as the client records it.
    let Ok(cwd) = std::fs::canonicalize(check.cwd) else {
        return Ok(false);
    };
    let (Some(cwd), Some(home)) = (cwd.to_str(), std::env::var_os("HOME")) else {
        return Ok(false);
    };
    Ok(cwd.starts_with('/')
        && Path::new(cwd).is_dir()
        && session::saved(
            home.as_ref(),
            check.client,
            check.id,
            cwd,
            check.launcher.is_some(),
            check.store_env,
            |key| std::env::var_os(key),
        )?
        && check
            .launcher
            .is_none_or(|shell| process::alone(shell, check.client)))
}

// <fcntl.h> on Linux.
#[cfg(target_os = "linux")]
const O_PATH: c_int = 0o1000_0000;
#[cfg(target_os = "linux")]
const O_CLOEXEC: c_int = 0o200_0000;

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn open(path: *const c_char, flags: c_int, ...) -> c_int;
}

/// Open `path` with O_PATH. The standard library cannot: on musl, O_ACCMODE includes O_PATH,
/// so `custom_flags` drops it.
#[cfg(target_os = "linux")]
fn pin(path: &OsStr) -> Option<File> {
    let path = CString::new(path.as_bytes()).ok()?;
    // SAFETY: `path` is NUL-terminated, and a valid descriptor is owned only by the File.
    let fd = unsafe { open(path.as_ptr(), O_PATH | O_CLOEXEC) };
    (fd >= 0).then(|| unsafe { File::from_raw_fd(fd) })
}

/// The status to answer unless this is a regular file of at most `limit` bytes.
fn check_file(info: io::Result<Metadata>, limit: u64) -> Result<(), u8> {
    match info {
        Ok(info) if !info.is_file() => Err(NOT_FILE),
        Ok(info) if info.len() > limit => Err(TOO_LARGE),
        Ok(_) => Ok(()),
        Err(_) => Err(UNAVAILABLE),
    }
}

/// O_PATH pins the target without opening a device or waiting on a FIFO. Read the checked
/// inode, even if a symlink changes between the check and the read.
#[cfg(target_os = "linux")]
fn open_file(path: &OsStr, limit: u64) -> Result<File, u8> {
    let pinned = pin(path).ok_or(UNAVAILABLE)?;
    check_file(pinned.metadata(), limit)?;
    File::open(format!("/proc/self/fd/{}", pinned.as_raw_fd())).map_err(|_| UNAVAILABLE)
}

/// macOS has no O_PATH. Check the path first so a device or FIFO is never opened on purpose,
/// then open without blocking and check the opened file again.
#[cfg(target_os = "macos")]
fn open_file(path: &OsStr, limit: u64) -> Result<File, u8> {
    use std::os::unix::fs::OpenOptionsExt;
    check_file(std::fs::metadata(path), limit)?;
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)
        .map_err(|_| UNAVAILABLE)?;
    check_file(file.metadata(), limit)?;
    Ok(file)
}

fn read_file(path: &OsStr, limit: u64) -> (u8, Vec<u8>) {
    let file = match open_file(path, limit) {
        Ok(file) => file,
        Err(status) => return (status, Vec::new()),
    };
    let mut data = Vec::new();
    match file.take(limit + 1).read_to_end(&mut data) {
        Ok(_) if data.len() as u64 > limit => (TOO_LARGE, Vec::new()),
        Ok(_) => (DATA, data),
        Err(_) => (UNAVAILABLE, Vec::new()),
    }
}
