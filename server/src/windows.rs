//! n2n-server in the terminals of Windows itself. ZoneTerm puts links to this program on PATH that
//! are named after the clients, so typing `claude` runs `wrap`, in PowerShell and in the Command
//! Prompt. It starts the user's own client with ZoneTerm's options and reports it while it runs.
mod console;
mod process;

use crate::client::{Context, Plan, Shim, find, shim};
use crate::{event, session};
use n2n_protocol::reports::{CLIENTS, osc, sign};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// The private directory of the terminal.
const DIR: &str = "N2N_DIR";
/// The wrapper of the running client, which stands for the process group in reports. ZoneTerm
/// starts shells with an empty value, because it can itself run below a client.
const GROUP: &str = "N2N_GROUP";
/// The folder that ZoneTerm starts a client in.
const LAUNCH_DIR: &str = "N2N_LAUNCH_DIR";

pub fn main() -> i32 {
    let args: Option<Vec<String>> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.into_string().ok())
        .collect();
    let Some(args) = args else {
        eprintln!("ZoneTerm: an argument is not valid Unicode");
        return 2;
    };
    let name = std::env::args_os()
        .next()
        .and_then(|name| Some(Path::new(&name).file_stem()?.to_str()?.to_lowercase()))
        .unwrap_or_default();
    if CLIENTS.contains(&name.as_str()) {
        return wrap(&name, &args);
    }
    if name == "n2n-event" {
        return event::run(&args);
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["event", ..] => event::run(&args[1..]),
        ["clients"] => {
            clients();
            0
        }
        ["check-session", client, id, cwd, stores] => {
            i32::from(!check_session(client, id, cwd, stores))
        }
        ["launch", client, ..] => launch(client, &args[2..], None),
        ["restore", stores, client, ..] => launch(client, &args[3..], Some(stores)),
        _ => 2,
    }
}

fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

fn installed(client: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    find(client, std::env::split_paths(&path), &home())
}

/// Print the clients in a form that the output of a profile cannot be mistaken for.
fn clients() {
    for client in CLIENTS {
        if installed(client).is_some() {
            println!("n2n-cli:{client}");
        }
    }
    println!("n2n-probe-done");
}

fn check_session(client: &str, id: &str, cwd: &str, stores: &str) -> bool {
    Path::new(cwd).is_dir()
        && session::saved(&home(), client, id, cwd, false, stores, |key| {
            std::env::var_os(key)
        })
}

/// The terminal of ZoneTerm that this process belongs to.
pub struct Terminal {
    dir: PathBuf,
    /// The key that signs reports to this terminal.
    pub key: String,
    /// The process that stands for the client in reports.
    pub group: u32,
}

impl Terminal {
    fn new(group: u32) -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os(DIR)?);
        let key = std::fs::read_to_string(dir.join("token")).ok()?;
        (dir.is_absolute() && !key.is_empty()).then_some(Self { dir, key, group })
    }

    /// For a hook of the client.
    pub fn of_client() -> Option<Self> {
        Self::new(env(GROUP)?.parse().ok()?)
    }

    fn report(&self, code: u32, body: &str) {
        console::write(&osc::packet(code, &sign(body, &self.key)));
    }

    /// A hook has no console, or a hidden one of its own.
    pub fn write_from_hook(&self, text: &str) {
        if console::attach(self.group) {
            console::write_beside_client(text);
        }
    }
}

/// A client that the user typed.
fn wrap(client: &str, args: &[String]) -> i32 {
    let Some(program) = installed(client) else {
        eprintln!("ZoneTerm: {client} was not found");
        return 1;
    };
    // A tool of a client can run another one. It does not own the terminal.
    let terminal = Terminal::new(std::process::id())
        .filter(|_| env(GROUP).is_none_or(|group| group.is_empty()) && console::interactive());
    match terminal {
        Some(terminal) => {
            let code = run(&terminal, client, &program, args);
            terminal.report(osc::MONITOR, "fg:");
            code
        }
        None => {
            let plan = Plan::unchanged(client, args, &env);
            start(&program, &plan, None).unwrap_or_else(|error| failed(client, &error))
        }
    }
}

/// A client that ZoneTerm starts, after the profile of the shell. With `stores`, it resumes a
/// session that ZoneTerm has checked in the user's own store.
fn launch(client: &str, args: &[String], stores: Option<&str>) -> i32 {
    let Some(terminal) = Terminal::new(std::process::id()).filter(|_| console::interactive())
    else {
        eprintln!("ZoneTerm: this is not a terminal of ZoneTerm");
        return 1;
    };
    terminal.report(osc::LAUNCHER, &format!("launcher={}", terminal.group));
    let code = launch_in(&terminal, client, args, stores);
    // The status of a Windows process has 32 bits.
    let status = match code as u32 {
        0 => 0,
        // STATUS_CONTROL_C_EXIT, as shells on Linux report it.
        0xC000_013A => 130,
        code => (code & 0xff).max(1),
    };
    terminal.report(osc::MONITOR, &format!("exit:{status}"));
    code
}

