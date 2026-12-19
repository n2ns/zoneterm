use crate::ai::launch::{LaunchSpec, Monitor};

pub(crate) const LAUNCH: LaunchSpec = LaunchSpec {
    process: r"codex(?:\.js|-[^/]*-linux-[^/]*)?",
    store_env: &["CODEX_HOME"],
    wrapper: include_str!("wrapper.sh"),
    zsh: true,
    asset: None,
    event: Some(include_str!("event.pl")),
    monitor: Some(Monitor {
        functions: include_str!("codex.pl"),
        poll: r#"codex_owner($agent eq "codex" ? $pid : 0) if $check;"#,
        state_file: "codex.id",
    }),
};
