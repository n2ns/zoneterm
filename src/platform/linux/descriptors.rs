//! Descriptors that the process inherits.
use std::ffi::c_int;

unsafe extern "C" {
    fn fcntl(fd: c_int, command: c_int, ...) -> c_int;
}

// From <fcntl.h>.
const F_SETFD: c_int = 2;
const FD_CLOEXEC: c_int = 1;

/// Keep everything but the standard streams from the shells and other programs that ZoneTerm
/// starts. An AppImage stays mounted while a process holds the descriptors of its runtime, also
/// one that outlives ZoneTerm.
pub fn keep_private() {
    let Ok(open) = std::fs::read_dir("/proc/self/fd") else {
        return;
    };
    let numbers = open.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<c_int>().ok());
    for fd in numbers.filter(|fd| *fd > 2) {
        // SAFETY: This only sets a flag, and fails for a descriptor that is closed by now.
        unsafe { fcntl(fd, F_SETFD, FD_CLOEXEC) };
    }
}

#[test]
fn programs_do_not_inherit_descriptors() {
    use std::os::fd::AsRawFd;
    let file = std::fs::File::open("/dev/null").unwrap();
    let inherited = || {
        let path = format!("/proc/self/fd/{}", file.as_raw_fd());
        let mut test = std::process::Command::new("test");
        test.args(["-e", &path]).status().unwrap().success()
    };
    // Rust opens files with the flag. Clear it, as for a descriptor from another program.
    unsafe { fcntl(file.as_raw_fd(), F_SETFD, 0) };
    assert!(inherited());
    keep_private();
    assert!(!inherited());
}
