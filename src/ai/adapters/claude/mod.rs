use crate::ai::adapter::{Adapter, ResumeSpec};
mod launch;
pub(crate) mod status;

pub(crate) static ADAPTER: Adapter = Adapter {
    command: "claude",
    label: "Claude Code",
    // https://code.claude.com/docs/en/setup
    installer: "install_script https://claude.ai/install.sh bash",
    resume: ResumeSpec::uuid(&["--resume"]),
    launch: launch::LAUNCH,
    status: status::STATUS,
    saved_script: include_str!("saved.py"),
};
