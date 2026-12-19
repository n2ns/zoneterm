pub(crate) use super::identity::Owner;
pub(crate) use crate::ai::status::common_footer as footer;
use crate::ai::status::{Clear, StatusSpec, Turn};

// Codex can report running during startup. Only done confirms a successful turn.
pub(crate) const STATUS: StatusSpec = StatusSpec {
    source: crate::ai::status::Source::Owner,
    title_events: false,
    turn: Turn::ExplicitDone,
    clear: Clear::DismissApproval,
    ids: crate::ai::status::Ids::Turn,
    submit: crate::ai::status::Submit::Enter,
};

pub(crate) fn native_status(payload: &[u8]) -> Option<&'static str> {
    super::osc::decode(payload.strip_prefix(b"7501;")?)
}

pub(crate) fn display_title<'a>(title: &'a str, directory: &str) -> &'a str {
    if let Some((name, folder)) = title.rsplit_once(" | ")
        && directory.rsplit('/').next() == Some(folder)
    {
        name
    } else {
        title
    }
}

#[cfg(test)]
mod tests {
    use crate::Agent;

    #[test]
    fn only_codex_hides_the_exact_directory_suffix() {
        let title = "Fix login | app";
        for agent in Agent::ALL {
            let expected = if agent == Agent::Codex {
                "Fix login"
            } else {
                title
            };
            assert_eq!(agent.display_title(title, "/demo/app"), expected);
            assert_eq!(agent.display_title(title, "/demo/other"), title);
        }
    }
}
