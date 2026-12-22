//! Short-lived adapter for native client events from hooks and status commands. Never save
//! prompt or response data.
use crate::{monitor, proc};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

/// Perl's truth: missing, `null`, `false`, `0`, `""` and `"0"` are false.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty() && s != "0",
        Some(_) => true,
    }
}

/// A scalar as Perl prints it. References are never IDs or titles here.
fn scalar(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(true) => Some("1".into()),
        Value::Bool(false) => Some(String::new()),
        _ => None,
    }
}

/// A string or number, which Perl's `!ref` accepts, or `""` for a missing value. JSON booleans
/// are references in Perl.
fn plain(value: Option<&Value>) -> Option<String> {
    match value {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(_) | Value::Number(_)) => scalar(value),
        Some(_) => None,
    }
}

fn first_line(text: &str) -> String {
    let line: String = text.chars().take(128).collect();
    line.split(['\r', '\n']).next().unwrap_or("").to_owned()
}

/// What a handler makes of an event: the status, the preview and any extra report.
#[derive(Debug, Default, PartialEq)]
struct Event {
    status: String,
    preview: String,
    correlation: String,
    extra: String,
}

// Hooks run in separate processes. Only opaque, session-scoped keys enter the
// signed report. serde_json's default maps serialize keys in sorted order.
fn correlation(data: &serde_json::Map<String, Value>, id: &str, status: &str) -> String {
    fn digest(id: &str, value: impl serde::Serialize) -> Option<String> {
        let mut hash = Sha256::new();
        hash.update(id.as_bytes());
        hash.update(serde_json::to_vec(&value).ok()?);
        Some(STANDARD.encode(hash.finalize()))
    }
    let key = |field: &str| {
        data.get(field)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .and_then(|s| digest(id, s))
            .unwrap_or_default()
    };
    let fingerprint = || {
        let name = data.get("tool_name")?.as_str().filter(|s| !s.is_empty())?;
        let input = data.get("tool_input")?.as_object()?;
        digest(id, (name, input))
    };
    match status {
        "running" | "clear" | "failed" => {
            let prompt = key("prompt_id");
            if prompt.is_empty() {
                return String::new();
            }
            format!(";{prompt}")
        }
        "pre_tool" => format!(
            ";{};{}",
            key("tool_use_id"),
            fingerprint().unwrap_or_default()
        ),
        "approval" => format!(";{}", fingerprint().unwrap_or_default()),
        "post_tool" => format!(";{}", key("tool_use_id")),
        _ => String::new(),
    }
}

