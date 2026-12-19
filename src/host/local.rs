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
