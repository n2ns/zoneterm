//! Shells on this machine. The only host is the local one.
use super::{FileRead, Query, Shell};
use std::io;
use std::path::PathBuf;
use std::process::Command;

/// Bound a command with GNU `timeout` arguments, whose duration comes last. macOS has no
/// `timeout`, so N2N runs the command in a new process group and kills the group at the
/// deadline.
pub(crate) fn time_limit<'a>(command: &'a mut Command, limit: &[&str]) -> &'a mut Command {
    let seconds = limit.last().copied().unwrap_or("0");
    helper(command).args(["time-limit", seconds])
}

/// Append N2N's helper command line to a command that runs its arguments. `env` would take
/// a path with `=` for a variable, so the shell runs it.
fn helper(command: &mut Command) -> &mut Command {
    command
        .args(["/bin/sh", "-c", r#"exec "$0" "$@""#])
        .arg(std::env::current_exe().unwrap_or_default())
        .arg("--n2n-helper")
}

/// N2N itself, quoted for double quotes in a launch shell.
pub(crate) fn helper_path() -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    let mut path = String::from('"');
    for c in exe.to_string_lossy().chars() {
        if matches!(c, '"' | '$' | '`' | '\\') {
            path.push('\\');
        }
        path.push(c);
    }
    path + "\""
}

/// The shell command that runs the helper commands, such as `opencode-config`: N2N itself.
pub(crate) fn helper_command() -> String {
    helper_path() + " --n2n-helper"
}

/// In tests, N2N itself is the test harness. Run helper commands before the harness reads
/// its arguments, as `main` does.
#[cfg(test)]
#[used]
#[unsafe(link_section = "__DATA,__mod_init_func")]
static TEST_HELPER: extern "C" fn() = {
    extern "C" fn run() {
        if let [_, flag, args @ ..] = &std::env::args().collect::<Vec<_>>()[..]
            && flag == "--n2n-helper"
        {
            std::process::exit(n2n_server::helper(args));
        }
    }
    run
};

/// N2N runs the helper commands itself.
pub(crate) fn start_helper(_host: &str) {}

/// Whether `client` can resume session `id` in `cwd`. The records are on this machine, so N2N
/// checks them itself. Hibernation, which needs a `launcher`, is not available: there is no
/// `/proc` to find its idle foreground process.
pub fn check_session(
    _query: &Query,
    _host: &str,
    client: &str,
    id: &str,
    cwd: &str,
    store_env: &[&str],
    launcher: Option<u32>,
) -> bool {
    // Compare with the resolved directory, as the client records it.
    let Ok(cwd) = std::fs::canonicalize(cwd) else {
        return false;
    };
    let (Some(cwd), Some(home)) = (cwd.to_str(), std::env::var_os("HOME")) else {
        return false;
    };
    launcher.is_none()
        && cwd.starts_with('/')
        && std::path::Path::new(cwd).is_dir()
        && n2n_server::session::saved(
            home.as_ref(),
            client,
            id,
            cwd,
            false,
            &store_env.join(" "),
            |key| std::env::var_os(key),
        )
}

/// Read the regular file at `path` if it has at most `limit` bytes. The file is on this
/// machine, so no process is needed.
pub fn read_file(_query: &Query, _host: &str, path: &str, limit: usize) -> FileRead {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    // <fcntl.h> on macOS.
    const O_NONBLOCK: i32 = 0x0004;
    const O_NOCTTY: i32 = 0x0002_0000;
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
        .custom_flags(O_NONBLOCK | O_NOCTTY)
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

/// List `directory`, which ends in a slash, as NUL-terminated records: `d` and the name for
/// a folder or a link to one, and `f` and the name for anything else when `include_files`.
pub(crate) fn list_directory<'a>(
    command: &'a mut Command,
    directory: &str,
    include_files: bool,
) -> &'a mut Command {
    // The BSD find has no -printf.
    helper(command)
        .args(["list-directory", directory])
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
