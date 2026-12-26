//! Stable session keys. Stored IDs are untrusted until checked against their client.
use super::Agent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{fmt, sync::Arc};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionId(Arc<str>);

fn transport_safe(raw: &str) -> bool {
    raw.len() <= 128
        && raw
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(super) fn canonical_uuid(raw: &str) -> bool {
    uuid::Uuid::parse_str(raw).is_ok_and(|id| {
        !id.is_nil()
            && id
                .hyphenated()
                .encode_lower(&mut uuid::Uuid::encode_buffer())
                == raw
    })
}

impl Agent {
    pub fn accepts_session_id(self, raw: &str) -> bool {
        transport_safe(raw) && (self.adapter().resume.validate)(raw)
    }
}

impl SessionId {
    pub fn parse(agent: Agent, raw: &str) -> Option<Self> {
        agent.accepts_session_id(raw).then(|| Self(raw.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn valid_for(&self, agent: Agent) -> bool {
        agent.accepts_session_id(self.as_str())
    }
}

impl fmt::Display for SessionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl Serialize for SessionId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for SessionId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        if !transport_safe(&raw) {
            return Err(serde::de::Error::custom("invalid session ID"));
        }
        Ok(Self(raw.into()))
    }
}

#[cfg(test)]
pub(super) const UUID_CLIENTS: [Agent; 4] =
    [Agent::Codex, Agent::Claude, Agent::Pi, Agent::Antigravity];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_original_strings_and_requires_an_adapter_match() {
        let raw = "01234567-89ab-cdef-0123-456789abcdef";
        let id: SessionId = serde_json::from_value(serde_json::json!(raw)).unwrap();
        assert_eq!(serde_json::to_value(&id).unwrap(), raw);
        for agent in UUID_CLIENTS {
            assert_eq!(SessionId::parse(agent, raw).as_ref(), Some(&id));
            for bad in [
                raw.to_uppercase(),
                raw.replace('-', ""),
                uuid::Uuid::nil().to_string(),
                "ses_abc-12".into(),
            ] {
                assert!(SessionId::parse(agent, &bad).is_none());
            }
        }
    }

    #[test]
    fn transport_rejects_flags_paths_and_shell_syntax() {
        for raw in [
            "",
            "-v",
            "a/b",
            "..",
            "a;ls",
            "a b",
            "a\n",
            "a\0",
            "a:b",
            "$(id)",
            "中",
            &"a".repeat(129),
        ] {
            assert!(serde_json::from_value::<SessionId>(serde_json::json!(raw)).is_err());
        }
        assert!(transport_safe(&"a".repeat(128)));
    }
}
