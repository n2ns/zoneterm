//! Shells on this machine. The only host is the local one.
use super::{FileRead, Host, Shell};
use std::io;
use std::path::PathBuf;
use std::process::Command;

/// Bound a command with GNU `timeout` arguments, whose duration comes last. macOS has no
/// `timeout` and some Linux systems lack the GNU one, so n2n-server runs the command in a new process group and kills the group at
/// the deadline.
pub(crate) fn time_limit<'a>(command: &'a mut Command, limit: &[&str]) -> &'a mut Command {
    let seconds = limit.last().copied().unwrap_or("0");
    helper(command).args(["time-limit", seconds])
}

/// Install n2n-server, and append the command line of its helper commands to a command that
/// runs its arguments. The shell expands `$HOME` in the installed path.
fn helper(command: &mut Command) -> &mut Command {
    super::start_helper(&Host::Local);
    let script = format!(r#"exec {} "$@""#, super::helper_path());
    command.args(["/bin/sh", "-c", &script, "sh"])
}

/// Read the regular file at `path` if it has at most `limit` bytes. The file is on this
/// machine, so no process is needed.
pub fn read_file(path: &str, limit: usize) -> FileRead {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    // From <fcntl.h>.
    #[cfg(target_os = "macos")]
    const FLAGS: i32 = 0x0004 | 0x0002_0000; // O_NONBLOCK | O_NOCTTY
    #[cfg(target_os = "linux")]
    const FLAGS: i32 = 0o4000 | 0o400; // O_NONBLOCK | O_NOCTTY
    let regular = |metadata: io::Result<std::fs::Metadata>| metadata.map(|m| m.is_file());
    // macOS has no O_PATH. Check the path first so a device or FIFO is never opened on
    // purpose, then open without blocking and check the opened file again.
    match regular(std::fs::metadata(path)) {
        Ok(true) => {}
        Ok(false) => return FileRead::NotFile,
        Err(_) => return FileRead::Unavailable,
    }
    let Ok(file) = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(FLAGS)
        .open(path)
    else {
        return FileRead::Unavailable;
    };
    match file.metadata() {
        Ok(m) if !m.is_file() => return FileRead::NotFile,
        Ok(m) if m.len() > limit as u64 => return FileRead::TooLarge,
        Ok(_) => {}
        Err(_) => return FileRead::Unavailable,
    }
    let mut data = Vec::new();
    match file.take(limit as u64 + 1).read_to_end(&mut data) {
        Ok(_) if data.len() > limit => FileRead::TooLarge,
        Ok(_) => FileRead::Data(data),
        Err(_) => FileRead::Unavailable,
    }
}

/// Append a command that writes the records that `directory_records` describes.
pub(crate) fn list_directory<'a>(
    command: &'a mut Command,
    directory: &str,
    include_files: bool,
) -> &'a mut Command {
    // The BSD and BusyBox find have no -printf.
    helper(command)
        .args(["list-directory", directory])
        .arg(if include_files { "1" } else { "" })
}

pub fn default_host() -> Option<Host> {
    Some(Host::Local)
}

/// `~` names the home directory. Any other directory must be absolute.
fn directory(path: &str) -> Option<PathBuf> {
    if path == "~" {
        std::env::home_dir()
    } else {
        path.starts_with('/').then(|| PathBuf::from(path))
    }
}

/// Start in `path` and run the appended command without a shell.
pub fn command(path: &str) -> Option<std::process::Command> {
    let mut cmd = std::process::Command::new("/usr/bin/env");
    cmd.current_dir(directory(path)?);
    Some(cmd)
}

pub fn shell(path: &str) -> Shell {
    Shell {
        program: "/usr/bin/env",
        args: Vec::new(),
        directory: directory(path),
        env: Vec::new(),
    }
}

/// A Unix PTY passes arguments to the child unchanged, well within the system limit.
pub(crate) fn check_command_size(_program: &str, _args: &[String]) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{command, shell};
    use crate::host::{self, Host};

    #[test]
    fn runs_the_appended_command_in_the_requested_directory() {
        let output = command("/usr")
            .unwrap()
            .args(["/bin/sh", "-c", "pwd"])
            .output()
            .unwrap();
        assert_eq!(output.stdout, b"/usr\n");
        assert!(host::command(&Host::Wsl("Ubuntu_26".into()), "/tmp").is_none());
        assert!(command("relative").is_none());
    }

    #[test]
    fn starts_in_home_for_a_tilde() {
        let shell = shell("~");
        assert_eq!(shell.directory, std::env::home_dir());
        assert!(shell.args.is_empty());
    }
}
