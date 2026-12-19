use super::{FileRead, Query, Shell, query};
use std::io;
use std::process::Command;

/// Perl subroutines that read process details inside the distribution.
pub(crate) const PROCESS_INFO: &str = include_str!("../integration/proc_linux.pl");

/// Read the regular file at `path` in the distribution if it has at most `limit` bytes.
pub fn read_file(query: &Query, host: &str, path: &str, limit: usize) -> FileRead {
    // O_PATH pins the target without opening a device or waiting on a FIFO.
    // Read the checked inode, even if a symlink changes between stat and open.
    const READ: &str = r#"
import os, stat, sys
fd = os.open(sys.argv[1], os.O_PATH)
info = os.fstat(fd)
if not stat.S_ISREG(info.st_mode):
    sys.exit(42)
limit = int(sys.argv[2])
if info.st_size > limit:
    sys.exit(43)
with open(f'/proc/self/fd/{fd}', 'rb') as f:
    data = f.read(limit + 1)
    if len(data) > limit:
        sys.exit(43)
    sys.stdout.buffer.write(data)
"#;
    let Some(mut command) = self::command(host, "/") else {
        return FileRead::Unavailable;
    };
    command
        .args(["/usr/bin/python3", "-IS", "-c", READ, path])
        .arg(limit.to_string());
    match query
        .run(&mut command)
        .map(|output| (output.status.code(), output.stdout))
    {
        Ok((Some(0), data)) => FileRead::Data(data),
        Ok((Some(42), _)) => FileRead::NotFile,
        Ok((Some(43), _)) => FileRead::TooLarge,
        _ => FileRead::Unavailable,
    }
}

/// List `directory`, which ends in a slash, as NUL-terminated records: `d` and the name for
/// a folder or a link to one, and `f` and the name for anything else when `include_files`.
pub(crate) fn list_directory<'a>(
    command: &'a mut Command,
    directory: &str,
    include_files: bool,
) -> &'a mut Command {
    // A trailing slash requires a directory. With -xtype d, find includes symlinks to
    // directories without following them recursively.
    command
        .arg("/usr/bin/find")
        .arg(directory)
        .args(["-mindepth", "1", "-maxdepth", "1"])
        .args(["-xtype", "d", "-printf", r"d%f\0"]);
    if include_files {
        command.args(["-o", "-printf", r"f%f\0"]);
    }
    command
}

/// Bound a command inside WSL with GNU `timeout` arguments. Stopping wsl.exe would leave
/// the Linux process running.
pub(crate) fn time_limit<'a>(command: &'a mut Command, limit: &[&str]) -> &'a mut Command {
    command.arg("/usr/bin/timeout").args(limit)
}

/// Share distribution and working directory arguments between background queries and interactive PTYs.
pub fn command(distro: &str, directory: &str) -> Option<std::process::Command> {
    if distro.is_empty() || distro.starts_with('-') || distro.contains(['/', '\\', '\0']) {
        return None;
    }
    let shell = shell(distro, directory);
    let mut cmd = std::process::Command::new(shell.program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.args(shell.args);
    Some(cmd)
}

/// The distribution `wsl.exe` uses when none is named, or `None` when WSL lists none.
pub fn default_distro() -> Option<String> {
    let mut cmd = std::process::Command::new("wsl.exe");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = query(cmd.env("WSL_UTF8", "1").args(["--list", "--verbose"]))?;
    parse_default(&output)
}

/// Find the row marked `*` in `wsl.exe --list --verbose` output, which is UTF-16LE
/// unless `WSL_UTF8=1` makes it UTF-8.
fn parse_default(stdout: &[u8]) -> Option<String> {
    // A UTF-16 list always contains ASCII separators. Localized columns and
    // distribution names can have nonzero high bytes anywhere in the list.
    let text = if stdout.starts_with(&[0xff, 0xfe]) || stdout.contains(&0) {
        if !stdout.len().is_multiple_of(2) {
            return None;
        }
        let units: Vec<u16> = stdout
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        String::from_utf16(&units).ok()?
    } else {
        std::str::from_utf8(stdout).ok()?.to_owned()
    };
    text.lines()
        .find_map(|line| line.trim_start_matches('\u{feff}').trim().strip_prefix('*'))
        .and_then(|rest| rest.split_whitespace().next())
        .filter(|name| !name.contains('\0'))
        .map(str::to_owned)
}

/// Start in `directory`, a Linux path, and run the appended command without a shell.
pub fn shell(distro: &str, directory: &str) -> Shell {
    Shell {
        program: "wsl.exe",
        args: ["--distribution", distro, "--cd", directory, "--exec"]
            .map(str::to_owned)
            .into(),
        directory: None,
    }
}

/// Upper bound for ConPTY quoting, counting UTF-16 units, spaces and the final NUL.
/// A backslash or double quote may require one additional escape character.
pub(crate) fn check_command_size(program: &str, args: &[String]) -> io::Result<()> {
    let units = program.encode_utf16().count()
        + 1
        + args
            .iter()
            .map(|arg| {
                3 + arg.encode_utf16().count()
                    + arg.bytes().filter(|b| matches!(b, b'\\' | b'"')).count()
            })
            .sum::<usize>();
    if units > 32_767 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            tr!("WSL 启动命令过长", "WSL command line is too long"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{parse_default, shell};

    const LIST: &str = "  NAME         STATE           VERSION\r\n  Debian       Stopped         2\r\n* Ubuntu_26    Running         2\r\n";

    #[test]
    fn localized_distribution_lists_with_and_without_bom() {
        for bom in ["", "\u{feff}"] {
            for name in ["Ubuntu_26", "开发环境"] {
                let list =
                    format!("{bom}  名称 状态 版本\r\n  测试 已停止 2\r\n* {name} 运行中 2\r\n");
                let utf16: Vec<_> = list.encode_utf16().flat_map(u16::to_le_bytes).collect();
                for data in [list.as_bytes(), &utf16] {
                    assert_eq!(parse_default(data).as_deref(), Some(name));
                }
            }
        }
    }

    #[test]
    fn finds_default_distribution_in_utf16_and_utf8_lists() {
        let utf16: Vec<u8> = LIST.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(parse_default(&utf16).as_deref(), Some("Ubuntu_26"));
        assert_eq!(parse_default(LIST.as_bytes()).as_deref(), Some("Ubuntu_26"));
        assert_eq!(parse_default(b"  NAME  STATE  VERSION\r\n"), None);
        assert_eq!(parse_default(b""), None);
    }

    #[test]
    #[ignore = "requires WSL"]
    fn reads_default_distribution_from_wsl() {
        let name = super::default_distro().expect("WSL lists a default distribution");
        assert!(!name.is_empty() && !name.contains(char::is_whitespace));
    }

    #[test]
    fn selects_distribution_and_linux_directory() {
        let shell = shell("Ubuntu_26", "/home/user/_projects");
        assert_eq!(shell.program, "wsl.exe");
        assert_eq!(
            shell.args,
            [
                "--distribution",
                "Ubuntu_26",
                "--cd",
                "/home/user/_projects",
                "--exec"
            ]
        );
    }

    #[test]
    fn keeps_project_path_as_one_argument() {
        let path = "/home/user/项目 A & B";
        let shell = shell("Debian", path);
        assert_eq!(
            shell.args,
            ["--distribution", "Debian", "--cd", path, "--exec"]
        );
    }
}
