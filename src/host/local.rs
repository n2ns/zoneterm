//! Shells on this machine. The only host is the local one.
use super::Shell;
use std::io;
use std::path::PathBuf;
use std::process::Command;

/// Perl subroutines that read process details on macOS.
pub(crate) const PROCESS_INFO: &str = include_str!("../integration/proc_darwin.pl");

// Like GNU timeout: run the command in a new process group and kill the whole group at
// the deadline, so a descendant cannot hold the output pipe open. Keep the exit status.
const TIME_LIMIT: &str = r#"
my $seconds = shift;
setpgrp;
my $pid = fork // exit 125;
exec @ARGV or exit 127 unless $pid;
$SIG{ALRM} = sub { kill KILL => -$$ };
alarm $seconds;
waitpid $pid, 0;
exit($? & 127 ? 128 + ($? & 127) : $? >> 8);
"#;

/// Bound a command with GNU `timeout` arguments, whose duration comes last. macOS has no
/// `timeout`.
pub(crate) fn time_limit<'a>(command: &'a mut Command, limit: &[&str]) -> &'a mut Command {
    let seconds = limit.last().copied().unwrap_or("0");
    command.args(["/usr/bin/perl", "-e", TIME_LIMIT, seconds])
}

/// Print the regular file at `path` if it has at most `limit` bytes. Exit with 42 for
/// anything else and with 43 for a larger file.
pub fn read_file<'a>(command: &'a mut Command, path: &str, limit: usize) -> &'a mut Command {
    // macOS has no O_PATH. Check the path first so a device or FIFO is never opened on
    // purpose, then open without blocking and check the opened file again.
    const READ: &str = r#"
import os, stat, sys
if not stat.S_ISREG(os.stat(sys.argv[1]).st_mode):
    sys.exit(42)
fd = os.open(sys.argv[1], os.O_RDONLY | os.O_NONBLOCK | os.O_NOCTTY)
info = os.fstat(fd)
if not stat.S_ISREG(info.st_mode):
    sys.exit(42)
limit = int(sys.argv[2])
if info.st_size > limit:
    sys.exit(43)
with os.fdopen(fd, 'rb') as f:
    data = f.read(limit + 1)
    if len(data) > limit:
        sys.exit(43)
    sys.stdout.buffer.write(data)
"#;
    command
        .args(["/usr/bin/python3", "-IS", "-c", READ, path])
        .arg(limit.to_string())
}

// The BSD find has no -printf. -d follows a link, like -xtype d in GNU find.
const LIST_DIRECTORY: &str = r#"
my ($directory, $files) = @ARGV;
opendir my $handle, $directory or exit 1;
for (readdir $handle) {
    next if $_ eq "." || $_ eq "..";
    my $folder = -d "$directory$_";
    print(($folder ? "d" : "f") . "$_\0") if $folder || $files;
}
"#;

/// List `directory`, which ends in a slash, as NUL-terminated records: `d` and the name for
/// a folder or a link to one, and `f` and the name for anything else when `include_files`.
pub(crate) fn list_directory<'a>(
    command: &'a mut Command,
    directory: &str,
    include_files: bool,
) -> &'a mut Command {
    command
        .args(["/usr/bin/perl", "-e", LIST_DIRECTORY, directory])
        .arg(if include_files { "1" } else { "" })
}

/// The name of the local host in saved settings, history and layouts.
pub const LOCAL: &str = "macOS";

pub fn default_host() -> Option<String> {
    Some(LOCAL.to_owned())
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
pub fn command(host: &str, path: &str) -> Option<std::process::Command> {
    if host != LOCAL {
        return None;
    }
    let mut cmd = std::process::Command::new("/usr/bin/env");
    cmd.current_dir(directory(path)?);
    Some(cmd)
}

pub fn shell(_host: &str, path: &str) -> Shell {
    Shell {
        program: "/usr/bin/env",
        args: Vec::new(),
        directory: directory(path),
    }
}

/// A Unix PTY passes arguments to the child unchanged, well within the system limit.
pub(crate) fn check_command_size(_program: &str, _args: &[String]) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{LOCAL, command, shell};

    #[test]
    fn runs_the_appended_command_in_the_requested_directory() {
        let output = command(LOCAL, "/usr")
            .unwrap()
            .args(["/bin/sh", "-c", "pwd"])
            .output()
            .unwrap();
        assert_eq!(output.stdout, b"/usr\n");
        assert!(command("Ubuntu_26", "/tmp").is_none());
        assert!(command(LOCAL, "relative").is_none());
    }

    #[test]
    fn starts_in_home_for_a_tilde() {
        let shell = shell(LOCAL, "~");
        assert_eq!(shell.directory, std::env::home_dir());
        assert!(shell.args.is_empty());
    }
}
