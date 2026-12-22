//! Process details: Linux `/proc` in WSL, and the `proc_info` and `sysctl` system calls on
//! macOS, so no helper process runs on each check.

/// Name, parent, process group, controlling terminal device, its foreground group and state.
#[derive(Debug, PartialEq)]
pub struct Stat {
    pub name: Vec<u8>,
    pub parent: i64,
    pub group: i64,
    pub tty: i64,
    pub active: i64,
    /// Suspended by job control, such as Ctrl+Z.
    pub stopped: bool,
}

#[cfg(target_os = "linux")]
mod system {
    use super::Stat;
    use regex::bytes::Regex;
    use std::sync::LazyLock;

    pub fn args(pid: i64) -> Option<Vec<Vec<u8>>> {
        let line = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        Some(super::split_args(&line))
    }

    pub fn cwd(pid: i64) -> Option<Vec<u8>> {
        use std::os::unix::ffi::OsStringExt;
        let path = std::fs::read_link(format!("/proc/{pid}/cwd")).ok()?;
        let mut name = path.clone().into_os_string().into_vec();
        // The kernel marks a removed directory. Another one may already have its path.
        if name.ends_with(b" (deleted)") && !path.exists() {
            name.truncate(name.len() - b" (deleted)".len());
        }
        Some(name)
    }

    pub fn stat(pid: i64) -> Option<Stat> {
        static STAT: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?-u)^\d+ \((.*)\) (\S) (\d+) (\d+) \d+ (-?\d+) (-?\d+) ").unwrap()
        });
        let line = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
        let line = line.split(|b| *b == b'\n').next()?;
        let found = STAT.captures(line)?;
        let number = |i| std::str::from_utf8(&found[i]).ok()?.parse().ok();
        Some(Stat {
            name: found[1].to_vec(),
            stopped: &found[2] == b"T",
            parent: number(3)?,
            group: number(4)?,
            tty: number(5)?,
            active: number(6)?,
        })
    }

    /// Files with a flock write lease held by the process, as device and inode. Codex can
    /// make /proc/PID/fd unreadable, but its leases stay visible.
    pub fn held_files(pid: i64) -> Vec<(u64, u64)> {
        let Ok(locks) = std::fs::read_to_string("/proc/locks") else {
            return Vec::new();
        };
        let lease = Regex::new(&format!(
            r"^\d+: FLOCK\s+ADVISORY\s+WRITE {pid} ([0-9a-f]+):([0-9a-f]+):(\d+) 0 EOF$"
        ))
        .unwrap();
        locks
            .lines()
            .filter_map(|line| {
                let found = lease.captures(line.as_bytes())?;
                let hex = |i| u64::from_str_radix(std::str::from_utf8(&found[i]).ok()?, 16).ok();
                let (major, minor) = (hex(1)?, hex(2)?);
                let ino = std::str::from_utf8(&found[3]).ok()?.parse().ok()?;
                let dev = ((major & 4095) << 8)
                    | ((major >> 12) << 44)
                    | (minor & 255)
                    | ((minor >> 8) << 20);
                Some((dev, ino))
            })
            .collect()
    }

    pub fn tty_name(path: &[u8]) -> bool {
        path.strip_prefix(b"/dev/pts/")
            .is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit))
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::Stat;
    use std::ffi::{c_int, c_void};

    // <sys/proc_info.h>
    const PROC_PIDLISTFDS: c_int = 1;
    const PROC_PIDTBSDINFO: c_int = 3;
    const PROC_PIDVNODEPATHINFO: c_int = 9;
    const PROC_PIDFDVNODEPATHINFO: c_int = 2;
    const PROX_FDTYPE_VNODE: u32 = 1;

    fn pid_info(pid: i64, flavor: c_int, size: usize) -> Option<Vec<u8>> {
        let mut info = vec![0u8; size];
        // SAFETY: the buffer holds `size` bytes.
        let read = unsafe {
            libc::proc_pidinfo(
                pid as c_int,
                flavor,
                0,
                info.as_mut_ptr().cast::<c_void>(),
                size as c_int,
            )
        };
        (read == size as c_int).then_some(info)
    }

    fn u32_at(info: &[u8], at: usize) -> u32 {
        u32::from_ne_bytes(info[at..at + 4].try_into().unwrap())
    }

    fn until_nul(bytes: &[u8]) -> Vec<u8> {
        bytes.split(|b| *b == 0).next().unwrap_or_default().to_vec()
    }

    pub fn args(pid: i64) -> Option<Vec<Vec<u8>>> {
        // KERN_PROCARGS2 holds argc, the executable path, padding and then argv.
        let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as c_int];
        let mut buffer = vec![0u8; 1 << 20];
        let mut size = buffer.len();
        // SAFETY: `size` is the buffer's length and receives the length written.
        let status = unsafe {
            libc::sysctl(
                name.as_mut_ptr(),
                3,
                buffer.as_mut_ptr().cast::<c_void>(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        if status != 0 || size < 4 {
            return None;
        }
        let buffer = &buffer[..size];
        let argc = i32::from_ne_bytes(buffer[..4].try_into().unwrap()).max(0) as usize;
        let rest = &buffer[4..];
        let path = rest.iter().position(|b| *b == 0).unwrap_or(rest.len());
        let start = rest[path..]
            .iter()
            .position(|b| *b != 0)
            .map_or(rest.len(), |i| path + i);
        Some(
            rest[start..]
                .split(|b| *b == 0)
                .take(argc)
                .map(<[u8]>::to_vec)
                .collect(),
        )
    }

    pub fn cwd(pid: i64) -> Option<Vec<u8>> {
        // The current directory follows its 152-byte vnode_info.
        let info = pid_info(pid, PROC_PIDVNODEPATHINFO, 2352)?;
        Some(until_nul(&info[152..152 + 1024]))
    }

    pub fn stat(pid: i64) -> Option<Stat> {
        // struct proc_bsdinfo
        let info = pid_info(pid, PROC_PIDTBSDINFO, 136)?;
        Some(Stat {
            name: until_nul(&info[48..64]),
            parent: u32_at(&info, 16).into(),
            group: u32_at(&info, 100).into(),
            tty: u32_at(&info, 108).into(),
            active: (u32_at(&info, 112) as i32).into(),
            // SSTOP in <sys/proc.h>
            stopped: u32_at(&info, 4) == 4,
        })
    }

    /// Files the process has open, as device and inode. macOS has no list of flock owners,
    /// so this is weaker than the Linux lease check: an open file need not be locked.
    pub fn held_files(pid: i64) -> Vec<(u64, u64)> {
        let mut list = vec![0u8; 65536];
        // SAFETY: the buffer holds its length in bytes.
        let size = unsafe {
            libc::proc_pidinfo(
                pid as c_int,
                PROC_PIDLISTFDS,
                0,
                list.as_mut_ptr().cast::<c_void>(),
                list.len() as c_int,
            )
        };
        if size <= 0 {
            return Vec::new();
        }
        let mut owned = Vec::new();
        for entry in list[..size as usize].as_chunks::<8>().0 {
            let fd = i32::from_ne_bytes(entry[..4].try_into().unwrap());
            if u32_at(entry, 4) != PROX_FDTYPE_VNODE {
                continue;
            }
            // vinfo_stat follows the 24-byte proc_fileinfo.
            let mut info = vec![0u8; 1200];
            // SAFETY: the buffer holds its length in bytes.
            let read = unsafe {
                libc::proc_pidfdinfo(
                    pid as c_int,
                    fd,
                    PROC_PIDFDVNODEPATHINFO,
                    info.as_mut_ptr().cast::<c_void>(),
                    info.len() as c_int,
                )
            };
            if read != info.len() as c_int {
                continue;
            }
            let dev = u32_at(&info, 24).into();
            let ino = u64::from_ne_bytes(info[32..40].try_into().unwrap());
            owned.push((dev, ino));
        }
        owned
    }

    pub fn tty_name(path: &[u8]) -> bool {
        path.strip_prefix(b"/dev/ttys")
            .is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit))
    }
}

