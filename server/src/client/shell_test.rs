//! Compares `Plan` with the wrappers of Bash and zsh, which hold the same rules. Both start the
//! same stand-in for each client, in a terminal, with the same arguments and environment.
//!
//! Two differences are intended and have no case here. In Windows terminals, agy keeps settings
//! on its command line as they are, and gets no overlay if the user has both of its commands.
use super::{Context, Plan, ask};
use crate::{agy, opencode};
use std::collections::BTreeMap;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::{fs::PermissionsExt, process::CommandExt};
use std::path::{Path, PathBuf};
use std::process::Command;

const ID: &str = "11111111-2222-3333-4444-555555555555";
const UPPER_ID: &str = "AAAAAAAA-2222-3333-4444-555555555555";
const SESSION: &str = "ses_012345abcdefABCxyz01234567";
const KEY: &str = "key";
/// Stands for the path of the extension that ZoneTerm adds to Pi.
const PI: &str = "@PI@";

/// What the wrappers set. `-` in a record means that a variable is not set.
const VARIABLES: [&str; 5] = [
    "OSC7577_TOKEN",
    "PI_HARDWARE_CURSOR",
    "N2N_PI_AUTO",
    "AGY_CLI_OSC94",
    "OPENCODE_CLI_CONFIG_CONTENT",
];

struct Client {
    name: &'static str,
    wrapper: &'static str,
    /// Prints what a supported version prints, on the same stream.
    answer: &'static str,
    /// What the client needs in the directory of the terminal.
    asset: &'static str,
    /// All sequences of up to two of these are tried, after each of the prefixes.
    words: &'static [&'static str],
    prefixes: &'static [&'static [&'static str]],
}

const CLIENTS: [Client; 5] = [
    Client {
        name: "codex",
        wrapper: include_str!("../../../engine/src/ai/adapters/codex/wrapper.sh"),
        answer: "echo '  --no-daemon'",
        asset: "token",
        words: &[
            "resume",
            "fork",
            "exec",
            "--last",
            "two words",
            ID,
            UPPER_ID,
        ],
        prefixes: &[&[], &["resume"], &["fork", ID]],
    },
    Client {
        name: "claude",
        wrapper: include_str!("../../../engine/src/ai/adapters/claude/wrapper.sh"),
        answer: ":",
        asset: "claude",
        words: &[
            "--continue",
            "--resume",
            "--session",
            "--settings",
            "--permission-mode",
            "-p",
            "",
            ID,
            UPPER_ID,
        ],
        prefixes: &[
            &[],
            &["--settings", "user settings.json"],
            &["--permission-mode", "plan", "--settings", "{}"],
        ],
    },
    Client {
        name: "pi",
        wrapper: include_str!("../../../engine/src/ai/adapters/pi/wrapper.sh"),
        answer: ":",
        asset: "pi.ts",
        words: &[
            "--continue",
            "--resume",
            "--session",
            "-e",
            "--extension",
            "--help",
            PI,
            ID,
            UPPER_ID,
        ],
        prefixes: &[&[], &["-e", "other file.ts"], &["--extension", PI]],
    },
    Client {
        name: "agy",
        wrapper: include_str!("../../../engine/src/ai/adapters/agy/wrapper.sh"),
        // As agy 1.6.4 does.
        answer: "echo '  --settings JSON' >&2",
        asset: "agy.sh",
        words: &[
            "--conversation",
            "--continue",
            "--settings",
            "-p",
            ID,
            UPPER_ID,
        ],
        prefixes: &[&[], &["--conversation", ID]],
    },
    Client {
        name: "opencode",
        wrapper: include_str!("../../../engine/src/ai/adapters/opencode/wrapper.sh"),
        answer: "echo 'opencode v2.6.4'",
        asset: "opencode/tui.ts",
        words: &[
            "-c",
            "--continue",
            "-s",
            "--session",
            "--server",
            SESSION,
            ID,
        ],
        prefixes: &[&[]],
    },
];

