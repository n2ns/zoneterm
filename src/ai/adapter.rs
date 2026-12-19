use super::{launch::LaunchSpec, status::StatusSpec};

/// The immutable parts of a client. Runtime state belongs to a single PTY.
pub(crate) struct Adapter {
    pub command: &'static str,
    pub label: &'static str,
    pub installer: &'static str,
    pub resume: ResumeSpec,
    pub launch: LaunchSpec,
    pub status: StatusSpec,
    pub saved_script: &'static str,
}

/// Fixed arguments precede a single final ID argument, optionally joined to a flag.
pub(crate) struct ResumeSpec {
    /// The CLI would create a new conversation when a requested key is missing.
    pub creates_missing: bool,
    pub validate: fn(&str) -> bool,
    pub args: &'static [&'static str],
    pub id_prefix: &'static str,
}

impl ResumeSpec {
    pub const fn uuid(args: &'static [&'static str]) -> Self {
        Self {
            creates_missing: false,
            validate: super::session_id::canonical_uuid,
            args,
            id_prefix: "",
        }
    }
}