#[cfg(unix)]
pub use system::{args, cwd, held_files, stat, tty_name};

/// NUL-separated arguments, without the empty fields at the end, like Perl's `split`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn split_args(line: &[u8]) -> Vec<Vec<u8>> {
    let mut args: Vec<Vec<u8>> = line.split(|b| *b == 0).map(<[u8]>::to_vec).collect();
    while args.last().is_some_and(Vec::is_empty) {
        args.pop();
    }
    args
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn reads_this_process() {
        let pid = std::process::id() as i64;
        let own = stat(pid).unwrap();
        // SAFETY: no arguments.
        assert_eq!(own.parent, unsafe { libc::getppid() } as i64);
        assert_eq!(own.group, unsafe { libc::getpgrp() } as i64);
        let args = args(pid).unwrap();
        assert!(
            args[0].ends_with(
                std::env::args()
                    .next()
                    .unwrap()
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .as_bytes()
            )
        );
        assert_eq!(
            cwd(pid).unwrap(),
            std::env::current_dir()
                .unwrap()
                .as_os_str()
                .as_encoded_bytes()
        );
    }

    #[test]
    fn cwd_names_a_replaced_directory_by_its_path() {
        use std::os::unix::ffi::OsStrExt;
        let root = std::env::temp_dir().join(format!("n2n-cwd-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        for (name, replaced) in [("replaced", true), ("kept (deleted)", false)] {
            let dir = root.join(name);
            std::fs::create_dir(&dir).unwrap();
            let mut child = std::process::Command::new("/bin/sleep")
                .arg("5")
                .current_dir(&dir)
                .spawn()
                .unwrap();
            if replaced {
                std::fs::remove_dir(&dir).unwrap();
                std::fs::create_dir(&dir).unwrap();
            }
            let found = cwd(child.id() as i64);
            child.kill().unwrap();
            child.wait().unwrap();
            assert_eq!(found.unwrap(), dir.as_os_str().as_bytes());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn held_files_include_a_flock() {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::MetadataExt;
        let path = std::env::temp_dir().join(format!("n2n-flock-{}", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        // SAFETY: a valid descriptor.
        assert_eq!(unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) }, 0);
        let info = file.metadata().unwrap();
        let held = held_files(std::process::id() as i64);
        std::fs::remove_file(&path).unwrap();
        assert!(held.contains(&(info.dev(), info.ino())), "{held:?}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn names_need_not_be_utf8() {
        use std::os::unix::ffi::OsStrExt;
        // The kernel cuts a name at 15 bytes, which may split a character.
        let name = std::ffi::OsStr::from_bytes("a我的克劳德代码".as_bytes());
        let link = std::env::temp_dir()
            .join(format!("n2n-{}", std::process::id()))
            .join(name);
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("/bin/sleep", &link).unwrap();
        let mut child = std::process::Command::new(&link).arg("5").spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(200));
        let found = stat(child.id() as i64);
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_dir_all(link.parent().unwrap()).unwrap();
        assert_eq!(found.unwrap().name, &"a我的克劳德代码".as_bytes()[..15]);
    }

    #[test]
    fn perl_split_drops_trailing_empty_fields() {
        assert_eq!(
            split_args(b"node\0cli.js\0\0"),
            [b"node".to_vec(), b"cli.js".to_vec()]
        );
        assert!(split_args(b"").is_empty());
    }
}
