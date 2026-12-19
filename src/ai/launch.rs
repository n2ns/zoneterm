//! Assemble one shell bridge per PTY using only compiled adapter data and policy bits.
use super::{Agent, LaunchPolicy, SessionId, adapter::ResumeSpec};
use std::io;

#[derive(Clone)]
pub enum Launch {
    New(Agent),
    Resume(Agent, SessionId),
    Restore(Agent, SessionId),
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
            Self::New(agent) => return Ok(vec![mode.into(), agent.command().into()]),
            Self::Resume(agent, id) | Self::Restore(agent, id) => (*agent, id),
        };
        let mut args = vec![mode.into(), agent.command().into()];
        if restore {
            args.push(directory.into());
        }
        if !restore && agent.requires_verified_resume() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "client requires verified recovery",
            ));
        }
        agent.adapter().resume.append_to(&mut args, id)?;
        Ok(args)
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
    pub wrapper: &'static str,
    /// The wrapper also parses and runs in zsh.
    pub zsh: bool,
    pub asset: Option<(&'static str, &'static str)>,
    pub event: Option<&'static str>,
    pub monitor: Option<Monitor>,
}

#[derive(Clone, Copy)]
pub(crate) struct Monitor {
    pub functions: &'static str,
    pub poll: &'static str,
    pub state_file: &'static str,
}

// The child gets compiled shell code through WSLENV. Paths and IDs stay in "$@".
// Expand once, then remove the source from the environment before any subprocess runs.
pub(crate) const BOOTSTRAP: &str = r#"eval "${N2N_BRIDGE:?missing N2N bridge}""#;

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

pub(super) fn script(policy: LaunchPolicy) -> String {
    let mut wrappers = Vec::new();
    let mut zsh = Vec::new();
    for (name, body) in HELPERS {
        wrappers.push(bash_function(name, body));
        zsh.push(zsh_function(name, body));
    }
    let mut assets = Vec::new();
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    let mut handlers = Vec::new();
    let mut processes = Vec::new();
    let mut monitors = Vec::new();
    let mut polls = Vec::new();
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
        let body = format!(
            "local -x PATH=\"{}\"\n{}",
            crate::cli::CLIENT_PATH,
            spec.wrapper
                .replace("@AUTO@", auto)
                .replace("@HELPER@", &crate::host::helper_command())
        );
        wrappers.push(bash_function(name, &body));
        if spec.zsh {
            zsh.push(zsh_function(name, &body));
        }
        processes.push(format!(
            r#"return "{name}" if $name =~ m{{(?:^|/){}$}};"#,
            spec.process
        ));
        if let Some((path, contents)) = spec.asset {
            files.push(path);
            if let Some((dir, _)) = path.rsplit_once('/') {
                assets.push(format!(r#"mkdir -p "$n2n_dir/{dir}" || return 1"#));
                dirs.extend(path.rmatch_indices('/').map(|(i, _)| &path[..i]));
            }
            assets.push(format!(
                "cat > \"$n2n_dir/{path}\" <<'N2N_ASSET'\n{contents}\nN2N_ASSET"
            ));
        }
        if let Some(handler) = spec.event {
            let branch = if handlers.is_empty() { "if" } else { "elsif" };
            handlers.push(format!("{branch} ($agent eq \"{name}\") {{\n{handler}\n}}"));
        }
        if let Some(monitor) = spec.monitor {
            files.push(monitor.state_file);
            monitors.push(monitor.functions);
            polls.push(monitor.poll);
        }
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
    let events = include_str!("event.pl")
        .replace("@HANDLERS@", &handlers.join("\n"))
        .replace("@PROC@", crate::host::PROCESS_INFO);
    let zshenv = include_str!("../integration/zshenv.zsh").replace("@FUNCTIONS@", &zsh.join("\n"));
    include_str!("../foreground.sh")
        .replace("@FILES@", &files.join(" "))
        .replace("@DIRS@", &dirs.join(" "))
        .replace("@PROCESSES@", &processes.join("\n"))
        .replace("@POLL@", &polls.join("\n"))
        .replace("@RESTORE@", &guards.join("\n"))
        .replace("@MONITORS@", &monitors.join("\n"))
        .replace("@PROC@", crate::host::PROCESS_INFO)
        .replace("@WRAPPERS@", &wrappers.join(" \\\n"))
        .replace("@ZSHENV@", &zshenv)
        .replace(
            "@ISOLATE_EXTENSIONS@",
            if policy.isolate_extensions { "1" } else { "0" },
        )
        .replace("@EVENT@", &events)
        .replace("@ASSETS@", &assets.join("\n"))
        .replace("\r\n", "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let mut cmd = crate::host::command("Ubuntu_26", "/").unwrap();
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
    fn process_details_fit_in_the_single_quoted_monitor() {
        assert!(!crate::host::PROCESS_INFO.contains('\''));
        let script = script(LaunchPolicy::default());
        for name in [
            "proc_args",
            "proc_cwd",
            "proc_stat",
            "proc_held_files",
            "proc_tty_name",
        ] {
            // One copy in the monitor and one in the event script.
            assert_eq!(
                script.matches(&format!("sub {name} {{")).count(),
                2,
                "{name}"
            );
        }
        assert!(!script.contains("@PROC@") && !script.contains("@ZSHENV@"));
    }

    #[test]
    fn bridge_registers_each_client_once_and_scopes_approval() {
        for selected in Agent::ALL {
            let script = script(LaunchPolicy {
                auto_approve: Agent::ALL.map(|agent| agent == selected),
                isolate_extensions: false,
            });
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
                    .replace("@HELPER@", &crate::host::helper_command())
                    .replace("@ISOLATE_EXTENSIONS@", "0")
                    .replace("\r\n", "\n");
                assert_eq!(
                    body,
                    format!("local -x PATH=\"{}\"\n{expected}", crate::cli::CLIENT_PATH)
                );
                assert!(!body.contains('\''));
                let zsh = format!("\n{name}() {{\nemulate -L zsh\n{body}\n}}");
                assert_eq!(
                    script.matches(&zsh).count(),
                    usize::from(agent.adapter().launch.zsh)
                );
            }
        }
    }
}
