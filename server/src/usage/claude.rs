//! Claude Code answers a local `get_usage` request and keeps the values in the info file of
//! the account. The request only checks the answer. What is shown comes from that file.
use super::{client_dir, now, ready, start, time};
use n2n_protocol::usage::{Report, Window};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(30);
/// Claude Code keeps the values indefinitely. Older ones are not shown.
const MAX_AGE: u64 = 24 * 60 * 60;
/// How far a fetch time may be in the future, and how long before the query it may be.
const TOLERANCE: u64 = 120;
/// Only user settings are read, no session is saved, and no hook or MCP server starts.
const ARGS: [&str; 13] = [
    "claude",
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--no-session-persistence",
    "--setting-sources",
    "user",
    "--strict-mcp-config",
    "--settings",
    r#"{"disableAllHooks":true}"#,
];

pub(super) fn query(max_age: u64) -> Report {
    let config = match start(&["claude"], super::SHELL_LIMIT) {
        Ok(shell) => shell.claude_config_dir,
        Err(failure) => return failure.into(),
    };
    let info = info_file(&config);
    // Claude Code, another window or another tool may have asked a moment ago.
    if let Some((checked_at, windows)) = info.as_ref().and_then(read_cache)
        && now().saturating_sub(checked_at) < max_age
    {
        return ready(checked_at, windows);
    }
    let began = now();
    let mut claude = match start(&ARGS, LIMIT) {
        Ok(started) => started.session,
        Err(failure) => return failure.into(),
    };
    // Without `skip_behaviors` Claude Code reads every transcript of the last week.
    let request = json!({
        "type": "control_request",
        "request_id": "n2n-usage",
        "request": { "subtype": "get_usage", "skip_behaviors": true },
    });
    let Some(answer) = claude.send(&request).and_then(|()| {
        claude.answer(|message| {
            (message["type"] == "control_response"
                && message["response"]["request_id"] == "n2n-usage")
                .then(|| message["response"].clone())
        })
    }) else {
        return Report::Failed;
    };
    drop(claude);
    if answer["subtype"] != "success" || !answer["response"]["behaviors"].is_null() {
        return Report::Outdated;
    }
    if answer["response"]["rate_limits_available"] == false {
        return Report::NoLimits;
    }
    match info.as_ref().and_then(read_cache) {
        Some((checked_at, windows)) if checked_at + TOLERANCE >= began => {
            ready(checked_at, windows)
        }
        _ => Report::Failed,
    }
}

/// `~/.claude.json`, or `.claude.json` in `CLAUDE_CONFIG_DIR`.
fn info_file(config: &str) -> Option<PathBuf> {
    Some(client_dir(config, "")?.join(".claude.json"))
}

fn read_cache(path: &PathBuf) -> Option<(u64, Vec<Window>)> {
    parse_cache(
        &serde_json::from_slice(&std::fs::read(path).ok()?).ok()?,
        now(),
    )
}

/// The values of the signed-in account, if they are recent.
fn parse_cache(info: &Value, now: u64) -> Option<(u64, Vec<Window>)> {
    let cache = &info["cachedUsageUtilization"];
    let owner = info["oauthAccount"]["accountUuid"].as_str()?;
    if owner.is_empty() || cache["accountUuid"] != owner {
        return None;
    }
    let checked_at = (cache["fetchedAtMs"].as_f64()? / 1000.) as u64;
    if now.saturating_sub(checked_at) >= MAX_AGE || checked_at > now + TOLERANCE {
        return None;
    }
    Some((checked_at, windows(&cache["utilization"])))
}

fn window(percent: &Value, minutes: Option<u32>, resets: &Value, scope: &str) -> Option<Window> {
    Some(Window {
        used: percent.as_f64()?.clamp(0., 100.) as f32,
        minutes,
        resets_at: resets.as_str().and_then(time::parse),
        scope: scope.into(),
    })
}

/// `limits` lists every window. `five_hour` and `seven_day` are the older form.
fn windows(usage: &Value) -> Vec<Window> {
    const SESSION: u32 = 300;
    const WEEK: u32 = 7 * 1440;
    if let Some(limits) = usage.get("limits") {
        return limits
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|limit| {
                let minutes = match limit["kind"].as_str().unwrap_or_default() {
                    "session" => Some(SESSION),
                    kind if kind.starts_with("weekly") => Some(WEEK),
                    _ => None,
                };
                let scope = &limit["scope"];
                let model = scope["model"]["display_name"].as_str();
                // A limit of anything else than a model is never a general one.
                if model.is_none()
                    && scope
                        .as_object()
                        .is_some_and(|s| s.values().any(|v| !v.is_null()))
                {
                    return None;
                }
                window(
                    &limit["percent"],
                    minutes,
                    &limit["resets_at"],
                    model.unwrap_or_default(),
                )
            })
            .collect();
    }
    [("five_hour", SESSION), ("seven_day", WEEK)]
        .into_iter()
        .filter_map(|(key, minutes)| {
            let value = &usage[key];
            window(
                &value["utilization"],
                Some(minutes),
                &value["resets_at"],
                "",
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_values_of_the_signed_in_account() {
        let mut info = json!({
            "oauthAccount": { "accountUuid": "a" },
            "cachedUsageUtilization": {
                "accountUuid": "a",
                "fetchedAtMs": 1_000_000,
                "utilization": { "limits": [
                    { "kind": "session", "percent": 40, "resets_at": null },
                    { "kind": "weekly_scoped", "percent": 3, "scope": { "model": { "display_name": "M" } } },
                    { "kind": "weekly_scoped", "percent": 3, "scope": { "surface": "web" } },
                ]},
            },
        });
        let (checked_at, windows) = parse_cache(&info, 1_010).unwrap();
        assert_eq!(checked_at, 1_000);
        assert_eq!(windows.len(), 2);
        assert_eq!((windows[0].used, windows[0].minutes), (40., Some(300)));
        assert_eq!(windows[1].scope, "M");
        assert_eq!(parse_cache(&info, 1_000 + MAX_AGE), None);
        info["oauthAccount"]["accountUuid"] = "b".into();
        assert_eq!(parse_cache(&info, 1_010), None);
    }
}
