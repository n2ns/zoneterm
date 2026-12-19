/// OpenCode's session key is a descending 48-bit timestamp/counter and a base-62 suffix.
pub(super) fn valid_id(raw: &str) -> bool {
    let Some(key) = raw.strip_prefix("ses_") else {
        return false;
    };
    let bytes = key.as_bytes();
    bytes.len() == 26
        && bytes[..12]
            .iter()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && bytes[12..].iter().all(u8::is_ascii_alphanumeric)
}

#[cfg(test)]
mod tests {
    use crate::{Agent, SessionId, ai::Launch};

    #[test]
    fn only_exact_opencode_keys_can_resume() {
        let agent = Agent::OpenCode;
        let raw = "ses_012345abcdefABCxyz01234567";
        let id = SessionId::parse(agent, raw).unwrap();
        assert_eq!(id.as_str(), raw);
        assert!(Launch::Resume(agent, id.clone()).arguments("/tmp").is_err());
        assert_eq!(
            Launch::Restore(agent, id.clone())
                .arguments("/tmp")
                .unwrap(),
            ["--restore-agent", "opencode", "/tmp", "--session", raw]
        );
        assert!(!id.valid_for(Agent::Codex));
        assert!(Launch::Resume(Agent::Codex, id).arguments("/tmp").is_err());
        for invalid in [
            "00000000-0000-0000-0000-000000000001",
            "msg_012345abcdefABCxyz01234567",
            "ses_012345abcdeFABCxyz01234567",
            "ses_012345abcdefABCxyz0123456_",
            "ses_012345abcdefABCxyz0123456",
            "ses_012345abcdefABCxyz012345678",
        ] {
            assert!(SessionId::parse(agent, invalid).is_none());
        }
    }
}