fn claude(data: &serde_json::Map<String, Value>, id: &str) -> Option<Event> {
    let subagent = truthy(data.get("agent_id"));
    let status = match data.get("hook_event_name").and_then(Value::as_str)? {
        // The dialog blocks the terminal. Other subagent events say nothing about this turn.
        "PermissionRequest" if subagent && !id.is_empty() => "subagent",
        _ if subagent => return None,
        "SessionStart" if data.get("source").and_then(Value::as_str) == Some("compact") => {
            "compact"
        }
        "SessionStart" => "start",
        "SessionEnd" if !id.is_empty() => "end",
        "UserPromptSubmit" => "running",
        "PreToolUse" if !id.is_empty() => "pre_tool",
        "PostToolUse" | "PostToolUseFailure" if !id.is_empty() => "post_tool",
        "PostToolBatch" if !id.is_empty() => "batch",
        "PermissionRequest" if !id.is_empty() => "approval",
        "PermissionRequest" => "waiting",
        "Stop" => "done",
        "StopFailure" => "failed",
        "Interrupt" => "clear",
        _ => return None,
    };
    // Only expose an explicit question, never arbitrary tool arguments or commands.
    let message = match status {
        "done" => plain(data.get("last_assistant_message")),
        "approval" if data.get("tool_name").and_then(Value::as_str) == Some("AskUserQuestion") => {
            data.get("tool_input")
                .and_then(|input| input.pointer("/questions/0/question"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        }
        _ => None,
    };
    let preview = message
        .filter(|_| !id.is_empty())
        .map(|text| first_line(&text))
        .filter(|line| !line.is_empty())
        .map(|line| format!(";{}", STANDARD.encode(line)))
        .unwrap_or_default();
    Some(Event {
        status: status.into(),
        correlation: correlation(data, id, status),
        preview,
        extra: String::new(),
    })
}

fn agy(data: &serde_json::Map<String, Value>, id: &str) -> Option<Event> {
    let status = if truthy(data.get("tool_confirmation_pending")) {
        "waiting"
    } else {
        match data.get("agent_state").and_then(Value::as_str) {
            Some("working" | "tool_use" | "reviewing") => "running",
            Some("idle") => "idle",
            Some("error") => "failed",
            Some("authenticating") => "waiting",
            _ => "",
        }
    };
    let mut extra = String::new();
    if !id.is_empty()
        && scalar(data.get("conversation_id")).unwrap_or_default() == id
        && let Some(title) = plain(data.get("conversation_title"))
        && data.get("conversation_title").is_some_and(|t| !t.is_null())
    {
        // Emit only the title of this conversation, never the rest of the status payload.
        let title: String = title.chars().take(128).collect();
        extra = format!("\x1b]7505;agy;{id};{}\x07", STANDARD.encode(title));
    }
    Some(Event {
        status: status.into(),
        correlation: String::new(),
        preview: String::new(),
        extra,
    })
}

/// Optional, explicitly trusted hook. The monitor also checks writer ownership.
fn codex(data: &serde_json::Map<String, Value>) {
    if truthy(data.get("agent_id"))
        || !matches!(
            data.get("hook_event_name").and_then(Value::as_str),
            Some("SessionStart" | "UserPromptSubmit")
        )
    {
        return;
    }
    let id = scalar(data.get("session_id")).unwrap_or_default();
    let dir = std::env::var("N2N_DIR").unwrap_or_default();
    if id.len() != 36
        || !id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
        || !monitor::private_dir(&dir)
        || !owned(&dir)
    {
        return;
    }
    // SAFETY: no pointers.
    let mut pid = i64::from(unsafe { libc::getppid() });
    for _ in 0..8 {
        let Some(stat) = proc::stat(pid) else { break };
        if stat.name == b"codex" {
            let _ = std::fs::write(format!("{dir}/codex.id"), format!("{pid}:{id}"));
            break;
        }
        pid = stat.parent;
        if pid <= 1 {
            break;
        }
    }
}

/// Owned by this process's effective user.
fn owned(path: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    // SAFETY: no pointers.
    std::fs::metadata(path).is_ok_and(|m| m.uid() == unsafe { libc::geteuid() })
}

/// Parse a payload that JSON::PP would accept: at most 512 nested arrays and objects, where
/// serde_json stops at 128.
fn decode(input: &[u8]) -> Option<Value> {
    let (mut depth, mut string, mut escaped) = (0usize, false, false);
    for byte in input {
        match (string, byte) {
            (true, _) if escaped => escaped = false,
            (true, b'\\') => escaped = true,
            (true, b'"') | (false, b'"') => string = !string,
            (false, b'[' | b'{') => {
                depth += 1;
                if depth > 512 {
                    return None;
                }
            }
            (false, b']' | b'}') => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    let mut parser = serde_json::Deserializer::from_slice(input);
    parser.disable_recursion_limit();
    let value = serde::Deserialize::deserialize(&mut parser).ok()?;
    parser.end().ok()?;
    Some(value)
}

/// Handle `event CLIENT [EVENT]` with the hook payload on standard input.
pub fn run(args: &[String]) -> i32 {
    let (client, event) = match args {
        [client] => (client.as_str(), ""),
        [client, event, ..] => (client.as_str(), event.as_str()),
        _ => return 0,
    };
    let mut input = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut input);
    if client == "agy" && event == "tap" {
        // A title command may exit without reading stdin. Still report the event.
        let mut out = std::io::stdout();
        let _ = out.write_all(&input);
        let _ = out.flush();
    }
    let Some(Value::Object(data)) = decode(&input) else {
        return 0;
    };
    let id = [data.get("session_id"), data.get("conversation_id")]
        .into_iter()
        .find(|v| truthy(*v))
        .and_then(scalar)
        .unwrap_or_default();
    let id = if (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        id
    } else {
        String::new()
    };
    let handled = match client {
        "claude" => claude(&data, &id),
        "agy" => agy(&data, &id),
        "codex" => {
            codex(&data);
            return 0;
        }
        _ => return 0,
    };
    let Some(handled) = handled.filter(|e| !e.status.is_empty()) else {
        return 0;
    };
    announce(client, &id, &handled);
    0
}

fn announce(client: &str, id: &str, event: &Event) {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let tty = std::env::var("N2N_TTY").unwrap_or_default();
    let is_tty = std::fs::metadata(&tty).is_ok_and(|m| m.file_type().is_char_device());
    if !proc::tty_name(tty.as_bytes()) || !is_tty || !owned(&tty) {
        return;
    }
    let Ok(mut out) = std::fs::OpenOptions::new().write(true).open(&tty) else {
        return;
    };
    let tty_dev = out.metadata().map(|m| m.rdev() as i64).unwrap_or(-1);
    let report = signed(client, id, event, tty_dev).unwrap_or_else(|| unsigned(client, id, event));
    let _ = out.write_all(format!("{report}{}", event.extra).as_bytes());
}

fn unsigned(client: &str, id: &str, event: &Event) -> String {
    let prompt = match (client, event.status.as_str()) {
        ("claude", "running" | "clear" | "failed") => event.correlation.as_str(),
        _ => "",
    };
    format!("\x1b]7502;{client};{};{id}{prompt}\x07", event.status)
}

/// Hooks can run in a separate process group. Only announce a foreground group found in this
/// hook's ancestry on the original PTY.
fn signed(client: &str, id: &str, event: &Event, tty_dev: i64) -> Option<String> {
    let dir = std::env::var("N2N_DIR").unwrap_or_default();
    if !monitor::private_dir(&dir) || !owned(&dir) {
        return None;
    }
    // SAFETY: no pointers.
    let mut pid = i64::from(unsafe { libc::getppid() });
    for _ in 0..8 {
        if pid <= 1 {
            break;
        }
        // A detached hook shell has no controlling tty. Continue walking to the foreground
        // client instead of stopping at that shell.
        let stat = proc::stat(pid)?;
        pid = stat.parent;
        if stat.tty != tty_dev || stat.active != stat.group || stat.group <= 1 {
            continue;
        }
        let token = std::fs::read_to_string(format!("{dir}/token")).ok()?;
        let key = token.split_inclusive('\n').next().unwrap_or("");
        if key.is_empty() {
            return None;
        }
        let body = format!(
            "source:{client}:{}:{}:{id}{}{}",
            stat.group, event.status, event.correlation, event.preview
        );
        return Some(format!("\x1b]7506;{}\x07", monitor::sign(&body, key)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(value: Value) -> serde_json::Map<String, Value> {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn claude_only_previews_an_explicit_question_for_a_known_session() {
        let mut prompt = map(json!({
            "hook_event_name": "PermissionRequest",
            "tool_name": "AskUserQuestion",
            "tool_input": {"questions": [{"question": "继续？\nsecond"}], "command": "private"}
        }));
        let event = claude(&prompt, "abc").unwrap();
        assert_eq!(event.status, "approval");
        assert_eq!(event.preview, format!(";{}", STANDARD.encode("继续？")));
        assert_eq!(claude(&prompt, "").unwrap().preview, "");
        assert_eq!(claude(&prompt, "").unwrap().correlation, "");
        prompt.insert("tool_name".into(), json!("Bash"));
        assert_eq!(claude(&prompt, "abc").unwrap().preview, "");
    }

    #[test]
    fn claude_prompt_keys_and_compaction_are_distinct_from_starts() {
        let report = |event: &str, prompt: &str| {
            let input = map(json!({"hook_event_name":event, "prompt_id":prompt}));
            let event = claude(&input, "session").unwrap();
            assert!(
                unsigned("claude", "session", &event)
                    .ends_with(&format!(";session{}\x07", event.correlation))
            );
            event.correlation
        };
        let key = report("UserPromptSubmit", "private;prompt");
        assert!(key.starts_with(';'));
        assert!(!key.contains("private"));
        assert_ne!(key, report("UserPromptSubmit", "new"));
        for event in ["Interrupt", "StopFailure"] {
            assert_eq!(report(event, "private;prompt"), key);
            assert_eq!(report(event, ""), "");
        }
        let start = map(json!({"hook_event_name":"SessionStart", "source":"compact"}));
        assert_eq!(claude(&start, "session").unwrap().status, "compact");
    }

    #[test]
    fn claude_tool_keys_match_without_disclosing_arguments() {
        let mut data = map(
            json!({"tool_name":"Bash","tool_input":{"command":"private command","timeout":5},"tool_use_id":"private-id"}),
        );
        let keys = correlation(&data, "abc", "pre_tool");
        assert!(!keys.contains("private"));
        let (id, input) = keys[1..].split_once(';').unwrap();
        assert!(!id.is_empty() && !input.is_empty());
        assert_eq!(correlation(&data, "abc", "post_tool"), format!(";{id}"));
        data.remove("tool_use_id");
        data.insert(
            "tool_input".into(),
            json!({"timeout":5,"command":"private command"}),
        );
        data.insert("hook_event_name".into(), json!("PermissionRequest"));
        assert_eq!(
            claude(&data, "abc").unwrap().correlation,
            format!(";{input}")
        );
        data.insert("tool_input".into(), json!({"command":"other"}));
        assert_ne!(
            claude(&data, "abc").unwrap().correlation,
            format!(";{input}")
        );
        data.insert("hook_event_name".into(), json!("PostToolUseFailure"));
        assert_eq!(claude(&data, "abc").unwrap().status, "post_tool");
        data.insert("hook_event_name".into(), json!("PostToolBatch"));
        assert_eq!(claude(&data, "abc").unwrap().status, "batch");
    }

    #[test]
    fn claude_events_and_previews() {
        let end = map(json!({"hook_event_name": "SessionEnd"}));
        assert_eq!(claude(&end, "abc").unwrap().status, "end");
        assert!(claude(&end, "").is_none());
        let child = map(json!({"hook_event_name": "SessionEnd", "agent_id": "sub"}));
        assert!(claude(&child, "abc").is_none());
        let child = map(json!({
            "hook_event_name": "PermissionRequest", "agent_id": "sub", "tool_name": "Bash",
        }));
        let event = claude(&child, "abc").unwrap();
        assert_eq!(
            (event.status.as_str(), event.correlation.as_str()),
            ("subagent", "")
        );
        assert!(claude(&child, "").is_none());
        for (hook, status) in [("PreToolUse", "pre_tool"), ("PostToolUse", "post_tool")] {
            let tool = map(json!({"hook_event_name": hook}));
            assert_eq!(claude(&tool, "abc").unwrap().status, status);
            assert!(claude(&tool, "").is_none());
        }
        let done = map(json!({
            "hook_event_name": "Stop",
            "last_assistant_message": "第一行\nsecond"
        }));
        let event = claude(&done, "abc").unwrap();
        assert_eq!(event.status, "done");
        assert_eq!(event.preview, format!(";{}", STANDARD.encode("第一行")));
        assert_eq!(claude(&done, "").unwrap().preview, "");
        let long =
            map(json!({"hook_event_name": "Stop", "last_assistant_message": "é".repeat(200)}));
        assert_eq!(
            claude(&long, "abc").unwrap().preview,
            format!(";{}", STANDARD.encode("é".repeat(128)))
        );
        assert_eq!(
            claude(
                &map(json!({"hook_event_name": "Stop", "last_assistant_message": ["x"]})),
                "abc"
            )
            .unwrap()
            .preview,
            ""
        );
        assert!(
            claude(
                &map(json!({"hook_event_name": "Stop", "agent_id": "sub"})),
                "abc"
            )
            .is_none()
        );
        assert!(
            claude(
                &map(json!({"hook_event_name": "Stop", "agent_id": "0"})),
                "abc"
            )
            .is_some()
        );
        assert!(claude(&map(json!({"hook_event_name": "Other"})), "abc").is_none());
        assert_eq!(
            claude(&map(json!({"hook_event_name": "PermissionRequest"})), "")
                .unwrap()
                .status,
            "waiting"
        );
    }

    #[test]
    fn agy_states_and_titles() {
        let id = "00000000-0000-0000-0000-000000000001";
        let data = map(
            json!({"conversation_id": id, "agent_state": "idle", "conversation_title": "真实标题"}),
        );
        let event = agy(&data, id).unwrap();
        assert_eq!(event.status, "idle");
        assert_eq!(
            event.extra,
            format!("\x1b]7505;agy;{id};{}\x07", STANDARD.encode("真实标题"))
        );
        assert_eq!(agy(&data, "other").unwrap().extra, "");
        let pending = map(json!({"agent_state": "idle", "tool_confirmation_pending": true}));
        assert_eq!(agy(&pending, "").unwrap().status, "waiting");
        assert_eq!(
            agy(&map(json!({"agent_state": "unknown"})), "")
                .unwrap()
                .status,
            ""
        );
    }

    #[test]
    fn nesting_is_limited_like_json_pp() {
        let nested = |depth: usize| {
            format!(
                "{{\"a\":{}1{}}}",
                "[".repeat(depth - 1),
                "]".repeat(depth - 1)
            )
        };
        assert!(decode(nested(512).as_bytes()).is_some());
        assert!(decode(nested(513).as_bytes()).is_none());
        // Brackets inside strings do not count.
        assert!(decode(format!("{{\"a\":\"{}\\\"\"}}", "[".repeat(600)).as_bytes()).is_some());
    }

    #[test]
    fn perl_truth() {
        for (value, truth) in [
            (json!(null), false),
            (json!(0), false),
            (json!(""), false),
            (json!("0"), false),
            (json!(false), false),
            (json!(1), true),
            (json!("x"), true),
            (json!([]), true),
        ] {
            assert_eq!(truthy(Some(&value)), truth, "{value}");
        }
    }
}
