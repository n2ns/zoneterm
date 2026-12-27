use crate::ai::launch::LaunchSpec;

pub(crate) const LAUNCH: LaunchSpec = LaunchSpec {
    process: r"codex(?:\.js|-[^/]*-linux-[^/]*)?",
    store_env: &["CODEX_HOME"],
    wrapper: include_str!("wrapper.sh"),
    asset: None,
    state_file: Some("codex.id"),
};
