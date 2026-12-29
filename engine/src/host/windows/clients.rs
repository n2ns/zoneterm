//! AI clients in the shells of Windows itself. ZoneTerm installs n2n-server for Windows with links
//! to it that are named after the clients, and puts their folder first on the PATH of its shells.
//! So the client that the user types, or that ZoneTerm starts, runs through `server/src/windows.rs`.
use crate::ai::{Agent, LaunchPolicy, protocol};
use crate::host::Query;
use n2n_protocol::reports::CLIENTS;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read};
use std::os::windows::{fs::OpenOptionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Compressed with gzip.
static BINARY: &[u8] = include_bytes!(env!("N2N_WINDOWS_SERVER"));
const ID: &str = env!("N2N_WINDOWS_SERVER_ID");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The installed n2n-server.
struct Helper {
    program: PathBuf,
    /// The folder with the links.
    bin: PathBuf,
    /// Keeps other versions of ZoneTerm from removing the program.
    _open: File,
}

fn helper() -> io::Result<Arc<Helper>> {
    static HELPER: Mutex<Option<Arc<Helper>>> = Mutex::new(None);
    let mut slot = HELPER.lock().unwrap();
    if let Some(helper) = slot.as_ref().filter(|helper| helper.complete()) {
        return Ok(helper.clone());
    }
    let home = std::env::home_dir().ok_or(io::ErrorKind::NotFound)?;
    let helper = Arc::new(Helper::install(&home.join(".n2n-server"))?);
    *slot = Some(helper.clone());
    Ok(helper)
}

fn links() -> impl Iterator<Item = String> {
    let names = CLIENTS.into_iter().chain(["n2n-event"]);
    names.map(|name| format!("{name}.exe"))
}

impl Helper {
    fn complete(&self) -> bool {
        self.program.is_file() && links().all(|link| self.bin.join(link).is_file())
    }

    fn install(root: &Path) -> io::Result<Self> {
        let folder = root.join(ID);
        let bin = folder.join("bin");
        std::fs::create_dir_all(&bin)?;
        let program = folder.join("n2n-server.exe");
        // Two windows can install at once. A file gets its name only when it is complete.
        let place = |to: &Path, write: &dyn Fn(&Path) -> io::Result<()>| {
            if to.is_file() {
                return Ok(());
            }
            let new = to.with_extension(format!("{}.new", std::process::id()));
            let placed = write(&new).and_then(|()| std::fs::rename(&new, to));
            if placed.is_err() {
                let _ = std::fs::remove_file(&new);
            }
            if to.is_file() { Ok(()) } else { placed }
        };
        place(&program, &|new| {
            let mut bytes = Vec::new();
            flate2::read::GzDecoder::new(BINARY).read_to_end(&mut bytes)?;
            std::fs::write(new, bytes)
        })?;
        for link in links() {
            place(&bin.join(link), &|new| {
                // Not every file system has links.
                std::fs::hard_link(&program, new)
                    .or_else(|_| std::fs::copy(&program, new).map(drop))
            })?;
        }
        const FILE_SHARE_READ: u32 = 1;
        let _open = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&program)?;
        remove_others(root, &folder);
        Ok(Self {
            program,
            bin,
            _open,
        })
    }

    fn command(&self) -> Command {
        let mut command = Command::new(&self.program);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }
}

