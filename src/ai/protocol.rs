use std::io;

use alacritty_terminal::tty;

use super::status::Source;
use crate::Agent;

/// Side effects the terminal needs after its AI binding processes a packet.
#[derive(Default)]
pub(crate) enum Effect {
    #[default]
    None,
    Launcher(u32),
    Cwd(String),
    ClearTitle,
    Exit,
}

#[derive(Default)]
pub(crate) struct Change {
    pub switched: bool,
    pub notify: bool,
    pub effect: Effect,
    pub ended: Option<(Agent, Option<crate::SessionId>)>,
}

/// A key that only the owner of a PTY knows.
pub(crate) fn token() -> io::Result<String> {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    Ok(URL_SAFE_NO_PAD.encode(random))
}

// Give each PTY a separate key. Keep it off the command line and leave the parent's WSLENV intact.
pub(crate) fn configure(
    options: &mut tty::Options,
    policy: super::LaunchPolicy,
) -> io::Result<String> {
    let token = token()?;
    let mut pass = std::env::var("WSLENV").unwrap_or_default();
    if !pass.is_empty() {
        pass.push(':');
    }
    pass.push_str("N2N_PTY_TOKEN/u:N2N_BRIDGE/u");
    options.env.insert(
        "N2N_BRIDGE".into(),
        super::launch::script(policy, &crate::host::helper_path()),
    );
    options.env.insert("WSLENV".into(), pass);
    options.env.insert("N2N_PTY_TOKEN".into(), token.clone());
    Ok(token)
}

pub(crate) fn packet_limit(code: &[u8]) -> u16 {
    match code {
        // Allow a base64-encoded Linux path plus the monitor signature.
        b"7506" => 5600,
        b"9" | b"633" | b"7501" | b"7502" | b"7503" | b"7504" | b"7505" | b"7577" => 2048,
        _ => 0,
    }
}

pub(crate) fn decode(payload: &[u8]) -> Option<(&str, &str, &str)> {
    for agent in Agent::ALL {
        if let Some(event) = agent.native_status(payload) {
            return Some((agent.command(), event, ""));
        }
    }
    if let Some(body) = payload.strip_prefix(b"7505;") {
        let (agent, data) = std::str::from_utf8(body).ok()?.split_once(';')?;
        let spec = &Agent::from_command(agent)?.adapter().status;
        return (spec.title_events && spec.source == Source::Extension)
            .then_some((agent, "title", data));
    }
    let mut fields = std::str::from_utf8(payload).ok()?.splitn(4, ';');
    match (fields.next()?, fields.next()?) {
        ("633", "C") if fields.next().is_none() => Some(("shell", "running", "")),
        ("633", "D")
            if fields.next().is_none_or(|n| n.parse::<i32>().is_ok())
                && fields.next().is_none() =>
        {
            Some(("shell", "end", ""))
        }
        ("7502", agent)
            if Agent::from_command(agent)?.adapter().status.source == Source::Extension =>
        {
            let event = fields.next()?;
            let data = fields.next()?;
            let id = if let Some((id, key)) = data.split_once(';') {
                use base64::{Engine as _, engine::general_purpose::STANDARD};
                if agent != "claude"
                    || !matches!(event, "running" | "failed" | "clear")
                    || key.len() != 44
                    || STANDARD.decode(key).ok()?.len() != 32
                {
                    return None;
                }
                id
            } else {
                data
            };
            let tool_result = agent == "claude"
                && matches!(event, "post_tool" | "approval" | "subagent" | "batch")
                && !id.is_empty();
            let standard = matches!(
                event,
                "start"
                    | "running"
                    | "waiting"
                    | "done"
                    | "failed"
                    | "idle"
                    | "clear"
                    | "end"
                    | "id"
            );
            if !(standard || tool_result)
                || id.len() > 128
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            {
                return None;
            }
            Some((agent, event, data))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use alacritty_terminal::vte::ansi::{Handler, Processor};

    #[derive(Default)]
    struct Capture(Vec<String>);

    impl Handler for Capture {
        fn private_osc_limit(&self, code: &[u8]) -> u16 {
            packet_limit(code)
        }

        fn private_osc(&mut self, payload: &[u8]) {
            if let Some((a, e, id)) = decode(payload) {
                self.0.push(format!("{a}/{e}/{id}"));
            }
        }
    }

    fn scan(bytes: &[u8], width: usize) -> Vec<String> {
        let mut parser: Processor = Processor::new();
        let mut capture = Capture::default();
        for chunk in bytes.chunks(width) {
            parser.advance(&mut capture, chunk);
        }
        capture.0
    }

    #[test]
    fn title_packets_keep_the_session_and_encoded_text_together() {
        let data =
            b"\x1b]7505;pi;one;5Lit5paH\x07\x1b]7505;codex;two;WA==\x07\x1b]7505;agy;two;\x1b\\";
        for width in 1..=data.len() {
            assert_eq!(
                scan(data, width),
                ["pi/title/one;5Lit5paH", "agy/title/two;"]
            );
        }
    }

    #[test]
    fn handles_fragmented_bel_and_st_and_adjacent_records() {
        let data = b"\x1b[32mtext\x1b]2;title\x07\x1b]633;C\x07\
           \x1b]7501;state=working:app=codex\x1b\\\x1b]7502;pi;id;a_b-12\x07\
           \x1b]9;4;4;10\x07\x1b]9;4;2\x07\x1b]9;4;0;\x1b\\\
           \x1b]7502;claude;end;\x07\x1b]633;D;1\x07\x1b]633;D\x1b";
        for width in 1..=data.len() {
            assert_eq!(
                scan(data, width),
                [
                    "shell/running/",
                    "codex/running/",
                    "pi/id/a_b-12",
                    "agy/waiting/",
                    "agy/failed/",
                    "agy/clear/",
                    "claude/end/",
                    "shell/end/",
                ]
            );
        }
    }

    #[test]
    fn private_records_require_valid_framing_and_fit_the_byte_limit() {
        let prefix = "7505;pi;one;";
        let payload = format!("{prefix}{}", "a".repeat(2048 - prefix.len()));
        let input = format!(
            "\x1b]{payload}a\x07\x1b]{payload}\x07\x1b]633;D\x1b[0m\
             \x1b]633;C\x1a\x1b]633;D\x00\x07\x1b]63\x003;D\x07\x1b]633;C\x1b\\"
        );
        let events = scan(input.as_bytes(), 1);
        assert_eq!(events.len(), 2);
        assert!(events[0].starts_with("pi/title/one;"));
        assert_eq!(events[1], "shell/running/");
    }

    #[test]
    fn rejects_invalid_fields_and_recovers_after_overflow_or_cancellation() {
        let id = "A".repeat(128);
        let data = format!(
            "633;C\x07\x1b]7502;codex;start;{id}a\x07\
            \x1b]7502;pi;id;a.b\x07\x1b]7502;claude;done;extra;data\x07\
            \x1b]7502;shell;done;abc\x07\x1b]7502;agy;fake;\x07\
            \x1b]633;C\x18\x07\x1b]9;4;0;bad\x07\x1b]9;4;3;0\x07\
            \x1b]7502;pi;id;{}\x07\x1b]7502;claude;waiting;{id}\x07",
            "x".repeat(65536)
        );
        assert_eq!(scan(data.as_bytes(), 31), [format!("claude/waiting/{id}")]);
    }
}
