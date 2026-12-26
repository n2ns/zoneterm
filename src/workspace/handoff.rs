//! Sending a selection to another AI client.

use super::*;
use crate::{Status, session::InputTarget};
use alacritty_terminal::term::TermMode;

pub(crate) enum HandoffStep {
    Create,
    Insert(InputTarget),
    Waiting,
    Unavailable,
}

pub(crate) struct Handoff {
    pub(crate) source: usize,
    pub(crate) directory: String,
    pub(crate) text: gpui::SharedString,
    pub(crate) agent: Agent,
    pub(crate) target: Option<usize>,
}

// Preview exactly what will be pasted, without terminal control characters or a trailing newline.
fn selection(text: String) -> Option<gpui::SharedString> {
    let text = text.trim_end_matches(['\r', '\n']);
    if text.trim().is_empty()
        || text
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
    {
        return None;
    }
    Some(text.to_owned().into())
}

impl Handoff {
    fn accepts(&self, id: usize, agent: Option<Agent>, status: Status, mode: TermMode) -> bool {
        self.target == Some(id)
            && self.source != id
            && agent == Some(self.agent)
            && matches!(status, Status::Idle | Status::Done)
            && mode.contains(TermMode::BRACKETED_PASTE)
    }

    /// Return None only when the PTY grid is busy. Rendering can retry on
    /// the next frame without blocking the UI thread.
    pub(crate) fn step(&self, current: Option<&Tab>) -> Option<HandoffStep> {
        let tab = match current {
            Some(t) if self.target.is_none() && t.id == self.source => {
                return Some(HandoffStep::Create);
            }
            Some(t) if Some(t.id) == self.target && !t.exited && t.status != Status::Failed => t,
            _ => return Some(HandoffStep::Unavailable),
        };
        Some(
            if self.accepts(tab.id, tab.agent, tab.status, tab.session.try_mode()?)
                && let Some(target) = tab.session.input_target(tab.agent, tab.thread.clone())
            {
                HandoffStep::Insert(target)
            } else {
                HandoffStep::Waiting
            },
        )
    }
}

impl Workspace {
    pub(crate) fn open_handoff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlays.menu = None;
        self.overlays.resize = None;
        self.overlays.clicked = false;
        self.overlays.context_menu = None;
        self.pointer.pressed.clear();
        self.text.cancel_composition();
        self.focus.focus(window, cx);
        cx.notify();
        let Some(tab) = self.current() else { return };
        let selected = tab.session.selection_text();
        let Some(text) = selected.and_then(selection) else {
            self.error = Some(
                tr!(
                    "请先在当前终端选中要交接的文字",
                    "Select text in the current terminal to hand off to AI."
                )
                .into(),
            );
            return;
        };
        let Some(&agent) = self
            .hosts
            .current()
            .agents
            .iter()
            .find(|&&a| Some(a) != tab.agent)
            .or_else(|| self.hosts.current().agents.first())
        else {
            self.error = Some(tr!("未检测到可启动的 AI 客户端", "No AI clients available.").into());
            return;
        };
        self.overlays.handoff = Some(Handoff {
            source: tab.id,
            directory: tab.cwd.clone(),
            text,
            agent,
            target: None,
        });
        self.error = None;
    }
    pub(crate) fn cancel_handoff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.overlays.handoff = None;
        self.focus.focus(window, cx);
        cx.notify();
    }
    pub(crate) fn confirm_handoff(
        &mut self,
        step: &HandoffStep,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(draft) = self.overlays.handoff.as_ref() else {
            return;
        };
        if self.overlays.pending_close.is_some() {
            return;
        }
        if matches!(step, HandoffStep::Create) && draft.target.is_none() {
            if self.tabs.active != Some(draft.source)
                || !self.hosts.current().agents.contains(&draft.agent)
            {
                return;
            }
            let mut draft = self.overlays.handoff.take().unwrap();
            let id = self.tabs.next_id();
            let launch = Some(crate::session::Launch::New(draft.agent));
            self.launch_at(draft.directory.clone(), None, launch, cx);
            if self.tabs.active == Some(id) {
                draft.target = Some(id);
                self.overlays.handoff = Some(draft);
            }
            self.focus.focus(window, cx);
            cx.notify();
        } else if let HandoffStep::Insert(target) = step
            && let Some(tab) = self.current()
            && draft.target == Some(tab.id)
            && !tab.exited
            && tab.agent == Some(draft.agent)
            && target.deliver_handoff(&tab.session, paste_bytes(&draft.text, true))
        {
            self.cancel_handoff(window, cx);
        }
    }

    /// Pick the target client while the handoff has not launched it yet.
    pub(crate) fn choose_handoff_agent(&mut self, agent: Agent, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.overlays.handoff
            && draft.target.is_none()
        {
            draft.agent = agent;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_previews_exact_text_without_trailing_submit_or_controls() {
        assert_eq!(
            selection("  示例\n\t下一行\n".into()).as_deref(),
            Some("  示例\n\t下一行")
        );
        for s in [" \n", "\x1b[201~\ncmd", "\x03", "abc\rcmd"] {
            assert!(selection(s.into()).is_none());
        }
    }

    #[test]
    fn handoff_is_bound_to_the_new_idle_ai_terminal() {
        let draft = Handoff {
            source: 1,
            directory: "/".into(),
            text: "hello".into(),
            agent: Agent::Codex,
            target: Some(2),
        };
        let mode = TermMode::BRACKETED_PASTE;
        let agent = Some(Agent::Codex);
        assert!(draft.accepts(2, agent, Status::Idle, mode));
        assert!(!draft.accepts(1, agent, Status::Idle, mode));
        assert!(!draft.accepts(3, agent, Status::Idle, mode));
        assert!(!draft.accepts(2, None, Status::Idle, mode));
        assert!(!draft.accepts(2, Some(Agent::Claude), Status::Idle, mode));
        assert!(!draft.accepts(2, agent, Status::Waiting, mode));
        assert!(!draft.accepts(2, agent, Status::Idle, TermMode::empty()));
    }
}
