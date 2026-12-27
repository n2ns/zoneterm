//! Session-only Antigravity settings that route its title and status commands through ZoneTerm.
//! Existing commands are left to agy.
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::io::Read;

/// What agy runs for its title or status line. On Windows it runs `cmd /c`, whose rules for
/// quotes no path survives, so the launch finds this program through PATH.
const REPORT: &str = if cfg!(windows) {
    "n2n-event agy state"
} else {
    r#""$N2N_DIR/event" agy state >/dev/null 2>&1"#
};

type Hooks = HashMap<String, (String, Map<String, Value>)>;

/// Record the title and status line commands of a settings object. `None` refuses settings
/// that ZoneTerm cannot safely extend.
fn inspect(settings: &Value, hooks: &mut Hooks) -> Option<()> {
    let settings = settings.as_object()?;
    for (key, value) in settings {
        let name = key.to_lowercase();
        if name != "title" && name != "statusline" {
            continue;
        }
        let hook = value.as_object()?;
        let text = |v: &Value| match v {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        };
        let kind = match hook.get("type") {
            None | Some(Value::Null) => "command".to_owned(),
            Some(kind) => text(kind)?,
        };
        let command = match hook.get("command") {
            None | Some(Value::Null) => String::new(),
            Some(command) => text(command)?,
        };
        if kind != "command"
            || !command.chars().any(|c| !c.is_whitespace())
            || command.contains('\0')
        {
            return None;
        }
        hooks.insert(name, (key.clone(), hook.clone()));
    }
    Some(())
}

/// The `--settings` value for agy, given the user's settings file and the inline settings
/// passed to agy, if any. A `pipe:` prefix means the result replaces the inline settings and
/// must stay off agy's command line.
pub fn settings(path: &str, inline: &[u8]) -> Option<String> {
    let mut hooks = Hooks::new();
    if std::fs::symlink_metadata(path).is_ok() {
        if !std::fs::metadata(path).ok()?.is_file() {
            return None;
        }
        let disk: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        inspect(&disk, &mut hooks)?;
    }
    let mut explicit: Value = if inline.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(inline).ok()?
    };
    inspect(&explicit, &mut hooks)?;
    let status = hooks.contains_key("statusline");
    if status && let Some((key, title)) = hooks.get("title") {
        // Pass the original bytes through to the same shell agy uses, once.
        let command = match &title["command"] {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        let quoted = command.replace('\'', r#"'"'"'"#);
        let mut piped = title.clone();
        piped.insert(
            "command".into(),
            format!(r#""$N2N_DIR/event" agy tap 2>/dev/null | sh -c '{quoted}'"#).into(),
        );
        explicit.as_object_mut()?.insert(key.clone(), piped.into());
        return Some(format!("pipe:{explicit}"));
    }
    if !inline.is_empty()
        && !explicit
            .as_object()?
            .keys()
            .any(|k| k.to_lowercase() == "statusline")
    {
        return None;
    }
    let mut command = json!({
        "type": "command",
        "command": REPORT,
    });
    if !status {
        command["stack_with_default"] = true.into();
    }
    let extra = json!({ if status { "title" } else { "statusLine" }: command }).to_string();
    if inline.is_empty() {
        return Some(extra);
    }
    // Keep the CLI argument intact, including command quoting and JSON numbers.
    let open = inline.iter().position(|b| *b == b'{')?;
    let mut out = inline[..=open].to_vec();
    out.extend_from_slice(&extra.as_bytes()[1..extra.len() - 1]);
    out.push(b',');
    out.extend_from_slice(&inline[open + 1..]);
    String::from_utf8(out).ok()
}

/// Whether inline settings leave the tool permission to ZoneTerm's auto-approve policy.
pub fn auto(inline: &[u8]) -> bool {
    serde_json::from_slice::<Value>(inline).is_ok_and(|settings| {
        settings
            .as_object()
            .is_some_and(|s| !s.keys().any(|k| k.to_lowercase() == "toolpermission"))
    })
}

/// Read the inline settings from standard input.
pub fn stdin() -> Vec<u8> {
    let mut inline = Vec::new();
    let _ = std::io::stdin().read_to_end(&mut inline);
    inline
}

#[cfg(test)]
mod tests {
    use super::*;

    const MISSING: &str = "/nonexistent/n2n-agy-settings.json";

    #[test]
    fn adds_a_status_command() {
        let added: Value = serde_json::from_str(&settings(MISSING, b"").unwrap()).unwrap();
        #[cfg(windows)]
        let command = "n2n-event agy state";
        #[cfg(not(windows))]
        let command = r#""$N2N_DIR/event" agy state >/dev/null 2>&1"#;
        assert_eq!(
            added,
            json!({"statusLine": {"type": "command", "stack_with_default": true,
                "command": command}})
        );
        // An inline status line keeps its bytes. ZoneTerm adds its own as the title.
        let inline = br#"{"statusLine": {"command": "printf  'x'"}, "n": 1.50}"#;
        let out = settings(MISSING, inline).unwrap();
        assert!(
            out.ends_with(r#""statusLine": {"command": "printf  'x'"}, "n": 1.50}"#),
            "{out}"
        );
        assert!(out.starts_with(r#"{"title":"#), "{out}");
        // Inline settings without a status line, and unusable commands, are refused.
        assert_eq!(settings(MISSING, br#"{"theme": "dark"}"#), None);
        assert_eq!(settings(MISSING, br#"{"title": {"type": "http"}}"#), None);
        assert_eq!(settings(MISSING, br#"{"title": {"command": "  "}}"#), None);
        assert_eq!(settings(MISSING, b"["), None);
    }

    #[test]
    fn pipes_an_existing_title_through_the_event_tap() {
        let inline = br#"{"statusLine": {"command": "s"}, "title": {"command": "printf \"it's\"", "timeout": 3}}"#;
        let out = settings(MISSING, inline).unwrap();
        let piped: Value = serde_json::from_str(out.strip_prefix("pipe:").unwrap()).unwrap();
        assert_eq!(piped["title"]["timeout"], 3);
        assert_eq!(
            piped["title"]["command"],
            r#""$N2N_DIR/event" agy tap 2>/dev/null | sh -c 'printf "it'"'"'s"'"#
        );
        assert_eq!(piped["statusLine"]["command"], "s");
    }

    #[test]
    fn auto_approval_leaves_explicit_permissions() {
        assert!(auto(br#"{"theme": "dark"}"#));
        assert!(!auto(br#"{"ToolPermission": "ask"}"#));
        assert!(!auto(b"[]"));
        assert!(!auto(b"{"));
    }
}
