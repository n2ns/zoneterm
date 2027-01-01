//! The usage command of the Antigravity CLI, which starts no conversation and spends no quota.
use super::{now, ready, start};
use n2n_protocol::usage::{Report, Window};
use serde_json::Value;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(45);

pub(super) fn query() -> Report {
    // The second form is for older versions.
    for args in [
        &["agy", "usage", "--json"][..],
        &["agy", "-p", "/usage", "--output-format", "json"],
    ] {
        let mut agy = match start(args, LIMIT) {
            Ok(started) => started.session,
            Err(failure) => return failure.into(),
        };
        let Ok(answer) = serde_json::from_slice::<Value>(&agy.output()) else {
            continue;
        };
        if let Some(windows) = parse(&answer) {
            return ready(now(), windows);
        }
        // Only the second form says why it failed.
        if signed_out(&answer) {
            return Report::SignedOut;
        }
    }
    Report::Failed
}

fn signed_out(answer: &Value) -> bool {
    answer["error"]
        .as_str()
        .is_some_and(|error| error.contains("authentication"))
}

/// The windows of every model group, the shorter one first.
fn parse(answer: &Value) -> Option<Vec<Window>> {
    let mut windows = Vec::new();
    for group in answer["command"]["data"]["groups"].as_array()? {
        let scope = group_name(group["name"].as_str().unwrap_or_default());
        let start = windows.len();
        for bucket in group["buckets"].as_array().into_iter().flatten() {
            let Some(remaining) = bucket["remaining_fraction"].as_f64() else {
                continue;
            };
            windows.push(Window {
                used: ((1. - remaining.clamp(0., 1.)) * 100.) as f32,
                minutes: bucket["window"].as_str().and_then(window_minutes),
                resets_at: bucket["reset_time"].as_str().and_then(super::time::parse),
                scope: scope.clone(),
            });
        }
        windows[start..].sort_by_key(|w| w.minutes.unwrap_or(u32::MAX));
    }
    Some(windows)
}

fn group_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("argon") {
        "Argon".into()
    } else if lower.contains("gemini") {
        "Gemini".into()
    } else if lower.contains("claude") || lower.contains("gpt") {
        "Claude/GPT".into()
    } else {
        name.trim_end_matches(" Models").into()
    }
}

fn window_minutes(window: &str) -> Option<u32> {
    match window {
        "weekly" => Some(7 * 1440),
        "daily" => Some(1440),
        _ => {
            let (count, unit) = window.split_at_checked(window.len().checked_sub(1)?)?;
            let unit = match unit {
                "m" => 1,
                "h" => 60,
                "d" => 1440,
                _ => return None,
            };
            count.parse::<u32>().ok()?.checked_mul(unit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_windows_of_each_group() {
        let answer = json!({ "command": { "data": { "groups": [
            { "name": "Gemini Models", "buckets": [
                { "window": "weekly", "remaining_fraction": 0.5 },
                { "window": "5h", "remaining_fraction": 0.25, "reset_time": "1970-01-01T01:00:00Z" },
            ]},
            { "name": "Claude and GPT models", "buckets": [{ "remaining_fraction": 1 }] },
        ]}}});
        let windows = parse(&answer).unwrap();
        assert_eq!(windows.len(), 3);
        assert_eq!((windows[0].used, windows[0].minutes), (75., Some(300)));
        assert_eq!(windows[0].resets_at, Some(3600));
        assert_eq!(windows[2].scope, "Claude/GPT");
        let error = json!({ "status": "ERROR", "error": "authentication failed or timed out" });
        assert_eq!(parse(&error), None);
        assert!(signed_out(&error));
    }
}
