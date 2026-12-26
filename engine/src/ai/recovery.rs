//! Read-only session verification shared by startup and idle hibernation.
use crate::{
    Agent, SessionId,
    host::{self, Host},
};

/// Whether the session's resume records are in place for `cwd`. A hibernation candidate also
/// needs an idle foreground process owned by its launcher. See
/// `host::check_session` for errors.
pub fn check_session(
    host: &Host,
    cwd: &str,
    agent: Agent,
    id: &SessionId,
    query: &host::Query,
    launcher: Option<u32>,
) -> std::io::Result<bool> {
    if !id.valid_for(agent) || !cwd.starts_with('/') {
        return Ok(false);
    }
    let adapter = agent.adapter();
    // Pass only names. The login shell rechecks this same list after loading profiles.
    host::check_session(
        query,
        host,
        adapter.command,
        id.as_str(),
        cwd,
        adapter.launch.store_env,
        launcher,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_ids_and_relative_directories_are_refused_without_a_check() {
        let id = SessionId::parse(Agent::Codex, "00000000-0000-0000-0000-000000000005").unwrap();
        let invalid: SessionId = serde_json::from_str(r#""ses_abc""#).unwrap();
        // No host is named, so a check that went ahead would fail on the host instead.
        let query = host::Query::default();
        for launcher in [None, Some(123)] {
            assert!(
                !check_session(
                    &Host::default(),
                    "/home/demo",
                    Agent::Codex,
                    &invalid,
                    &query,
                    launcher
                )
                .unwrap()
            );
            assert!(
                !check_session(
                    &Host::default(),
                    "home/demo",
                    Agent::Codex,
                    &id,
                    &query,
                    launcher
                )
                .unwrap()
            );
        }
    }
}
