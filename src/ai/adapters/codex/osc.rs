// The Codex TUI emits startup dialogs as separate records in terminal_program_status.rs.
// A clear event has no app field. Apply it only to an identified Codex session.
pub fn decode(payload: &[u8]) -> Option<&'static str> {
    match payload {
        b"state=idle:app=codex" => Some("idle"),
        b"state=working:app=codex" => Some("running"),
        b"state=blocked:app=codex:kind=permission"
        | b"state=blocked:app=codex:kind=question"
        | b"state=blocked:app=codex:kind=auth"
        | b"state=blocked:app=codex:kind=permission:id=startup/trust"
        | b"state=blocked:app=codex:kind=permission:id=startup/hooks"
        | b"state=blocked:app=codex:kind=question:id=startup/update" => Some("waiting"),
        b"state=done:app=codex" => Some("done"),
        b"state=error:app=codex" => Some("failed"),
        b"state=clear"
        | b"state=clear:id=startup/trust"
        | b"state=clear:id=startup/hooks"
        | b"state=clear:id=startup/update" => Some("clear"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn root_and_dialog_statuses() {
        for (state, expected) in [
            ("idle", "idle"),
            ("working", "running"),
            ("done", "done"),
            ("error", "failed"),
        ] {
            assert_eq!(
                decode(format!("state={state}:app=codex").as_bytes()),
                Some(expected)
            );
        }
        assert_eq!(decode(b"state=clear"), Some("clear"));
        for (kind, dialog) in [
            ("permission", "trust"),
            ("permission", "hooks"),
            ("question", "update"),
            ("auth", ""),
        ] {
            let record = format!("state=blocked:app=codex:kind={kind}");
            assert_eq!(decode(record.as_bytes()), Some("waiting"));
            if !dialog.is_empty() {
                let id = format!(":id=startup/{dialog}");
                assert_eq!(decode(format!("{record}{id}").as_bytes()), Some("waiting"));
                assert_eq!(decode(format!("state=clear{id}").as_bytes()), Some("clear"));
            }
        }
    }

    #[test]
    fn unrelated_or_malformed_payloads_are_ignored() {
        for payload in [
            "state=working",
            "state=working:app=other",
            "state=working:app=codex:app=other",
            "state=blocked:app=codex:kind=unknown",
            "state=done:app=codex\x07",
            "state=clear:id=other",
            "state=done:app=codex:id=startup/hooks",
        ] {
            assert_eq!(decode(payload.as_bytes()), None, "{payload}");
        }
    }
}
