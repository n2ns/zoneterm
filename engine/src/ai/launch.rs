//! Assemble one shell bridge per PTY using only compiled adapter data and policy bits.
use super::{Agent, LaunchPolicy, SessionId, adapter::ResumeSpec};
use std::io;

#[derive(Clone, PartialEq)]
pub enum Launch {
    New(Agent),
    Resume(Agent, SessionId),
    Restore(Agent, SessionId),
    /// The Command Prompt instead of PowerShell, on Windows itself.
    Cmd,
}

impl Launch {
    pub(crate) fn arguments(&self, directory: &str) -> io::Result<Vec<String>> {
        let restore = matches!(self, Self::Restore(..));
        let mode = if restore {
            "--restore-agent"
        } else {
            "--agent"
        };
        let (agent, id) = match self {
            Self::New(agent) => {
                return Ok(vec![mode.into(), agent.command().into(), directory.into()]);
            }
            Self::Resume(agent, id) | Self::Restore(agent, id) => (*agent, id),
            Self::Cmd => return Err(io::ErrorKind::Unsupported.into()),
        };
        let mut args = vec![mode.into(), agent.command().into(), directory.into()];
        if !restore && agent.requires_verified_resume() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "client requires verified recovery",
            ));
        }
        agent.adapter().resume.append_to(&mut args, id)?;
        Ok(args)
    }

    /// The same for n2n-server on Windows itself, which gets the directory from the environment.
    pub(crate) fn windows_arguments(&self) -> io::Result<Vec<String>> {
        let args = self.arguments("")?;
        let mut command = match self {
            Self::Restore(agent, _) => {
                vec!["restore".into(), agent.adapter().launch.store_env.join(" ")]
            }
            _ => vec!["launch".into()],
        };
        command.push(args[1].clone());
        command.extend_from_slice(&args[3..]);
        Ok(command)
    }
}