fn launch_in(terminal: &Terminal, client: &str, args: &[String], stores: Option<&str>) -> i32 {
    let folder = std::env::var_os(LAUNCH_DIR).map(PathBuf::from);
    // The start can fall back to another folder, and a profile can change it again.
    if folder
        .and_then(|folder| folder.canonicalize().ok())
        .is_none_or(|folder| Path::new(".").canonicalize().ok() != Some(folder))
    {
        eprintln!("ZoneTerm: {client} was not started, because the shell is in another folder");
        return 1;
    }
    let moved = stores.is_some_and(|stores| {
        stores
            .split_whitespace()
            .any(|key| std::env::var_os(key).is_some_and(|value| !value.is_empty()))
    });
    if moved {
        eprintln!("ZoneTerm: {client} was not started, because it keeps its sessions elsewhere");
        return 1;
    }
    match installed(client) {
        Some(program) => run(terminal, client, &program, args),
        None => {
            eprintln!("ZoneTerm: {client} was not found");
            1
        }
    }
}

fn failed(client: &str, error: &std::io::Error) -> i32 {
    eprintln!("ZoneTerm: could not start {client}: {error}");
    1
}

/// Run the client as the foreground program of the terminal.
fn run(terminal: &Terminal, client: &str, program: &Path, args: &[String]) -> i32 {
    let auto = std::fs::read_to_string(terminal.dir.join("auto"))
        .is_ok_and(|clients| clients.split_whitespace().any(|name| name == client));
    let mut plan = Plan::new(
        client,
        args,
        &Context {
            dir: &terminal.dir,
            home: &home(),
            key: &terminal.key,
            auto,
            env: &env,
            ask: &|args| ask(program, args),
        },
    );
    plan.env.push((GROUP, terminal.group.to_string()));
    terminal.report(osc::MONITOR, &format!("fg:{client}:{}", terminal.group));
    let watch = (client == "codex").then_some(terminal);
    start(program, &plan, watch).unwrap_or_else(|error| failed(client, &error))
}

/// The command for `program`, or for what its npm script starts.
fn command(program: &Path) -> Command {
    let folder = program.parent().unwrap_or(Path::new(""));
    let script = program
        .extension()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("cmd"));
    let target = script
        .then(|| std::fs::read_to_string(program).ok())
        .flatten()
        .and_then(|text| shim(&text));
    match target {
        Some(Shim::Program(target)) if folder.join(&target).is_file() => {
            Command::new(folder.join(target))
        }
        Some(Shim::Node(target)) if folder.join(&target).is_file() => {
            let node = folder.join("node.exe");
            let mut command = if node.is_file() {
                Command::new(node)
            } else {
                Command::new("node")
            };
            command.arg(folder.join(target));
            command
        }
        _ => Command::new(program),
    }
}

/// What the client prints for `args`.
fn ask(program: &Path, args: &[&str]) -> String {
    command(program)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
}

/// Start the client and wait for it. With `codex`, report the thread that it writes.
fn start(program: &Path, plan: &Plan, codex: Option<&Terminal>) -> std::io::Result<i32> {
    // The client gets Ctrl+C too and decides what it means.
    console::leave_interrupts_to_client();
    let mut child = command(program)
        .args(&plan.args)
        .envs(plan.env.iter().map(|(key, value)| (key, OsStr::new(value))))
        .env_remove(LAUNCH_DIR)
        .spawn()?;
    let status = std::thread::scope(|scope| {
        let (running, ended) = mpsc::channel::<()>();
        if let Some(terminal) = codex {
            let child = child.id();
            scope.spawn(move || watch_codex(terminal, child, &ended));
        }
        let status = child.wait();
        drop(running);
        status
    })?;
    Ok(status.code().unwrap_or(1))
}

/// Report the thread of the Codex that `child` is or started, when it changes. As on macOS, a
/// thread belongs to it if it has the writer lock file open. Never look for the last conversation.
fn watch_codex(terminal: &Terminal, child: u32, ended: &mpsc::Receiver<()>) {
    let store = std::env::var_os("CODEX_HOME")
        .filter(|store| !store.is_empty())
        .map_or_else(|| home().join(".codex"), PathBuf::from);
    let mut codex = None;
    let mut reported = None;
    while ended.recv_timeout(Duration::from_millis(350)) == Err(mpsc::RecvTimeoutError::Timeout) {
        // npm starts it through Node.
        let Some(pid) = codex.or_else(|| process::descendant(child, "codex.exe")) else {
            continue;
        };
        codex = Some(pid);
        let ids = session::codex_locks(&store, |file, _| process::opened_by(file, pid));
        let id = match ids.as_slice() {
            [id] => id.clone(),
            ids => session::codex_root(&store, ids).unwrap_or_default(),
        };
        if reported.as_ref() != Some(&id) {
            let body = format!("{pid}:{id}");
            console::write_beside_client(&osc::packet(
                osc::CODEX_THREAD,
                &sign(&body, &terminal.key),
            ));
            reported = Some(id);
        }
    }
    if reported.is_some() {
        terminal.report(osc::CODEX_THREAD, "0:");
    }
}
