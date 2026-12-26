//! The private OSC records that n2n-server, the launch scripts and the client extensions print on
//! the PTY, and ZoneTerm reads. `engine/src/ai/foreground.ts` signs the same way.
use sha2::{Digest, Sha256};

/// The names of the AI clients in reports, helper arguments and resume checks.
pub const CLIENTS: [&str; 5] = ["codex", "claude", "pi", "agy", "opencode"];

/// Numbers of the OSC records.
pub mod osc {
    /// Codex's own status record.
    pub const PROGRAM_STATUS: u32 = 7501;
    /// `CLIENT;EVENT;ID`, unsigned.
    pub const STATUS: u32 = 7502;
    /// `PID:THREAD`, signed: the thread of the foreground Codex.
    pub const CODEX_THREAD: u32 = 7503;
    /// `launcher=PID`, signed.
    pub const LAUNCHER: u32 = 7504;
    /// `CLIENT;ID;BASE64`, unsigned: the title of a conversation.
    pub const TITLE: u32 = 7505;
    /// Signed: the foreground client, the shell directory, the exit code or a client's event as
    /// `source:CLIENT:GROUP:EVENT:ID`.
    pub const MONITOR: u32 = 7506;
    /// Codex's own signed record of the command that resumes its thread.
    pub const RESUME: u32 = 7577;

    /// The number and the body of a record.
    pub fn split(payload: &[u8]) -> Option<(u32, &[u8])> {
        let end = payload.iter().position(|b| *b == b';')?;
        Some((number(&payload[..end])?, &payload[end + 1..]))
    }

    /// The body of a record with this number.
    pub fn body(payload: &[u8], code: u32) -> Option<&[u8]> {
        split(payload)
            .filter(|(n, _)| *n == code)
            .map(|(_, body)| body)
    }

    /// A record number in its only valid spelling.
    pub fn number(code: &[u8]) -> Option<u32> {
        if !code.iter().all(u8::is_ascii_digit) || code.starts_with(b"0") {
            return None;
        }
        std::str::from_utf8(code).ok()?.parse().ok()
    }

    pub fn packet(code: u32, body: &str) -> String {
        format!("\x1b]{code};{body}\x07")
    }
}

macro_rules! events {
    ($($(#[$doc:meta])* $variant:ident = $name:literal,)+) => {
        /// What a client reports about its conversation.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Event {
            $($(#[$doc])* $variant,)+
        }

        impl Event {
            pub const ALL: [Self; [$($name),+].len()] = [$(Self::$variant),+];

            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }

            pub fn parse(name: &str) -> Option<Self> {
                Self::ALL.into_iter().find(|event| event.name() == name)
            }
        }
    };
}

events! {
    /// A conversation opened.
    Start = "start",
    /// A turn started or goes on.
    Running = "running",
    Waiting = "waiting",
    Done = "done",
    Failed = "failed",
    Idle = "idle",
    /// The status ended without a result.
    Clear = "clear",
    /// The conversation ended.
    End = "end",
    /// Only names the conversation.
    Id = "id",
    Title = "title",
    /// The client shows this conversation now, or none.
    Route = "route",
    /// The conversation goes on after its history was shortened.
    Compact = "compact",
    /// A tool call starts, asks for approval or ends.
    PreTool = "pre_tool",
    Approval = "approval",
    PostTool = "post_tool",
    /// All parallel tool calls ended.
    Batch = "batch",
    /// A subagent asks for approval.
    Subagent = "subagent",
}

impl Event {
    /// Whether the event is part of a running turn or ends its conversation. A hook can report
    /// these late, so they never tell which conversation a terminal shows.
    pub fn follows_turn(self) -> bool {
        use Event::*;
        matches!(self, End | PreTool | Approval | PostTool | Batch | Subagent)
    }
}

/// The lowercase hexadecimal SHA-256 of `body:key`.
pub fn signature(body: &str, key: &[u8]) -> String {
    let digest = Sha256::new_with_prefix(body)
        .chain_update(b":")
        .chain_update(key)
        .finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `body:` and its signature.
pub fn sign(body: &str, key: &str) -> String {
    format!("{body}:{}", signature(body, key.as_bytes()))
}

/// Bodies, keys and signatures that every implementation must agree on.
pub const SIGNED: [(&str, &str, &str); 2] = [
    // printf 'fg:claude:42:key' | sha256sum
    (
        "fg:claude:42",
        "key",
        "8fe9b69eb11924b731c4991ebc8ac391e19b3914fc342f42da9348bd7fe602ce",
    ),
    (
        "source:opencode:42:title:ses_1;5Lit5paH",
        "a_b-C",
        "7e728f0d8abf40276136bb7c6691b58f91f52bb3a793ca53e126f02081fc0539",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_match_the_shared_examples() {
        for (body, key, mac) in SIGNED {
            assert_eq!(sign(body, key), format!("{body}:{mac}"));
        }
    }

    #[test]
    fn records_have_one_spelling() {
        assert_eq!(osc::packet(osc::MONITOR, "fg:"), "\x1b]7506;fg:\x07");
        assert_eq!(osc::body(b"7506;fg:;x", osc::MONITOR), Some(&b"fg:;x"[..]));
        for payload in [&b"7506"[..], b"07506;x", b"+7506;x", b";x", b"75060;x"] {
            assert_eq!(osc::body(payload, osc::MONITOR), None);
        }
        for event in Event::ALL {
            assert_eq!(Event::parse(event.name()), Some(event));
        }
        assert_eq!(Event::parse("owner"), None);
    }
}
