use crate::ai::launch::LaunchSpec;

pub(crate) const LAUNCH: LaunchSpec = LaunchSpec {
    process: r"(?:pi(?:\.js)?|pi-coding-agent/dist/(?:bundle/)?cli\.js)",
    store_env: &["PI_CODING_AGENT_DIR"],
    wrapper: include_str!("wrapper.sh"),
    zsh: false,
    asset: Some((
        "pi.ts",
        concat!(
            include_str!("../../foreground.ts"),
            "\n",
            include_str!("pi.ts")
        ),
    )),
    event: None,
    monitor: None,
};
