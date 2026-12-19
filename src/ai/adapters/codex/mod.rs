use crate::ai::adapter::{Adapter, ResumeSpec};
pub(crate) mod identity;
mod launch;
pub(crate) mod osc;
pub(crate) mod status;

pub(crate) static ADAPTER: Adapter = Adapter {
    command: "codex",
    label: "Codex",
    // https://developers.openai.com/codex/cli/
    installer: "CODEX_NON_INTERACTIVE=1 install_script https://chatgpt.com/codex/install.sh sh",
    resume: ResumeSpec::uuid(&["resume"]),
    launch: launch::LAUNCH,
    status: status::STATUS,
    saved_script: include_str!("saved.py"),
};
