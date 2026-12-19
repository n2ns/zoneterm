use crate::ai::adapter::{Adapter, ResumeSpec};
mod launch;
pub(crate) mod status;

pub(crate) static ADAPTER: Adapter = Adapter {
    command: "pi",
    label: "Pi",
    // https://github.com/earendil-works/pi/releases
    installer: include_str!("install.sh"),
    resume: ResumeSpec::uuid(&["--session"]),
    launch: launch::LAUNCH,
    status: status::STATUS,
    saved_script: include_str!("saved.py"),
};