/// Remove the builds that no ZoneTerm has open. Another one may be about to open its own.
fn remove_others(root: &Path, own: &Path) {
    for folder in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let folder = folder.path();
        let old = folder
            .metadata()
            .and_then(|folder| folder.modified())
            .is_ok_and(|time| {
                time.elapsed()
                    .is_ok_and(|age| age > Duration::from_secs(600))
            });
        if folder != own && old && std::fs::remove_file(folder.join("n2n-server.exe")).is_ok() {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The private directory of one terminal, removed with it.
pub(crate) struct Integration {
    pub token: String,
    dir: PathBuf,
}

impl Drop for Integration {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Integration {
    /// Prepare a shell with the environment `env`, which adds to that of this process.
    pub(crate) fn new(
        env: &mut HashMap<String, String>,
        policy: &LaunchPolicy,
    ) -> io::Result<Self> {
        let helper = helper()?;
        let text = |path: &Path| {
            path.to_str()
                .map(str::to_owned)
                .ok_or(io::ErrorKind::InvalidData)
        };
        let (program, bin) = (text(&helper.program)?, text(&helper.bin)?);
        let token = protocol::token()?;
        let name = protocol::token()?;
        // Only the user can read their temporary folder.
        let dir = std::env::temp_dir().join(format!("n2n-ai.{}", &name[..10]));
        std::fs::create_dir(&dir)?;
        let integration = Self { token, dir };
        integration.write("token", &integration.token)?;
        let auto = Agent::ALL
            .into_iter()
            .filter(|&agent| policy.auto_approves(agent));
        let auto: Vec<_> = auto.map(Agent::command).collect();
        integration.write("auto", &auto.join(" "))?;
        for agent in Agent::ALL {
            if let Some((path, contents)) = agent.adapter().launch.asset
                && !path.ends_with(".sh")
            {
                integration.write(path, &asset(contents, &program))?;
            }
        }
        let path = env.remove("PATH").or_else(|| std::env::var("PATH").ok());
        env.extend(
            [
                ("N2N_DIR", text(&integration.dir)?),
                ("N2N_HELPER", program),
                // The profile can change PATH. The shell then puts this folder first again.
                ("N2N_BIN", bin.clone()),
                // ZoneTerm itself may run below a client.
                ("N2N_GROUP", String::new()),
                ("PATH", format!("{bin};{}", path.unwrap_or_default())),
            ]
            .map(|(key, value)| (key.to_owned(), value)),
        );
        Ok(integration)
    }

    fn write(&self, path: &str, contents: &str) -> io::Result<()> {
        let path = self.dir.join(path);
        std::fs::create_dir_all(path.parent().expect("a file in the directory"))?;
        std::fs::write(path, contents)
    }
}

/// The hooks of Claude name a shell command. Windows may have no such shell, so they start the
/// program itself.
fn asset(contents: &str, program: &str) -> String {
    let program = program.replace('\\', "/");
    contents.replace(
        r#""command": "\"$N2N_DIR/event\" claude""#,
        &format!(r#""command": "{program}", "args": ["event", "claude"]"#),
    )
}

/// The clients that a shell finds after its profile, or `None` if it does not answer.
pub(crate) fn installed() -> Option<Vec<Agent>> {
    let helper = helper().ok()?;
    let mut shell = Command::new(super::powershell());
    shell
        .args(["-NoLogo", "-NonInteractive", "-Command"])
        .arg("& $env:N2N_HELPER clients")
        .env("N2N_HELPER", &helper.program)
        .creation_flags(CREATE_NO_WINDOW);
    let output = Query::default().run(&mut shell).ok()?.stdout;
    found(&String::from_utf8_lossy(&output))
}

fn found(output: &str) -> Option<Vec<Agent>> {
    let has = |line: &str| output.lines().any(|other| other.trim() == line);
    has("n2n-probe-done").then(|| {
        Agent::ALL
            .into_iter()
            .filter(|agent| has(&format!("n2n-cli:{}", agent.command())))
            .collect()
    })
}

/// Whether `client` can resume session `id` in `cwd`.
pub(in crate::host) fn check_session(
    query: &Query,
    client: &str,
    id: &str,
    cwd: &str,
    store_env: &[&str],
) -> io::Result<bool> {
    let mut command = helper()?.command();
    command.args(["check-session", client, id, &super::native(cwd)]);
    command.arg(store_env.join(" "));
    let output = query.run_for(&mut command, Duration::from_secs(6))?;
    match output.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(io::Error::other("the session records could not be read")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_one_complete_copy_and_removes_old_ones() {
        let root = tempfile::tempdir().unwrap();
        let old = |name: &str| {
            let folder = root.path().join(name);
            std::fs::create_dir_all(folder.join("bin")).unwrap();
            std::fs::write(folder.join("n2n-server.exe"), "").unwrap();
            let time = std::time::SystemTime::now() - Duration::from_secs(3600);
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            File::options()
                .write(true)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(&folder)
                .unwrap()
                .set_modified(time)
                .unwrap();
            folder
        };
        let (unused, used) = (old("1"), old("2"));
        let open = File::options()
            .read(true)
            .share_mode(1)
            .open(used.join("n2n-server.exe"))
            .unwrap();
        let helper = Helper::install(root.path()).unwrap();
        assert!(helper.complete());
        assert!(!unused.exists() && used.exists());
        drop(open);
        // A link acts by its name, the program by its first argument.
        let status = |program: &Path, arg: &str| {
            let mut command = Command::new(program);
            let output = command.arg(arg).env("PATH", "").output().unwrap();
            (
                output.status.code(),
                String::from_utf8(output.stdout).unwrap(),
            )
        };
        assert_eq!(status(&helper.program, "unknown").0, Some(2));
        assert!(
            status(&helper.program, "clients")
                .1
                .ends_with("n2n-probe-done\n")
        );
        assert!(Helper::install(root.path()).unwrap().complete());
    }

    #[test]
    fn a_terminal_gets_its_own_directory_until_it_ends() {
        let mut env = HashMap::new();
        let mut policy = LaunchPolicy::default();
        policy.auto_approve[Agent::Pi as usize] = true;
        let integration = Integration::new(&mut env, &policy).unwrap();
        let dir = PathBuf::from(&env["N2N_DIR"]);
        let read = |path: &str| std::fs::read_to_string(dir.join(path)).unwrap();
        assert_eq!(read("token"), integration.token);
        assert_eq!(read("auto"), "pi");
        assert!(env["PATH"].starts_with(&env["N2N_BIN"]));
        let hooks: serde_json::Value =
            serde_json::from_str(&read("claude/hooks/hooks.json")).unwrap();
        for groups in hooks["hooks"].as_object().unwrap().values() {
            for hook in groups.as_array().unwrap() {
                let hook = &hook["hooks"][0];
                assert_eq!(hook["args"], serde_json::json!(["event", "claude"]));
                assert!(Path::new(hook["command"].as_str().unwrap()).is_file());
            }
        }
        assert!(dir.join("pi.ts").is_file() && dir.join("opencode/tui.ts").is_file());
        drop(integration);
        assert!(!dir.exists());
    }

    #[test]
    fn reads_the_clients_below_the_output_of_a_profile() {
        assert_eq!(found("n2n-cli:pi\r\n"), None);
        let output = "Welcome n2n-cli:codex\r\nn2n-cli:pi\r\nn2n-probe-done\r\n";
        assert_eq!(found(output), Some(vec![Agent::Pi]));
        assert!(installed().is_some());
    }
}
