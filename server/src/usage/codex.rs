//! The app server of Codex, asked for the rate limits of its account.
use super::{client_dir, history::History, now, ready, start, store::Asked};
use n2n_protocol::usage::{Report, Window};
use serde_json::{Value, json};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(20);

/// What the newest session record says about the limits.
pub(super) fn recorded(history: &History) -> Option<Asked> {
    let week = history.weeks.iter().max_by_key(|w| w.seen)?;
    let windows = week.limits.iter().map(|(used, minutes, resets_at)| Window {
        used: used.clamp(0., 100.) as f32,
        minutes: Some(*minutes),
        resets_at: Some(*resets_at),
        scope: String::new(),
    });
    Some(Asked {
        report: ready(week.seen, windows.collect()),
        plan: Some(week.plan.clone()),
    })
}

pub(super) fn query() -> Asked {
    let home = match start(&["codex"], super::SHELL_LIMIT) {
        Ok(shell) => shell.codex_home,
        Err(failure) => return Report::from(failure).into(),
    };
    // Only whether the file exists. Without it nothing is started, so no keychain prompts.
    if client_dir(&home, ".codex").is_none_or(|dir| !dir.join("auth.json").exists()) {
        return Report::SignedOut.into();
    }
    let mut codex = match start(&["codex", "app-server"], LIMIT) {
        Ok(started) => started.session,
        Err(failure) => return Report::from(failure).into(),
    };
    let response = |codex: &mut super::Session, id: u64| {
        codex.answer(|message| {
            (message["id"] == id && message.get("method").is_none()).then(|| message.clone())
        })
    };
    let initialize = json!({
        "id": 1,
        "method": "initialize",
        "params": { "clientInfo": { "name": n2n_protocol::APP_ID, "version": env!("CARGO_PKG_VERSION") } },
    });
    let answer = codex
        .send(&initialize)
        .and_then(|()| response(&mut codex, 1))
        .and_then(|_| codex.send(&json!({ "method": "initialized" })))
        .and_then(|()| codex.send(&json!({ "id": 2, "method": "account/rateLimits/read" })))
        .and_then(|()| response(&mut codex, 2));
    match answer {
        Some(answer) => Asked {
            report: parse(&answer),
            plan: limits(&answer)["planType"].as_str().map(str::to_owned),
        },
        None => Report::Failed.into(),
    }
}

fn limits(answer: &Value) -> &Value {
    let result = &answer["result"];
    let by_id = &result["rateLimitsByLimitId"]["codex"];
    if by_id.is_object() {
        by_id
    } else {
        &result["rateLimits"]
    }
}

fn parse(answer: &Value) -> Report {
    if let Some(message) = answer["error"]["message"].as_str() {
        let message = message.to_ascii_lowercase();
        return if message.contains("authenticat") || message.contains("unauthorized") {
            Report::SignedOut
        } else {
            Report::Failed
        };
    }
    let limits = limits(answer);
    let windows = ["primary", "secondary"]
        .into_iter()
        .filter_map(|key| {
            let window = &limits[key];
            Some(Window {
                used: window["usedPercent"].as_f64()?.clamp(0., 100.) as f32,
                minutes: window["windowDurationMins"]
                    .as_u64()
                    .and_then(|m| m.try_into().ok()),
                resets_at: window["resetsAt"].as_u64(),
                scope: String::new(),
            })
        })
        .collect();
    ready(now(), windows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_windows_and_recognizes_a_missing_sign_in() {
        let answer = json!({ "id": 2, "result": { "rateLimits": {
            "primary": { "usedPercent": 55, "windowDurationMins": 300 },
            "secondary": { "usedPercent": 7, "windowDurationMins": 10080 },
        }}});
        let Report::Ready { windows, .. } = parse(&answer) else {
            panic!("no windows");
        };
        assert_eq!((windows[0].used, windows[1].minutes), (55., Some(10080)));
        let error = json!({ "id": 2, "error": { "message": "401 Unauthorized" } });
        assert_eq!(parse(&error), Report::SignedOut);
    }
}
