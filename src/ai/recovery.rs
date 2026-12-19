//! Read-only session verification shared by startup and idle hibernation.
use crate::{Agent, SessionId, host};
use std::process::Command;

/// A hibernation candidate also needs an idle foreground process owned by its launcher.
pub fn check_session(
    host: &str,
    cwd: &str,
    agent: Agent,
    id: &SessionId,
    query: &host::Query,
    launcher: Option<u32>,
) -> bool {
    let Some(mut cmd) = probe(host, cwd, agent, id, launcher) else {
        return false;
    };
    query.run(&mut cmd).is_ok_and(|out| out.status.success())
}

fn probe(
    host: &str,
    cwd: &str,
    agent: Agent,
    id: &SessionId,
    launcher: Option<u32>,
) -> Option<Command> {
    if !id.valid_for(agent) || !cwd.starts_with('/') {
        return None;
    }
    let mut cmd = host::command(host, cwd)?;
    let adapter = agent.adapter();
    let script = [
        include_str!("saved.py"),
        adapter.saved_script,
        include_str!("check.py"),
    ]
    .join("\n");
    host::time_limit(&mut cmd, &["6"])
        .args(["/usr/bin/python3", "-I", "-c"])
        .arg(script)
        .arg(adapter.command)
        .arg(id.as_str())
        .arg(cwd)
        // Pass only names. The login shell rechecks this same list after loading profiles.
        .arg(adapter.launch.store_env.join(" "));
    if let Some(pid) = launcher {
        cmd.arg(pid.to_string());
    }
    Some(cmd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_probes_use_the_adapters_store_guards_and_preserve_argument_boundaries() {
        let cwd = "/home/demo/my project";
        let id = SessionId::parse(Agent::Codex, "00000000-0000-0000-0000-000000000005").unwrap();
        let invalid: SessionId = serde_json::from_str(r#""ses_abc""#).unwrap();
        for agent in super::super::session_id::UUID_CLIENTS {
            let keys = agent.adapter().launch.store_env.join(" ");
            for launcher in [None, Some(123)] {
                assert!(probe(crate::host::TEST_HOST, cwd, agent, &invalid, launcher).is_none());
                let cmd = probe(crate::host::TEST_HOST, cwd, agent, &id, launcher).unwrap();
                let mut args = cmd
                    .get_args()
                    .map(|a| a.to_str().unwrap())
                    .collect::<Vec<_>>();
                if launcher.is_some() {
                    assert_eq!(args.pop(), Some("123"));
                }
                assert!(args.ends_with(&[agent.command(), id.as_str(), cwd, &keys]));
            }
        }
    }
}
