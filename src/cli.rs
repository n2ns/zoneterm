use crate::Agent;
use std::time::Duration;

// Keep the user's PATH first. These extra locations apply only to discovery and CLI wrappers.
pub(crate) const CLIENT_PATH: &str = "$PATH:$HOME/.local/bin:$HOME/.opencode/bin";

// Use the same login environment as foreground.sh and pass CLI names as positional arguments.
const LOGIN: &str = r#"exec /usr/bin/timeout -k 1 5 "${SHELL:-/bin/sh}" -ilc "$@""#;
const CHECK: &str = r#"
export PATH="@CLIENT_PATH@"
for name do
    executable=$(command -v "$name") || continue
    if [ -f "$executable" ] && [ -x "$executable" ]; then
        printf '\000n2n-cli:%s\000' "$name"
    fi
done
printf '\000n2n-probe-done\000'
"#;

/// A failed login must never look like a distribution with no CLIs.
pub fn probe(distro: &str) -> Option<Vec<Agent>> {
    let mut command = crate::wsl::command(distro, "~")?;
    let check = CHECK.replace("@CLIENT_PATH@", CLIENT_PATH);
    let output = crate::wsl::query(
        command
            .args(["/bin/sh", "-c", LOGIN, "n2n-lookup", &check, "n2n-lookup"])
            .args(Agent::ALL.map(Agent::command)),
    )?;
    let marker = b"\0n2n-probe-done\0";
    output
        .windows(marker.len())
        .any(|part| part == marker)
        .then(|| detected(&output))
}

pub fn installed(distro: &str) -> Vec<Agent> {
    probe(distro).unwrap_or_default()
}

/// Only compiled adapter metadata can reach the installer, never UI or project text.
pub fn install(distro: &str, agent: Agent) -> bool {
    run_installer(distro, agent, include_str!("cli/install.sh"))
}

fn run_installer(distro: &str, agent: Agent, script: &str) -> bool {
    let Some(mut command) = crate::wsl::command(distro, "~") else {
        return false;
    };
    let script = script
        .replace("@INSTALL@", agent.installer())
        .replace("\r\n", "\n")
        .replace("@CLIENT_PATH@", CLIENT_PATH);
    command.args([
        "/usr/bin/setsid",
        "--wait",
        "/usr/bin/timeout",
        "-k",
        "10",
        "600",
        "/bin/sh",
        "-c",
        r#"exec "${SHELL:-/bin/sh}" -ilc 'exec /bin/bash -c "$@"' n2n-install "$@""#,
        "n2n-install",
        &script,
        "n2n-installer",
        agent.command(),
    ]);
    crate::wsl::Query::default()
        .run_for(&mut command, Duration::from_secs(630))
        .is_ok_and(|out| out.status.success() && out.stdout.ends_with(b"\0n2n-installed\0"))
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
    #[ignore = "requires WSL"]
    fn installer_uses_adapter_arguments_without_accessing_the_network() {
        let distro = crate::wsl::default_distro().unwrap();
        // Substitute the download in a disposable home after the login shell starts.
        let fixture = include_str!("cli/fixture.sh");
        let body = include_str!("cli/install.sh").replace("curl -q", "fixture_download -q");
        assert!(body.contains("fixture_download -q"));
        let script = |status| format!("{fixture}\ndownload_status={status}\n(\n{body}\n)");
        for agent in Agent::ALL {
            assert!(run_installer(&distro, agent, &script(0)), "{agent:?}");
        }
        assert!(!run_installer(&distro, Agent::Claude, &script(18)));
        assert!(!run_installer(&distro, Agent::Pi, &script(2)));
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
}
