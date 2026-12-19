//! Process checks through Linux `/proc`.
use std::fs;

/// The fields of `/proc/<pid>/stat` after the command name, from the state onwards.
fn stat(pid: u32) -> Option<Vec<String>> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (_, fields) = stat.rsplit_once(") ")?;
    Some(fields.split_whitespace().map(str::to_owned).collect())
}

fn field(stat: &[String], index: usize) -> Option<u32> {
    stat.get(index)?.parse().ok()
}

/// Whether the N2N launcher `shell` of `client` has the client as its idle foreground
/// process. Fail closed even for tool servers: a live subprocess may own a task.
pub fn alone(shell: u32, client: &str) -> bool {
    (|| {
        // Only an N2N launcher can own a hibernation candidate.
        let args = fs::read(format!("/proc/{shell}/cmdline")).ok()?;
        let args: Vec<&[u8]> = args.split(|b| *b == 0).collect();
        let i = args.iter().position(|a| *a == b"n2n-terminal")?;
        let mode = *args.get(i + 1)?;
        if !matches!(mode, b"--agent" | b"--restore-agent")
            || *args.get(i + 2)? != client.as_bytes()
        {
            return Some(false);
        }
        let root = stat(shell)?;
        let (tty, pid) = (field(&root, 4)?, field(&root, 5)?);
        if tty == 0 || pid <= 1 || shell == pid {
            return Some(false);
        }
        let foreground = stat(pid)?;
        if foreground.get(4..6)? != root.get(4..6)? || field(&foreground, 2)? != pid {
            return Some(false);
        }
        if fs::read_to_string(format!("/proc/{pid}/comm")).ok()?.trim() != client {
            return Some(false);
        }
        let parent = field(&foreground, 1)?;
        if parent != shell && field(&stat(parent)?, 1)? != shell {
            return Some(false);
        }
        let mut tasks = fs::read_dir(format!("/proc/{pid}/task")).ok()?.peekable();
        tasks.peek()?;
        for task in tasks {
            let children = fs::read(task.ok()?.path().join("children")).ok()?;
            if !children.trim_ascii().is_empty() {
                return Some(false);
            }
        }
        Some(stat(shell)?.get(5)? == &pid.to_string())
    })()
    .unwrap_or(false)
}
