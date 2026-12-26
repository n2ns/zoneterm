use super::{Activity, Agent};
use base64::{Engine as _, engine::general_purpose::STANDARD};

pub(super) fn display_text(encoded: &str) -> Option<String> {
    if encoded.len() > 684 {
        return None;
    }
    let bytes = STANDARD.decode(encoded).ok()?;
    let text = std::str::from_utf8(&bytes).ok()?.trim();
    if text
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    Some(text.chars().take(128).collect())
}

impl Activity {
    // Only accept titles for the session already identified on this PTY.
    // A title cannot change the session identity or its status.
    pub fn update_title(&mut self, agent: Agent, data: &str) -> bool {
        if !agent.adapter().status.title_events {
            return false;
        }
        let Some((id, encoded)) = data.split_once(';') else {
            return false;
        };
        if id.is_empty() || Some(id) != self.session_id() {
            return false;
        }
        let Some(title) = display_text(encoded) else {
            return false;
        };
        if self.conversation_title.as_deref().unwrap_or_default() == title {
            return false;
        }
        self.conversation_title = (!title.is_empty()).then(|| title.into());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Status;
    use alacritty_terminal::event::Event;

    #[test]
    fn title_follows_only_the_foreground_session_and_survives_generic_osc() {
        let mut a = Activity::default();
        let title = format!("one;{}", STANDARD.encode("修复界面; 中文 🦀"));
        for agent in ["pi", "agy"] {
            a.foreground(Agent::from_command(agent));
            assert!(!a.native_event(agent, "title", &title));
            a.native_event(agent, "running", "one");
            assert!(a.native_event(agent, "title", &title));
            assert!(!a.native_event(agent, "title", &title));
            a.event(&Event::Title("π - _projects".into()));
            assert_eq!(a.current(), Status::Running);
            assert_eq!(a.conversation_title.as_deref(), Some("修复界面; 中文 🦀"));
            a.native_event(agent, "start", "two");
            assert!(a.conversation_title.is_none());
            assert!(!a.native_event(agent, "title", &title));
            assert!(a.native_event(agent, "title", "two;WA=="));
            a.foreground(None);
            assert!(a.conversation_title.is_none());
        }
    }

    #[test]
    fn rename_clear_and_reject_unrelated_or_malformed_titles() {
        let mut a = Activity::default();
        a.foreground(Some(Agent::Pi));
        a.native_event("pi", "start", "one");
        assert!(a.native_event("pi", "title", "one;WA=="));
        assert!(!a.native_event("agy", "title", "one;"));
        for data in ["one", ";", "one;!!!", "one;WA==;", "one;/w==", "one;Gwo="] {
            assert!(!a.native_event("pi", "title", data));
        }
        assert_eq!(a.conversation_title.as_deref(), Some("X"));
        assert!(a.native_event("pi", "title", "one;WQ=="));
        assert_eq!(a.conversation_title.as_deref(), Some("Y"));
        assert!(a.native_event("pi", "title", "one;"));
        assert!(a.conversation_title.is_none());
    }
}
