use crate::ai::status::{Clear, Source, StatusSpec, Turn};
pub(crate) use crate::ai::status::{
    NoOwner as Owner, NoRules as State, common_footer as footer, no_native_status as native_status,
};

// OSC 7501 can summarize multiple open tabs. Only the signed active route owns a turn.
pub(crate) const STATUS: StatusSpec = StatusSpec {
    source: Source::Signed,
    title_events: true,
    turn: Turn::ExplicitDone,
    clear: Clear::Reset,
    ids: crate::ai::status::Ids::Turn,
    hooks: false,
};

pub(crate) fn display_title<'a>(title: &'a str, _: &str) -> &'a str {
    title.strip_prefix("OC | ").unwrap_or(title)
}

#[cfg(test)]
mod tests {
    use crate::ai::{
        activity::{Activity, Status},
        identity::Binding,
    };
    use n2n_protocol::reports::signature;
    const FIRST: &str = "ses_012345abcdefABCxyz01234567";
    const SECOND: &str = "ses_012345abcdefABCxyz01234568";

    #[test]
    fn only_signed_events_for_the_current_route_change_state() {
        let mut activity = Activity::default();
        let mut binding = Binding::new("this-pty".into());
        let report = |body: &str| format!("7506;{body}:{}", signature(body, b"this-pty"));
        let mut send = |a: &mut Activity, body: &str| {
            binding.dispatch(a, body.as_bytes());
        };
        send(
            &mut activity,
            &report(&format!("source:opencode:13:route:{FIRST}")),
        );
        assert!(activity.signed_id().is_none());
        send(&mut activity, &report("fg:opencode:13"));
        assert_eq!(activity.session_id(), Some(FIRST));
        let event = |action: &str, id: &str| report(&format!("source:opencode:13:{action}:{id}"));
        for (action, expected) in [
            ("running", Status::Running),
            ("waiting", Status::Waiting),
            ("running", Status::Running),
            ("failed", Status::Failed),
            ("running", Status::Running),
            ("done", Status::Done),
        ] {
            send(&mut activity, &event(action, FIRST));
            assert_eq!(activity.current(), expected);
        }
        send(&mut activity, &event("title", &format!("{FIRST};WA==")));
        assert_eq!(activity.conversation_title.as_deref(), Some("X"));
        assert!(!activity.input(b"\r"));
        assert_eq!(activity.current(), Status::Done);
        send(&mut activity, &event("route", "ses_abc"));
        assert!(activity.signed_id().is_none());
        assert_eq!(activity.session_id(), Some("ses_abc"));
        assert!(activity.conversation_title.is_none());
        send(&mut activity, &event("route", FIRST));
        assert_eq!(activity.signed_id().unwrap().as_str(), FIRST);
        send(&mut activity, &event("route", SECOND));
        send(&mut activity, &event("failed", FIRST));
        send(&mut activity, &event("title", &format!("{FIRST};WA==")));
        send(&mut activity, &format!("7502;opencode;running;{FIRST}"));
        send(&mut activity, &format!("7505;opencode;{SECOND};WA=="));
        send(&mut activity, "7501;state=working:app=opencode");
        assert_eq!(activity.signed_id().unwrap().as_str(), SECOND);
        assert_eq!(activity.current(), Status::Idle);
        assert!(activity.conversation_title.is_none());
        send(&mut activity, &event("route", ""));
        assert!(!activity.input(b"\r"));
        assert_eq!(activity.current(), Status::Idle);
        assert!(activity.signed_id().is_none());
    }
}
