use std::io::{self, Read};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Weak, mpsc};
use std::time::{Duration, Instant};

/// A non-interactive WSL query. Only the child created here is stopped on
/// timeout or when the requesting UI task drops its owner.
#[derive(Default)]
pub struct Query {
    owner: Option<Weak<()>>,
}

impl Query {
    pub fn cancellable() -> (Arc<()>, Self) {
        let owner = Arc::new(());
        let query = Self {
            owner: Some(Arc::downgrade(&owner)),
        };
        (owner, query)
    }

    fn check(&self, deadline: Instant) -> io::Result<()> {
        if self.owner.as_ref().is_some_and(|o| o.strong_count() == 0) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(())
    }

    pub fn run(&self, cmd: &mut Command) -> io::Result<Output> {
        self.run_for(cmd, Duration::from_secs(30))
    }

    pub(crate) fn run_for(&self, cmd: &mut Command, timeout: Duration) -> io::Result<Output> {
        let deadline = Instant::now() + timeout;
        self.check(deadline)?;
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // Drain concurrently, including large listings. A descendant might
        // inherit the pipe, so waiting for EOF must obey the same deadline.
        let mut stdout = child.stdout.take().expect("piped stdout");
        let (tx, rx) = mpsc::channel();
        let result = (|| {
            std::thread::Builder::new().spawn(move || {
                let mut bytes = Vec::new();
                let _ = tx.send(stdout.read_to_end(&mut bytes).map(|_| bytes));
            })?;
            let stdout = loop {
                self.check(deadline)?;
                let wait = deadline
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(10));
                match rx.recv_timeout(wait) {
                    Ok(output) => break output?,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(error) => return Err(io::Error::other(error)),
                }
            };
            loop {
                self.check(deadline)?;
                if let Some(status) = child.try_wait()? {
                    return Ok(Output {
                        status,
                        stdout,
                        stderr: Vec::new(),
                    });
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })();
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
}

pub(crate) fn query(cmd: &mut Command) -> Option<Vec<u8>> {
    let output = Query::default().run(cmd).ok()?;
    output.status.success().then_some(output.stdout)
}

/// Share distribution and working directory arguments between background queries and interactive PTYs.
pub fn command(distro: &str, directory: &str) -> Option<std::process::Command> {
    if distro.is_empty() || distro.starts_with('-') || distro.contains(['/', '\\', '\0']) {
        return None;
    }
    let (program, args) = shell(distro, directory);
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd.args(args).arg("--exec");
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

/// The absolute Linux path to start in: `remembered` if that directory still exists,
/// else the user's home. `None` when WSL cannot run the distribution.
pub fn start_directory(distro: &str, remembered: Option<&str>) -> Option<String> {
    let output = query(
        command(distro, "~")?
            .args(["sh", "-c", "cd -- \"$1\" 2>/dev/null; pwd", "sh"])
            .arg(remembered.unwrap_or(".")),
    )?;
    let path = String::from_utf8(output).ok()?;
    let path = path.trim_end_matches('\n');
    path.starts_with('/').then(|| path.to_owned())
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

/// Return the program and separate arguments for an interactive WSL session using a Linux path.
pub fn shell<'a>(distro: &'a str, directory: &'a str) -> (&'static str, [&'a str; 4]) {
    ("wsl.exe", ["--distribution", distro, "--cd", directory])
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

    #[test]
    fn cancelled_query_does_not_spawn() {
        let (owner, query) = super::Query::cancellable();
        drop(owner);
        let result = query.run(&mut std::process::Command::new("invalid-n2n-query"));
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
    }

    #[test]
    #[ignore = "requires WSL"]
    fn query_cancellation_and_nonzero_status_are_distinct() {
        let distro = super::default_distro().unwrap();
        let mut command = super::command(&distro, "~").unwrap();
        let output = super::Query::default()
            .run(command.args(["/bin/sh", "-c", "printf ok; exit 17"]))
            .unwrap();
        assert_eq!(output.status.code(), Some(17));
        assert_eq!(output.stdout, b"ok");

        let (owner, query) = super::Query::cancellable();
        let mut command = super::command(&distro, "~").unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(150));
            drop(owner);
        });
        let result = query.run(command.args(["/usr/bin/sleep", "3"]));
        release.join().unwrap();
        assert_eq!(result.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
        assert!(super::start_directory(&distro, None).is_some());
    }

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
    fn query_times_out_without_stopping_the_distribution() {
        use std::time::{Duration, Instant};
        let distro = super::default_distro().unwrap();
        let mut command = super::command(&distro, "~").unwrap();
        let start = Instant::now();
        let output = super::Query::default().run_for(
            command.args(["/usr/bin/sleep", "3"]),
            Duration::from_millis(250),
        );
        assert_eq!(output.unwrap_err().kind(), std::io::ErrorKind::TimedOut);
        assert!((Duration::from_millis(250)..Duration::from_secs(2)).contains(&start.elapsed()));
        assert!(super::start_directory(&distro, None).is_some());
    }

    #[test]
    #[ignore = "requires WSL"]
    fn start_directory_falls_back_to_home() {
        let distro = super::default_distro().expect("WSL lists a default distribution");
        let home = super::start_directory(&distro, None).expect("home resolves");
        assert!(home.starts_with('/') && home != "/");
        assert_eq!(
            super::start_directory(&distro, Some("/tmp")).as_deref(),
            Some("/tmp")
        );
        assert_eq!(
            super::start_directory(&distro, Some("/nonexistent-n2n-dir")).as_deref(),
            Some(home.as_str())
        );
    }

    #[test]
    #[ignore = "requires WSL"]
    fn reads_default_distribution_from_wsl() {
        let name = super::default_distro().expect("WSL lists a default distribution");
        assert!(!name.is_empty() && !name.contains(char::is_whitespace));
    }

    #[test]
    fn selects_distribution_and_linux_directory() {
        let (program, args) = shell("Ubuntu_26", "/home/user/_projects");
        assert_eq!(program, "wsl.exe");
        assert_eq!(
            args,
            [
                "--distribution",
                "Ubuntu_26",
                "--cd",
                "/home/user/_projects"
            ]
        );
    }

    #[test]
    fn keeps_project_path_as_one_argument() {
        let path = "/home/user/项目 A & B";
        let (_, args) = shell("Debian", path);
        assert_eq!(args, ["--distribution", "Debian", "--cd", path]);
    }
}
