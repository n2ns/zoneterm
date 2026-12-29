//! AI clients in PowerShell and the Command Prompt. A script stands in for the client.
use super::*;
use crate::host::windows::{Start, shell};
use std::time::Instant;

const ID: &str = "01234567-89ab-cdef-0123-456789abcdef";

/// The client shows its arguments, reports a finished turn like Claude and waits for Enter.
const CLIENT: &str = r#"@echo off
echo arguments: %*
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0hook.ps1"
set /p line=ready
exit /b 3
"#;
/// Claude can hide the console of its hooks, which then have one of their own.
const HOOK: &str = r#"$start = New-Object Diagnostics.ProcessStartInfo $env:N2N_HELPER, 'event claude'
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardInput = $true
$hook = [Diagnostics.Process]::Start($start)
$data = [Text.Encoding]::ASCII.GetBytes('{"hook_event_name":"Stop","session_id":"@ID@"}')
$hook.StandardInput.BaseStream.Write($data, 0, $data.Length)
$hook.StandardInput.Close()
$hook.WaitForExit()
"#;

/// Windows keeps a folder while a shell is in it, and the shell of a closed session ends a little
/// later.
struct Folder(tempfile::TempDir);

impl Drop for Folder {
    fn drop(&mut self) {
        let end = Instant::now() + Duration::from_secs(10);
        while self.0.path().exists() && Instant::now() < end {
            if std::fs::remove_dir_all(self.0.path()).is_err() {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}

struct Terminal {
    session: Session,
    _wake: async_channel::Receiver<()>,
    // Dropped after the session.
    _folder: Folder,
}

impl Terminal {
    fn new(start: Start) -> Self {
        let folder = tempfile::tempdir().unwrap();
        // Not where the shell starts, because the Command Prompt looks there before PATH.
        let bin = folder.path().join("client");
        std::fs::create_dir(&bin).unwrap();
        std::fs::write(bin.join("claude.cmd"), CLIENT).unwrap();
        std::fs::write(bin.join("hook.ps1"), HOOK.replace("@ID@", ID)).unwrap();
        let size = WindowSize {
            num_cols: 200,
            num_lines: 30,
            cell_width: 8,
            cell_height: 16,
        };
        let bin = bin.to_str().unwrap().to_owned();
        let directory = folder.path().to_str().unwrap();
        let directory = crate::host::windows::from_native(directory).unwrap();
        let shell = move || {
            let mut shell = shell(&directory, start);
            let path = format!("{bin};{}", std::env::var("PATH").unwrap());
            shell.env.push(("PATH".into(), path));
            shell
        };
        let policy = LaunchPolicy {
            auto_approve: [true; Agent::ALL.len()],
            ..Default::default()
        };
        let (session, wake) = Session::start(shell, size, policy, Some(Host::Windows)).unwrap();
        Self {
            session,
            _wake: wake,
            _folder: Folder(folder),
        }
    }

    fn screen(&self) -> String {
        let term = self.session.term.lock();
        term.grid().display_iter().map(|cell| cell.c).collect()
    }

    fn until(&self, what: &str, check: impl Fn(&State) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            {
                let state = self.session.proxy.state.lock();
                if check(&state) {
                    return;
                }
                assert!(
                    Instant::now() < end,
                    "{what}: agent={:?} id={:?} status={:?} exited={} screen={}",
                    state.activity.agent(),
                    state.activity.session_id(),
                    state.activity.current(),
                    state.update.command_exited,
                    self.screen().trim_end()
                );
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The client runs, and its hook has reported a session.
    fn until_done(&self) {
        self.until("finished turn", |state| {
            state.activity.agent() == Some(Agent::Claude)
                && state
                    .activity
                    .signed_id()
                    .is_some_and(|id| id.as_str() == ID)
                && state.activity.current() == Status::Done
        });
        self.until("ready", |_| self.screen().contains("ready"));
        let screen = self.screen();
        assert!(screen.contains("--plugin-dir"), "{screen}");
        assert!(
            screen.contains("--dangerously-skip-permissions"),
            "{screen}"
        );
    }
}

#[test]
fn a_client_typed_in_a_windows_shell_reports_its_session() {
    for (name, start) in [
        ("PowerShell", Start::PowerShell),
        ("Command Prompt", Start::CommandPrompt),
    ] {
        eprintln!("{name}");
        let terminal = Terminal::new(start);
        terminal.session.input(b"claude\r".to_vec());
        terminal.until_done();
        terminal.session.input(b"\r".to_vec());
        terminal.until("exit", |state| state.activity.agent().is_none());
        let state = terminal.session.proxy.state.lock();
        let ended = state.update.ended.clone().unwrap();
        assert_eq!(ended.agent, Agent::Claude);
        assert_eq!(ended.thread.as_ref().unwrap().as_str(), ID);
        // The user started it, so the shell goes on.
        assert!(!state.update.command_exited && !state.update.exited);
    }
}

#[test]
fn zoneterm_resumes_a_client_in_powershell() {
    let id = SessionId::parse(Agent::Claude, ID).unwrap();
    for overlay in [false, true] {
        let args = Launch::Restore(Agent::Claude, id.clone())
            .windows_arguments()
            .unwrap();
        let terminal = Terminal::new(Start::Client { args, overlay });
        terminal.until_done();
        assert!(terminal.screen().contains(&format!("--resume {ID}")));
        terminal.session.input(b"\r".to_vec());
        terminal.until("exit", |state| state.update.command_exited);
        if overlay {
            terminal.until("end of the overlay", |state| state.update.exited);
        } else {
            terminal
                .session
                .input(b"echo ('shell ' + 6 * 7)\r".to_vec());
            terminal.until("shell", |_| terminal.screen().contains("shell 42"));
        }
    }
}
