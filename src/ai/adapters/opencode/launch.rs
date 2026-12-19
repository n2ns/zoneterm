use crate::ai::launch::LaunchSpec;

pub(crate) const LAUNCH: LaunchSpec = LaunchSpec {
    process: r"opencode(?:\.exe)?",
    store_env: &[
        "OPENCODE_DB",
        "XDG_DATA_HOME",
        "OPENCODE_CHANNEL",
        "OPENCODE_TEST_HOME",
    ],
    wrapper: include_str!("wrapper.sh"),
    zsh: false,
    asset: Some((
        "opencode/tui.ts",
        concat!(
            include_str!("../../foreground.ts"),
            "\n",
            include_str!("tui.ts")
        ),
    )),
    event: None,
    monitor: None,
};
