use crate::ai::launch::LaunchSpec;

pub(crate) const LAUNCH: LaunchSpec = LaunchSpec {
    process: r"agy",
    store_env: &[
        "GEMINI_HOME",
        "ANTIGRAVITY_CONFIG_REL_DIR",
        "ANTIGRAVITY_APP_DATA_DIR",
        "ANTIGRAVITY_EXECUTABLE_DATA_DIR",
        "ANTIGRAVITY_SIDECAR_APP_DATA_DIR",
    ],
    wrapper: include_str!("wrapper.sh"),
    zsh: false,
    asset: Some(("agy.sh", include_str!("agy.sh"))),
    event: Some(include_str!("event.pl")),
    monitor: None,
};
