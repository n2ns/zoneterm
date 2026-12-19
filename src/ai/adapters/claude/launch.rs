use crate::ai::launch::LaunchSpec;

pub(crate) const LAUNCH: LaunchSpec = LaunchSpec {
    process: r"(?:claude(?:\.js)?|claude-code/cli\.js|claude/versions/[\d.]+)",
    store_env: &["CLAUDE_CONFIG_DIR"],
    wrapper: include_str!("wrapper.sh"),
    zsh: true,
    asset: Some(("claude/hooks/hooks.json", include_str!("hooks.json"))),
    event: Some(include_str!("event.pl")),
    monitor: None,
};
