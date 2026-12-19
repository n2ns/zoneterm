use crate::ai::adapter::{Adapter, ResumeSpec};
mod launch;
pub(crate) mod osc;
pub(crate) mod status;

pub(crate) static ADAPTER: Adapter = Adapter {
    command: "agy",
    label: "Antigravity",
    // https://antigravity.google/docs/cli/getting-started
    installer: r#"HOME="$work" install_script https://antigravity.google/cli/install.sh bash --dir "$HOME/.local/bin""#,
    resume: ResumeSpec::uuid(&["--conversation"]),
    launch: launch::LAUNCH,
    status: status::STATUS,
    saved_script: include_str!("saved.py"),
};
