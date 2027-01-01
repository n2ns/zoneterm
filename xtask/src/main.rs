//! `cargo xtask check` runs the checks for the system it runs on, here and on GitHub.
//! docs/development.md describes them.
#[allow(dead_code, unused_macros)]
#[path = "../../protocol/src/name.rs"]
mod name;
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, exit},
};

/// Run the ignored tests one at a time, without the two groups that use model quota and the window
/// test, which needs a desktop.
const IGNORED: &[&str] = &[
    "--ignored",
    "--test-threads=1",
    "--skip",
    "claude_test",
    "--skip",
    "codex_test",
    "--skip",
    "wsl_window_switch_and_render",
];

fn main() {
    let arguments: Vec<OsString> = env::args_os().skip(1).collect();
    // Cargo starts the tests through this on Windows. See `ignored_tests`.
    if arguments.first().is_some_and(|name| name == "run-fixed") && arguments.len() > 1 {
        exit(run_fixed(Path::new(&arguments[1]), &arguments[2..]));
    }
    let (lints, tests, full) = match arguments.iter().map(|a| a.to_str()).collect::<Vec<_>>()[..] {
        [Some("check")] => (true, true, false),
        [Some("check"), Some("--full")] => (true, true, true),
        // The check workflow runs them on two machines at once.
        [Some("lint")] => (true, false, false),
        [Some("test")] => (false, true, false),
        _ => {
            eprintln!("usage: cargo xtask check [--full] | lint | test");
            exit(2);
        }
    };
    env::set_current_dir(root()).expect("failed to enter the repository");
    // Cargo describes xtask in these. Build scripts read them, so that packages such as ring would
    // be built again whenever Cargo runs with and without xtask in turn.
    for (name, _) in env::vars_os() {
        let text = name.to_string_lossy();
        if text.starts_with("CARGO_PKG_") || text.starts_with("CARGO_MANIFEST_") {
            // Nothing else runs in this process yet.
            unsafe { env::remove_var(&name) };
        }
    }
    // A login session sets it, a container may not. The tests compare with it.
    if cfg!(unix) && env::var_os("USER").is_none() {
        let output = Command::new("id")
            .arg("-un")
            .output()
            .expect("failed to run id");
        let user = String::from_utf8(output.stdout).expect("the user name is not Unicode");
        unsafe { env::set_var("USER", user.trim()) };
    }
    if lints {
        lint();
    }
    if tests {
        test(full);
    }
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn lint() {
    run(&mut cargo(&["fmt", "--all", "--check"]));
    // `cargo fmt` does not find the adapters, because a macro declares their modules.
    run(Command::new("rustfmt")
        .args(["--edition", "2024", "--check"])
        .args(adapters()));
    run(
        cargo(&["clippy", "--locked", "--workspace", "--all-targets"])
            .args(["--", "-D", "warnings"]),
    );
}

fn test(full: bool) {
    run(&mut cargo(&["test", "--locked"]));
    if full {
        ignored_tests();
    } else if cfg!(target_os = "linux") {
        // Needs Node.js. The same packages and targets as above, so that nothing is built again.
        run(
            cargo(&["test", "--locked", "--lib", "--bins", "--", "--ignored"])
                .arg("extensions_sign"),
        );
    }
    // Apart from the others, whose features would change its JSON.
    run(&mut cargo(&["test", "--locked", "-p", "n2n-server"]));
}

fn adapters() -> Vec<PathBuf> {
    let mut files: Vec<_> = Path::new("engine/src/ai/adapters")
        .read_dir()
        .expect("failed to list the adapters")
        .map(|entry| entry.unwrap().path().join("mod.rs"))
        .filter(|file| file.is_file())
        .collect();
    files.sort();
    assert!(!files.is_empty(), "found no adapters");
    files
}

fn ignored_tests() {
    let mut command = if cfg!(target_os = "linux") {
        // The test that keeps the computer awake serves stand-ins on a bus of its own.
        let mut command = Command::new("dbus-run-session");
        command.args(["--", "cargo"]);
        command
    } else {
        Command::new("cargo")
    };
    if cfg!(windows) {
        let program = env::current_exe().expect("failed to find xtask");
        let program = program.to_str().expect("the path of xtask is not Unicode");
        command.args([
            "--config",
            &format!("target.'cfg(windows)'.runner=['{program}', 'run-fixed']"),
        ]);
    }
    run(command
        .args(["test", "--locked", "--lib", "--bins", "--"])
        .args(IGNORED));
}

/// Run a copy of a test program at a path that never changes, so that Windows Firewall asks about
/// it only once.
fn run_fixed(program: &Path, arguments: &[OsString]) -> i32 {
    let folder = env::temp_dir().join(format!("{}-test", name::APP_ID));
    std::fs::create_dir_all(&folder).expect("failed to create the test folder");
    let kind = std::fs::symlink_metadata(&folder).unwrap().file_type();
    assert!(kind.is_dir(), "{} is a link", folder.display());
    // Cargo names the program `<target>-<hash>`.
    let stem = program.file_stem().unwrap().to_str().unwrap();
    let target = stem.rsplit_once('-').map_or(stem, |(target, _)| target);
    let package = env::var("CARGO_PKG_NAME").expect("Cargo did not name the package");
    let kind = if package == target { "bin" } else { "lib" };
    let copy = folder.join(format!("{package}-{kind}-{target}.exe"));
    let conpty = root().join("vendor/conpty");
    let files = [
        (program.to_owned(), copy.clone()),
        (conpty.join("conpty.dll"), folder.join("conpty.dll")),
        (
            conpty.join("OpenConsole.exe"),
            folder.join("OpenConsole.exe"),
        ),
    ];
    for (from, to) in &files {
        std::fs::copy(from, to)
            .unwrap_or_else(|error| panic!("failed to write {}: {error}", to.display()));
    }
    let status = Command::new(&copy).args(arguments).status();
    for (_, file) in &files {
        if let Err(error) = std::fs::remove_file(file) {
            eprintln!("failed to remove {}: {error}", file.display());
        }
    }
    // Other tests may keep files there.
    let _ = std::fs::remove_dir(&folder);
    status
        .expect("failed to start the tests")
        .code()
        .unwrap_or(1)
}

fn cargo(arguments: &[&str]) -> Command {
    let mut command = Command::new("cargo");
    command.args(arguments);
    command
}

/// Print a command, run it, and stop with its exit code if it fails.
fn run(command: &mut Command) {
    let line = [command.get_program()]
        .into_iter()
        .chain(command.get_args())
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
    eprintln!("\n> {line}");
    match command.status() {
        Ok(status) if status.success() => {}
        Ok(status) => {
            eprintln!("\nfailed: {line}");
            exit(status.code().unwrap_or(1));
        }
        Err(error) => {
            eprintln!("\nfailed to start {line}: {error}");
            exit(1);
        }
    }
}
