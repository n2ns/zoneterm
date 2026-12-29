// The Codex TUI emits startup dialogs as separate records in terminal_program_status.rs.
// A clear event has no app field. Apply it only to an identified Codex session.
use n2n_protocol::reports::Event;

pub fn decode(payload: &[u8]) -> Option<Event> {
    match payload {
        b"state=idle:app=codex" => Some(Event::Idle),
        b"state=working:app=codex" => Some(Event::Running),
        b"state=blocked:app=codex:kind=permission"
        | b"state=blocked:app=codex:kind=question"
        | b"state=blocked:app=codex:kind=auth"
        | b"state=blocked:app=codex:kind=permission:id=startup/trust"
        | b"state=blocked:app=codex:kind=permission:id=startup/hooks"
        | b"state=blocked:app=codex:kind=question:id=startup/update" => Some(Event::Waiting),
        b"state=done:app=codex" => Some(Event::Done),
        b"state=error:app=codex" => Some(Event::Failed),
        b"state=clear"
        | b"state=clear:id=startup/trust"
        | b"state=clear:id=startup/hooks"
        | b"state=clear:id=startup/update" => Some(Event::Clear),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_and_dialog_statuses() {
        for (state, expected) in [
            ("idle", Event::Idle),
            ("working", Event::Running),
            ("done", Event::Done),
            ("error", Event::Failed),
        ] {
            assert_eq!(
                decode(format!("state={state}:app=codex").as_bytes()),
                Some(expected)
            );
        }
        assert_eq!(decode(b"state=clear"), Some(Event::Clear));
        for (kind, dialog) in [
            ("permission", "trust"),
            ("permission", "hooks"),
            ("question", "update"),
            ("auth", ""),
        ] {
            let record = format!("state=blocked:app=codex:kind={kind}");
            assert_eq!(decode(record.as_bytes()), Some(Event::Waiting));
            if !dialog.is_empty() {
                let id = format!(":id=startup/{dialog}");
                assert_eq!(
                    decode(format!("{record}{id}").as_bytes()),
                    Some(Event::Waiting)
                );
                assert_eq!(
                    decode(format!("state=clear{id}").as_bytes()),
                    Some(Event::Clear)
                );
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
