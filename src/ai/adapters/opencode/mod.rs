use crate::ai::adapter::{Adapter, ResumeSpec};
mod identity;
mod launch;
pub(crate) mod status;

pub(crate) static ADAPTER: Adapter = Adapter {
    command: "opencode",
    label: "OpenCode",
    // https://opencode.ai/terminal
    installer: include_str!("install.sh"),
    resume: ResumeSpec {
        creates_missing: true,
        validate: identity::valid_id,
        args: &["--session"],
        id_prefix: "",
    },
    launch: launch::LAUNCH,
    status: status::STATUS,
    saved_script: include_str!("saved.py"),
};