impl ResumeSpec {
    fn append_to(&self, args: &mut Vec<String>, id: &SessionId) -> io::Result<()> {
        if !(self.validate)(id.as_str()) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid session ID for client",
            ));
        }
        args.extend(self.args.iter().map(|arg| (*arg).into()));
        args.push(format!("{}{id}", self.id_prefix));
        Ok(())
    }

    // Bash receives cwd, home and command before the adapter's arguments.
    // Only compile-time strings appear here. The actual ID always travels via argv.
    fn guard(&self) -> String {
        let last = 4 + self.args.len();
        let mut guard = format!(r#"[ "$#" = "{last}" ]"#);
        for (index, arg) in self.args.iter().enumerate() {
            guard.push_str(&format!(r#" && [ "${{{}}}" = "{arg}" ]"#, index + 4));
        }
        guard.push_str(&format!(
            r#" && [[ "${{{last}}}" == "{}"?* ]]"#,
            self.id_prefix
        ));
        guard
    }
}

#[derive(Clone, Copy)]
pub(crate) struct LaunchSpec {
    pub process: &'static str,
    pub store_env: &'static [&'static str],
    /// The body of a shell function that parses and runs in both Bash and zsh.
    pub wrapper: &'static str,
    pub asset: Option<(&'static str, &'static str)>,
    /// A file that the client's hooks write into the PTY directory, removed with it.
    pub state_file: Option<&'static str>,
}

// The child gets compiled shell code through WSLENV. Paths and IDs stay in "$@".
// Expand once, then remove the source from the environment before any subprocess runs.
pub(crate) const BOOTSTRAP: &str = concat!(
    r#"eval "${N2N_BRIDGE:?missing "#,
    crate::app_name!(),
    r#" bridge}""#
);

// Both shells define these before the user's startup files, and the wrappers call them.
const HELPERS: [(&str, &str); 2] = [
    (
        "n2n_local_tty",
        r#"[[ $- == *i* && -t 0 && -t 1 && -d $N2N_DIR &&
   /dev/stdin -ef $N2N_TTY && /dev/stdout -ef $N2N_TTY ]]"#,
    ),
    (
        "n2n_plain_launch",
        r#"n2n_local_tty || return 1
[[ $# == 0 || ( $# == 1 && ( $1 == --continue || $1 == --resume ) ) ||
    ( $# == 2 && ( $1 == --resume || $1 == --session ) && $2 =~ ^[0-9a-f-]{36}$ ) ]]"#,
    ),
];

// Bash imports exported functions. zsh reads definitions from the per-terminal .zshenv.
fn bash_function(name: &str, body: &str) -> String {
    format!("'BASH_FUNC_{name}%%=() {{\n{body}\n}}'")
}

fn zsh_function(name: &str, body: &str) -> String {
    format!("{name}() {{\nemulate -L zsh\n{body}\n}}")
}

/// `helper` is the path of n2n-server on the host.
pub(crate) fn script(policy: LaunchPolicy, helper: &str) -> String {
    let mut wrappers = Vec::new();
    let mut zsh = Vec::new();
    for (name, body) in HELPERS {
        wrappers.push(bash_function(name, body));
        zsh.push(zsh_function(name, body));
    }
    #[cfg(windows)]
    let system_path = policy.append_windows_system_path;
    #[cfg(not(windows))]
    let system_path = false;
    let (path_setup, path_check) = if system_path {
        let body = include_str!("../host/windows_path.sh");
        wrappers.push(bash_function("n2n_windows_path", body));
        zsh.push(zsh_function("n2n_windows_path", body));
        zsh.push(include_str!("../integration/windows_login.zsh").into());
        (
            include_str!("../host/windows_login.sh")
                .replace("@PATH_BODY@", body)
                .replace(
                    "@BASH_LOGIN@",
                    include_str!("../integration/windows_login.bash"),
                ),
            "n2n_windows_path\n",
        )
    } else {
        (String::new(), "")
    };
    let mut assets = Vec::new();
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut clients = Vec::new();
    let mut guards = Vec::new();

    for agent in Agent::ALL {
        let adapter = agent.adapter();
        let name = adapter.command;
        let spec = adapter.launch;
        let auto = if policy.auto_approves(agent) {
            "1"
        } else {
            "0"
        };
        // A user may have changed PATH since login. Keep the recheck local to the wrapper.
        let body = format!(
            "local -x PATH=\"{}\"\n{path_check}{}",
            crate::cli::CLIENT_PATH,
            spec.wrapper
                .replace("@AUTO@", auto)
                .replace("@HELPER@", helper)
        );
        wrappers.push(bash_function(name, &body));
        zsh.push(zsh_function(name, &body));
        // The monitor recognizes the client by this pattern for its executable or script.
        clients.push(format!("'{name}={}'", spec.process));
        if let Some((path, contents)) = spec.asset {
            files.push(path);
            if let Some((dir, _)) = path.rsplit_once('/') {
                assets.push(format!(r#"mkdir -p "$n2n_dir/{dir}" || return 1"#));
                dirs.extend(path.rmatch_indices('/').map(|(i, _)| &path[..i]));
            }
            assets.push(format!(
                "cat > \"$n2n_dir/{path}\" <<'N2N_ASSET'\n{}\nN2N_ASSET",
                contents.replace("@HELPER@", helper)
            ));
        }
        files.extend(spec.state_file);
        // Login profiles can redirect the session store after the read-only probe.
        let mut vars = String::new();
        for var in spec.store_env {
            vars.push_str(&format!("${{{var}-}}"));
        }
        guards.push(format!(
            r#"{name}) [ -z "{vars}" ] && {} ;;"#,
            adapter.resume.guard()
        ));
    }
    files.push("zsh/.zshenv");
    dirs.push("zsh");
    if system_path {
        files.push("login.bash");
    }
    let zshenv = include_str!("../integration/zshenv.zsh").replace("@FUNCTIONS@", &zsh.join("\n"));
    include_str!("../foreground.sh")
        .replace("@SYSTEM_PATH@", &path_setup)
        .replace("@FILES@", &files.join(" "))
        .replace("@DIRS@", &dirs.join(" "))
        .replace("@CLIENTS@", &clients.join(" "))
        .replace("@RESTORE@", &guards.join("\n"))
        .replace("@WRAPPERS@", &wrappers.join(" \\\n"))
        .replace("@ZSHENV@", &zshenv)
        .replace(
            "@ISOLATE_EXTENSIONS@",
            if policy.isolate_extensions { "1" } else { "0" },
        )
        .replace("@HELPER@", helper)
        .replace("@ASSETS@", &assets.join("\n"))
        .replace("\r\n", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::helper_path;

    const JOINED: ResumeSpec = ResumeSpec {
        creates_missing: false,
        validate: |raw| raw.starts_with("ses_") && raw.len() > 4,
        args: &["chat", "open"],
        id_prefix: "--resume=",
    };

    fn alternate_id() -> SessionId {
        serde_json::from_str(r#""ses_Ab9-12""#).unwrap()
    }

    #[test]
    fn alternate_id_and_joined_option_stay_one_argument() {
        let id = alternate_id();
        let mut args = Vec::new();
        JOINED.append_to(&mut args, &id).unwrap();
        assert_eq!(args, ["chat", "open", "--resume=ses_Ab9-12"]);
        for agent in super::super::session_id::UUID_CLIENTS {
            assert!(Launch::Resume(agent, id.clone()).arguments("/tmp").is_err());
            assert!(
                Launch::Restore(agent, id.clone())
                    .arguments("/tmp")
                    .is_err()
            );
        }
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution"]
    fn joined_resume_guard_in_wsl_bash() {
        let mut args = vec![
            "/demo/my project".into(),
            "/home/demo".into(),
            "client".into(),
        ];
        JOINED.append_to(&mut args, &alternate_id()).unwrap();
        let check = |args: &[String]| {
            let mut cmd =
                crate::host::command(&crate::host::Host::Wsl("Ubuntu_26".into()), "/").unwrap();
            cmd.args([
                "/bin/bash",
                "--noprofile",
                "--norc",
                "-c",
                &JOINED.guard(),
                "n2n-launch",
            ])
            .args(args);
            cmd.status().unwrap().code().unwrap()
        };
        assert_eq!(check(&args), 0);
        args.push("extra".into());
        assert_eq!(check(&args), 1);
        args.pop();
        for invalid in ["--resume=", "--other=ses_Ab9-12"] {
            *args.last_mut().unwrap() = invalid.into();
            assert_eq!(check(&args), 1);
        }
    }

    #[test]
    #[cfg(windows)]
    fn windows_system_path_is_optional_for_each_launch() {
        let enabled = script(LaunchPolicy::default(), &helper_path());
        let disabled = script(
            LaunchPolicy {
                append_windows_system_path: false,
                ..Default::default()
            },
            &helper_path(),
        );
        assert!(enabled.contains("/mnt/c/Windows/System32/WindowsPowerShell/v1.0"));
        assert!(enabled.contains("BASH_FUNC_n2n_windows_path%%"));
        assert!(enabled.contains("sched +0 n2n_windows_path"));
        for file in ["zsh/.zprofile", "zsh/.zshrc", "zsh/.zlogin"] {
            assert!(!enabled.contains(file));
        }
        assert!(enabled.contains("login.bash"));
        assert!(!enabled.contains("PROMPT_COMMAND"));
        assert!(!enabled.contains("precmd_functions"));
        // bash_function encloses these bodies in single quotes.
        assert!(!include_str!("../host/windows_path.sh").contains('\''));
        assert!(!disabled.contains("/mnt/c/Windows"));
        assert!(!disabled.contains("n2n_windows_path"));
        assert!(!disabled.contains("login.bash"));
        assert!(!disabled.contains("sched +0"));
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution"]
    fn windows_system_path_appends_only_missing_directories() {
        // Control directory identity independently of the host's drive mounts.
        let snippet = include_str!("../host/windows_path.sh").replace("/mnt/", "$root/mnt/");
        let script = r#"
set -e
root=$(mktemp -d /tmp/n2n-path.XXXXXXXXXX)
trap 'rm -rf -- "$root"' EXIT
win=$root/mnt/c/Windows
sys=$win/System32
ps=$sys/WindowsPowerShell/v1.0
mkdir -p "$ps" "$root/mnt/C/Windows"
ln -s Windows "$root/mnt/c/WINDOWS"
apply_path() {
@PATH_BODY@
}
check() (
    PATH=$1
    WSL_INTEROP=$2
    apply_path
    [ "$PATH" = "$3" ] || { printf 'expected %s, got %s\n' "$3" "$PATH" >&2; exit 1; }
)
base="/opt/with spaces:/usr/bin:$win.old"
all="$base:$win:$sys:$ps"
check "$base" "" "$base"
check "$base" enabled "$all"
check "$all" enabled "$all"
partial="$root/mnt/c/WINDOWS/System32/:/usr/bin:$root/mnt/c/WINDOWS"
check "$partial" enabled "$partial:$ps"
aliases="$win//:$sys/.:$ps///"
check "$aliases" enabled "$aliases"
wrong_mount="$root/mnt/C/Windows:$sys/."
check "$wrong_mount" enabled "$wrong_mount:$win:$ps"
unlink "$root/mnt/c/WINDOWS"
mkdir -p "$root/mnt/c/WINDOWS/System32"
check "$partial" enabled "$partial:$win:$sys:$ps"
"#
        .replace("@PATH_BODY@", &snippet)
        .replace("\r\n", "\n");
        for shell in [
            &["/bin/sh"][..],
            &["/bin/bash", "--noprofile", "--norc", "-O", "nocasematch"],
        ] {
            let mut cmd = crate::host::command(&crate::host::test_host(), "/").unwrap();
            let output = cmd.args(shell).arg("-c").arg(&script).output().unwrap();
            assert!(
                output.status.success(),
                "{shell:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires Ubuntu_26 with Windows mounted under /mnt/c"]
    fn windows_system_path_follows_login_profiles() {
        check_windows_login(include_str!("../host/windows_path_test.sh"));
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires Ubuntu_26 with /usr/bin/zsh and Windows mounted under /mnt/c"]
    fn windows_system_path_preserves_zsh_startup_directory() {
        check_windows_login(include_str!("../host/windows_zsh_test.sh"));
    }

    #[cfg(windows)]
    fn check_windows_login(fixture: &str) {
        // Use the real login function and wrappers, with no monitor or AI process.
        let bridge = script(LaunchPolicy::default(), &helper_path());
        let mut cmd = crate::host::command(&crate::host::test_host(), "/").unwrap();
        let output = cmd
            .env("WSLENV", "N2N_BRIDGE/u")
            .env(
                "N2N_BRIDGE",
                bridge.trim_end().strip_suffix("login_shell -l").unwrap(),
            )
            .args(["/bin/sh", "-c", &fixture.replace("\r\n", "\n")])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn the_monitor_and_hooks_run_the_helper() {
        let script = script(LaunchPolicy::default(), &helper_path());
        let helper = helper_path();
        assert!(script.contains("exec '%s' event \\\"\\$@\\\"\\n"));
        assert!(script.contains(&format!("{helper} monitor ")));
        for agent in Agent::ALL {
            let spec = agent.adapter().launch;
            assert!(!spec.process.contains('\''));
            assert!(script.contains(&format!("'{}={}'", agent.command(), spec.process)));
        }
        assert!(!script.contains("perl"));
        assert!(!script.contains("@HELPER"));
        assert!(!script.contains("@SYSTEM_PATH@"));
        assert!(!script.contains("@PATH_BODY@"));
        assert!(!script.contains("@BASH_LOGIN@"));
        assert!(!script.contains("@CLIENTS@") && !script.contains("@ZSHENV@"));
    }

    #[test]
    fn bridge_registers_each_client_once_and_scopes_approval() {
        for selected in Agent::ALL {
            let script = script(
                LaunchPolicy {
                    auto_approve: Agent::ALL.map(|agent| agent == selected),
                    ..Default::default()
                },
                &helper_path(),
            );
            for agent in Agent::ALL {
                let name = agent.command();
                assert!(script.contains(&format!(r#"{name}) [ -z "#)));
                assert!(script.contains(&agent.adapter().resume.guard()));
                let key = format!("'BASH_FUNC_{name}%%=() {{\n");
                assert_eq!(script.matches(&key).count(), 1);
                let body = script
                    .split_once(&key)
                    .unwrap()
                    .1
                    .split_once("\n}'")
                    .unwrap()
                    .0;
                let expected = agent
                    .adapter()
                    .launch
                    .wrapper
                    .replace("@AUTO@", if agent == selected { "1" } else { "0" })
                    .replace("@HELPER@", &helper_path())
                    .replace("@ISOLATE_EXTENSIONS@", "0")
                    .replace("\r\n", "\n");
                let check = if cfg!(windows) {
                    "n2n_windows_path\n"
                } else {
                    ""
                };
                assert_eq!(
                    body,
                    format!(
                        "local -x PATH=\"{}\"\n{check}{expected}",
                        crate::cli::CLIENT_PATH
                    )
                );
                assert!(!body.contains('\''));
                let zsh = format!("\n{name}() {{\nemulate -L zsh\n{body}\n}}");
                assert_eq!(script.matches(&zsh).count(), 1);
            }
        }
    }
}