/// The arguments and the variables that a client was started with.
type Start = (Vec<String>, Vec<String>);

struct Terminal {
    root: tempfile::TempDir,
    env: BTreeMap<&'static str, String>,
    auto: bool,
}

impl Terminal {
    /// A terminal where `client` prints `answer` when it is asked for its options or version.
    fn new(client: &Client, answer: &str) -> Self {
        let root = tempfile::Builder::new().prefix("n2n wrappers").tempdir();
        let terminal = Self {
            root: root.unwrap(),
            env: BTreeMap::new(),
            auto: true,
        };
        for folder in [
            "bin",
            "home/.gemini/antigravity-cli",
            "dir/claude",
            "dir/opencode",
        ] {
            std::fs::create_dir_all(terminal.path(folder)).unwrap();
        }
        let agy = include_str!("../../../engine/src/ai/adapters/agy/agy.sh");
        terminal.write("dir/agy.sh", &agy.replace("@HELPER@", "n2n-helper"));
        terminal.write("dir/token", KEY);
        terminal.write("dir/pi.ts", "");
        terminal.write("dir/opencode/tui.ts", "");
        terminal.program("dir/event", "");
        let variables = VARIABLES.map(|name| format!("\"${{{name}--}}\"")).join(" ");
        // Only a question does not have the terminal as its input.
        terminal.program(
            &format!("bin/{}", client.name),
            &format!(
                "if [ ! -t 0 ]; then {answer}; exit; fi\n\
                 printf '%s\\0' $# \"$@\" {variables} >> \"$HOME/starts\"\n"
            ),
        );
        terminal
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path(name), text).unwrap();
    }

    fn program(&self, name: &str, script: &str) {
        self.write(name, &format!("#!/bin/sh\n{script}"));
        std::fs::set_permissions(self.path(name), PermissionsExt::from_mode(0o700)).unwrap();
    }

    fn variable(&self, name: &str) -> Option<String> {
        match name {
            "HOME" => Some(self.path("home").to_str().unwrap().into()),
            "N2N_DIR" => Some(self.path("dir").to_str().unwrap().into()),
            name => self.env.get(name).cloned(),
        }
    }

    /// How `Plan` starts the client.
    fn planned(&self, client: &Client, args: &[String]) -> Start {
        let dir = self.path("dir");
        let plan = Plan::new(
            client.name,
            args,
            &Context {
                dir: &dir,
                home: &self.path("home"),
                key: KEY,
                auto: self.auto,
                env: &|name| self.variable(name),
                ask: &|args| ask(Command::new(self.path("bin").join(client.name)), args),
            },
        );
        let mut args = plan.args;
        // Windows passes the overlay of agy in a file, because its quotes would not survive.
        let file = dir.join("agy.json");
        for arg in args.iter_mut().filter(|arg| Path::new(arg) == file) {
            *arg = std::fs::read_to_string(&file).unwrap();
        }
        let env = VARIABLES.map(|name| {
            let set = plan.env.iter().rfind(|(key, _)| *key == name);
            set.map(|(_, value)| value.clone())
                .or_else(|| self.variable(name))
                .unwrap_or_else(|| "-".into())
        });
        (args, env.into())
    }

    /// How the wrapper in `shell` starts the client, for each of `launches`.
    fn wrapped(&self, shell: &str, client: &Client, launches: &[Vec<String>]) -> Vec<Start> {
        // n2n-server answers with the same functions. An error leaves the launch without overlay.
        let settings = self.path("home/.gemini/antigravity-cli/settings.json");
        let answers = [
            (
                "agy-settings",
                agy::settings(settings.to_str().unwrap(), b""),
            ),
            (
                "opencode-config",
                opencode::config(|name| self.variable(name)),
            ),
        ];
        for (command, answer) in answers {
            let file = self.path("home").join(command);
            match answer {
                Some(answer) => std::fs::write(file, answer).unwrap(),
                None => drop(std::fs::remove_file(file)),
            }
        }
        self.program("bin/n2n-helper", "exec cat \"$HOME/$1\"\n");

        let launch = include_str!("../../../engine/src/ai/launch.rs");
        let shared = ["n2n_local_tty", "n2n_plain_launch"].map(|name| {
            let (_, rest) = launch.split_once(&format!("\"{name}\",")).unwrap();
            let (_, rest) = rest.split_once("r#\"").unwrap();
            (name, rest.split_once("\"#").unwrap().0.to_owned())
        });
        let wrapper = client
            .wrapper
            .replace("@AUTO@", if self.auto { "1" } else { "0" })
            // Only the window test isolates Pi.
            .replace("@ISOLATE_EXTENSIONS@", "0")
            .replace("@HELPER@", "n2n-helper");
        let mut script = String::new();
        let zsh = shell == "zsh";
        for (name, body) in shared.into_iter().chain([(client.name, wrapper)]) {
            let options = if zsh { "emulate -L zsh\n" } else { "" };
            script += &format!("{name}() {{\n{options}{body}\n}}\n");
        }
        for args in launches {
            script += client.name;
            for arg in args {
                script += &format!(" '{arg}'");
            }
            script += "\n";
        }
        self.write("script", &script);
        let _ = std::fs::remove_file(self.path("home/starts"));

        let (_terminal, side, name) = open_terminal();
        let mut command = Command::new(shell);
        command
            .args(if zsh {
                &["-f"][..]
            } else {
                &["--noprofile", "--norc"]
            })
            .args(["-ic", ". \"$0\""])
            .arg(self.path("script"))
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("HISTFILE", "/dev/null")
            .env("N2N_TTY", name)
            .envs(["HOME", "N2N_DIR"].map(|name| (name, self.variable(name).unwrap())))
            .envs(&self.env)
            .stdin(side.try_clone().unwrap())
            .stdout(side.try_clone().unwrap());
        // The terminal that runs this test must not be the one of an interactive shell.
        let own = side.as_raw_fd();
        // SAFETY: both calls are async-signal-safe, and the descriptor stays open until the spawn.
        unsafe {
            command.pre_exec(move || {
                if libc::setsid() < 0 || libc::ioctl(own, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let output = command.output().unwrap_or_else(|error| {
            panic!("this test needs {shell}, which could not start: {error}")
        });
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{shell} {}: {errors}", client.name);

        let starts = std::fs::read_to_string(self.path("home/starts")).unwrap();
        let mut fields = starts.split_terminator('\0').map(str::to_owned);
        let mut starts = Vec::new();
        while let Some(count) = fields.next() {
            let args = fields.by_ref().take(count.parse().unwrap()).collect();
            starts.push((args, fields.by_ref().take(VARIABLES.len()).collect()));
        }
        assert_eq!(
            starts.len(),
            launches.len(),
            "{shell} {}: {errors}",
            client.name
        );
        starts
    }

    fn compare(&self, case: &str, client: &Client, launches: &[&[&str]]) {
        let pi = self.path("dir/pi.ts");
        let launches: Vec<Vec<String>> = launches
            .iter()
            .map(|args| {
                args.iter()
                    .map(|arg| arg.replace(PI, pi.to_str().unwrap()))
                    .collect()
            })
            .collect();
        let planned: Vec<_> = launches
            .iter()
            .map(|args| self.planned(client, args))
            .collect();
        for shell in ["bash", "zsh"] {
            let wrapped = self.wrapped(shell, client, &launches);
            for ((args, planned), wrapped) in launches.iter().zip(&planned).zip(&wrapped) {
                assert_eq!(
                    planned, wrapped,
                    "{} {args:?}, {case}, auto {}: client.rs (left) and wrapper.sh in {shell} (right) differ",
                    client.name, self.auto
                );
            }
        }
    }
}

fn open_terminal() -> (OwnedFd, OwnedFd, String) {
    let (mut main, mut side) = (0, 0);
    // SAFETY: openpty fills both descriptors, which nothing else owns, and ttyname_r the buffer.
    unsafe {
        assert_eq!(
            libc::openpty(
                &mut main,
                &mut side,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut()
            ),
            0
        );
        let (main, side) = (OwnedFd::from_raw_fd(main), OwnedFd::from_raw_fd(side));
        let mut name = [0u8; 256];
        assert_eq!(
            libc::ttyname_r(side.as_raw_fd(), name.as_mut_ptr().cast(), name.len()),
            0
        );
        let name = std::ffi::CStr::from_bytes_until_nul(&name).unwrap();
        (main, side, name.to_str().unwrap().into())
    }
}

fn client(name: &str) -> &'static Client {
    CLIENTS.iter().find(|client| client.name == name).unwrap()
}

#[test]
fn arguments_give_the_same_launch_as_in_a_shell() {
    for client in &CLIENTS {
        let mut launches = Vec::new();
        for prefix in client.prefixes {
            launches.push(prefix.to_vec());
            for first in client.words {
                launches.push([prefix, &[*first][..]].concat());
                for second in client.words {
                    launches.push([prefix, &[*first, *second][..]].concat());
                }
            }
        }
        let launches: Vec<&[&str]> = launches.iter().map(Vec::as_slice).collect();
        let mut terminal = Terminal::new(client, client.answer);
        // At least the plain launch is changed, or the test compares nothing.
        assert_ne!(terminal.planned(client, &[]).0, [""; 0], "{}", client.name);
        terminal.compare("arguments", client, &launches);
        terminal.auto = false;
        terminal.compare("arguments", client, &launches);
    }
}

#[test]
fn versions_and_missing_files_give_the_same_launch_as_in_a_shell() {
    for client in &CLIENTS {
        let old = Terminal::new(client, "echo 1.9.0");
        old.compare("old version", client, &[&[]]);
        // Without its script, the wrapper of agy has no rules to compare.
        if client.name != "agy" {
            let terminal = Terminal::new(client, client.answer);
            let asset = terminal.path("dir").join(client.asset);
            if asset.is_dir() {
                std::fs::remove_dir(asset).unwrap();
            } else {
                std::fs::remove_file(asset).unwrap();
            }
            terminal.compare("no asset", client, &[&[]]);
        }
    }
}

#[test]
fn variables_give_the_same_launch_as_in_a_shell() {
    let variables = [
        ("pi", "PI_HARDWARE_CURSOR"),
        ("agy", "AGY_CLI_OSC94"),
        ("agy", "GEMINI_HOME"),
        ("agy", "ANTIGRAVITY_CONFIG_REL_DIR"),
        ("agy", "ANTIGRAVITY_APP_DATA_DIR"),
        ("agy", "ANTIGRAVITY_EXECUTABLE_DATA_DIR"),
        ("agy", "ANTIGRAVITY_SIDECAR_APP_DATA_DIR"),
        ("opencode", "OPENCODE_CLI_CONFIG_CONTENT"),
    ];
    for (name, variable) in variables {
        let client = client(name);
        let mut terminal = Terminal::new(client, client.answer);
        for value in ["", "0", r#"{"plugins":["mine"]}"#] {
            terminal.env.insert(variable, value.into());
            terminal.compare(&format!("{variable}={value}"), client, &[&[], &["-p"]]);
        }
    }
}

#[test]
fn settings_of_agy_give_the_same_launch_as_in_a_shell() {
    let client = client("agy");
    let terminal = Terminal::new(client, client.answer);
    for settings in [
        r#"{"theme":"dark"}"#,
        r#"{"statusLine":{"command":"mine"}}"#,
        r#"{"title":{"command":"mine"}}"#,
        r#"{"title":{"type":"http"}}"#,
        "{",
    ] {
        terminal.write("home/.gemini/antigravity-cli/settings.json", settings);
        terminal.compare(settings, client, &[&[], &["--conversation", ID]]);
    }
}
