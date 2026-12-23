use crate::{Agent, host};
use std::time::Duration;

// Keep the user's PATH first. These extra locations apply only to discovery and CLI wrappers.
pub(crate) const CLIENT_PATH: &str = "$PATH:$HOME/.local/bin:$HOME/.opencode/bin";

// Use the same login environment as foreground.sh and pass CLI names as positional arguments.
const LOGIN: &str = r#"exec "${SHELL:-/bin/sh}" -ilc "$@""#;
const CHECK: &str = r#"
export PATH="@CLIENT_PATH@"
for name do
    # An alias or function of the same name hides the file from command -v.
    unalias "$name" 2>/dev/null
    unset -f "$name" 2>/dev/null
    executable=$(command -v "$name") || continue
    if [ -f "$executable" ] && [ -x "$executable" ]; then
        printf '\000n2n-cli:%s\000' "$name"
    fi
done
printf '\000n2n-probe-done\000'
"#;

/// A failed login must never look like a distribution with no CLIs.
pub fn probe(host: &str) -> Option<Vec<Agent>> {
    let check = CHECK.replace("@CLIENT_PATH@", CLIENT_PATH);
    let mut login = vec!["/bin/sh", "-c", LOGIN, "n2n-lookup", &check, "n2n-lookup"];
    login.extend(Agent::ALL.map(Agent::command));
    let output = if host::ssh::alias(host).is_some() {
        limited(host, "5", &login, Duration::from_secs(30))?
    } else {
        let mut command = host::command(host, "~")?;
        host::query(host::time_limit(&mut command, &["-k", "1", "5"]).args(login))?
    };
    let marker = b"\0n2n-probe-done\0";
    output
        .windows(marker.len())
        .any(|part| part == marker)
        .then(|| detected(&output))
}

/// The output of a command on an SSH host, which is stopped there after `seconds`.
fn limited(host: &str, seconds: &str, command: &[&str], timeout: Duration) -> Option<Vec<u8>> {
    let args = [&["time-limit", seconds], command].concat();
    host::run_helper(&host::Query::default(), host, &args, timeout).ok()?
}

pub fn installed(host: &str) -> Vec<Agent> {
    probe(host).unwrap_or_default()
}

/// Only compiled adapter metadata can reach the installer, never UI or project text.
pub fn install(host: &str, agent: Agent) -> bool {
    run_installer(host, agent, include_str!("cli/install.sh"))
}

fn run_installer(host: &str, agent: Agent, script: &str) -> bool {
    let script = script
        .replace("@INSTALL@", agent.installer())
        .replace("\r\n", "\n")
        .replace("@CLIENT_PATH@", CLIENT_PATH);
    let install = [
        "/bin/sh",
        "-c",
        r#"exec "${SHELL:-/bin/sh}" -ilc 'exec /bin/bash -c "$@"' n2n-install "$@""#,
        "n2n-install",
        &script,
        "n2n-installer",
        agent.command(),
    ];
    let timeout = Duration::from_secs(630);
    let output = if host::ssh::alias(host).is_some() {
        limited(host, "600", &install, timeout)
    } else {
        host::command(host, "~").and_then(|mut command| {
            if cfg!(windows) {
                // Vendor scripts must not find a terminal to ask in.
                command.args(["/usr/bin/setsid", "--wait"]);
            }
            host::time_limit(&mut command, &["-k", "10", "600"]).args(install);
            let output = host::Query::default().run_for(&mut command, timeout).ok()?;
            output.status.success().then_some(output.stdout)
        })
    };
    output.is_some_and(|output| output.ends_with(b"\0n2n-installed\0"))
}

fn detected(stdout: &[u8]) -> Vec<Agent> {
    // Login scripts may print banners. Match complete markers once each in menu order.
    Agent::ALL
        .into_iter()
        .filter(|agent| {
            let marker = format!("\0n2n-cli:{}\0", agent.command());
            stdout.windows(marker.len()).any(|s| s == marker.as_bytes())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(windows, ignore = "requires WSL")]
    fn installer_uses_adapter_arguments_without_accessing_the_network() {
        let host = crate::host::default_host().unwrap();
        // Substitute the download in a disposable home after the login shell starts.
        let fixture = include_str!("cli/fixture.sh");
        let body = include_str!("cli/install.sh").replace("curl -q", "fixture_download -q");
        assert!(body.contains("fixture_download -q"));
        let script = |status| format!("{fixture}\ndownload_status={status}\n(\n{body}\n)");
        for agent in Agent::ALL {
            assert!(run_installer(&host, agent, &script(0)), "{agent:?}");
        }
        assert!(!run_installer(&host, Agent::Claude, &script(18)));
        assert!(!run_installer(&host, Agent::Pi, &script(2)));
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires WSL"]
    fn aliases_and_functions_do_not_hide_an_installed_cli() {
        let host = crate::host::default_host().unwrap();
        let check = CHECK.replace("@CLIENT_PATH@", "$dir");
        let script = format!(
            r#"dir=$(mktemp -d)
trap '/usr/bin/rm -rf -- "$dir"' EXIT
for name in claude codex; do printf '#!/bin/sh\n' > "$dir/$name"; done
/usr/bin/chmod +x "$dir/claude" "$dir/codex"
shopt -s expand_aliases
alias claude='claude --model opus' pi='pi --help'
codex() {{ command codex "$@"; }}
{check}"#
        );
        let output = crate::host::command(&host, "/")
            .unwrap()
            .args(["/bin/bash", "--noprofile", "--norc", "-c", &script, "sh"])
            .args(Agent::ALL.map(Agent::command))
            .output()
            .unwrap();
        // An alias alone is not an installed CLI.
        assert_eq!(detected(&output.stdout), [Agent::Codex, Agent::Claude]);
    }

    #[test]
    fn shows_only_detected_commands_in_menu_order() {
        let output = b"codex pi\n\0n2n-cli:opencode\0\0n2n-cli:agy\0\0n2n-cli:claude\0\0n2n-cli:agy\0\0n2n-cli:pi2\0";
        assert_eq!(
            detected(output),
            [Agent::Claude, Agent::Antigravity, Agent::OpenCode]
        );
        assert!(detected(b"opencode\n\0n2n-cli:opencode-cli\0").is_empty());
        assert!(detected(b"n2n-cli:codex\n\0n2n-cli:pi").is_empty());
        assert!(detected(b"").is_empty());
    }

    #[test]
    fn ignores_invalid_distributions() {
        assert!(installed("--shutdown").is_empty());
        assert!(installed("").is_empty());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn probes_the_local_login_shell_within_the_time_limit() {
        assert!(probe(crate::host::TEST_HOST).is_some());
    }
}
