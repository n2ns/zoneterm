mod title;
pub(crate) use title::display_text;

use super::registry::States;
use super::status::{Clear, Owned, Report, Shown, Source, Step, Turn};
use crate::{Agent, SessionId};
use alacritty_terminal::{event::Event, grid::Grid, term::cell::Cell};
use n2n_protocol::reports::Event as Reported;
use std::sync::Arc;

const SPINNERS: [char; 14] = [
    '⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏', '◐', '◑', '◒', '◓',
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Running,
    Waiting,
    Done,
    Failed,
}

// A transient owner still invalidates queued input, but cannot be resumed.
#[derive(Clone, PartialEq, Eq)]
pub(super) enum RuntimeId {
    Session(SessionId),
    Transient(Arc<str>),
}

impl RuntimeId {
    fn new(agent: Agent, raw: &str) -> Self {
        match SessionId::parse(agent, raw) {
            Some(id) => Self::Session(id),
            None => Self::Transient(raw.into()),
        }
    }
}

#[derive(Default)]
pub struct Activity {
    agent: Option<Agent>,
    process_group: Option<u32>,
    status: Status,
    footer: Option<Status>,
    saw_busy: bool,
    spinning: bool,
    submitted: bool,
    approval_cleared: bool,
    draft_input: bool,
    draft_enter: bool,
    native: Option<Status>,
    session_id: Option<RuntimeId>,
    // SessionEnd can precede shell exit or an in-process switch to another session.
    pub(super) ended_session: Option<SessionId>,
    // Signed by the adapter for this PTY and foreground group.
    signed: bool,
    // An unsigned report named a conversation that is not tracked. The client may
    // show it, so no other one is bound until a signed switch.
    unverified: bool,
    pub conversation_title: Option<Arc<str>>,
    reply_preview: Option<(Status, Arc<str>)>,
    states: States,
    // Enter ended the native status, so the next footer can show text from before it.
    entered: bool,
}

impl Activity {
    pub(super) fn input_owner(&self) -> (Option<Agent>, Option<RuntimeId>) {
        (self.agent, self.session_id.clone())
    }

    pub fn session_id(&self) -> Option<&str> {
        match self.session_id.as_ref()? {
            RuntimeId::Session(id) => Some(id.as_str()),
            RuntimeId::Transient(raw) => Some(raw),
        }
    }

    pub(crate) fn session_ended(&self) -> bool {
        self.ended_session.is_some()
    }

    pub(crate) fn thread(&self) -> Option<&SessionId> {
        match self.session_id.as_ref()? {
            RuntimeId::Session(id) => Some(id),
            RuntimeId::Transient(_) => None,
        }
    }

    /// Whether the client may show a conversation that no signed report confirmed.
    pub(crate) fn unverified(&self) -> bool {
        self.unverified
    }

    pub(crate) fn signed_id(&self) -> Option<&SessionId> {
        self.thread().filter(|_| self.signed)
    }

    /// Unsigned reports arrive in terminal output, where any program can print them.
    /// Like Orca's terminal status, they may report status but never set a conversation.
    /// A switch they report still ends the tracked one, which is no longer verified.
    pub(super) fn unsigned_event(&mut self, agent: Agent, event: Reported, data: &str) -> bool {
        let hooks = agent.adapter().status.hooks;
        if self.ended_session.is_some() || (hooks && event == Reported::End) {
            return false;
        }
        if event == Reported::Title {
            // A title applies only to the conversation already tracked.
            return self.native_event(agent, event, data);
        }
        let Some(report) = self.follow(agent, event, data) else {
            return false;
        };
        let id = report.id;
        let mut event = report.event;
        if hooks && event.follows_turn() {
            if self.agent != Some(agent) || self.session_id().is_some_and(|active| active != id) {
                return false;
            }
            match self.states.of(agent).unsigned_tool(self.native, event, id) {
                Step::Report(next) => event = next,
                Step::Changed => return true,
                Step::Ignore | Step::Asked(_) => return false,
            }
        }
        let Some(tracked) = self.session_id() else {
            // Only the foreground client's reports can describe what this tab shows.
            self.unverified |= !id.is_empty() && self.agent == Some(agent);
            return self.native_event(agent, event, "");
        };
        if id.is_empty() || tracked == id {
            return self.native_event(agent, event, id);
        }
        if self.agent != Some(agent) || !switches(agent, event, id) {
            // A late report of another conversation, or a forged one.
            return false;
        }
        self.session_id = None;
        self.signed = false;
        self.unverified = true;
        self.conversation_title = None;
        self.native_event(agent, event, "");
        true
    }

    /// Split a report and let the client's rules follow it. `None` drops the report.
    fn follow<'a>(&mut self, agent: Agent, event: Reported, data: &'a str) -> Option<Report<'a>> {
        let report = self.parse(agent, event, data)?;
        self.accept(agent, &report).then_some(report)
    }

    fn parse<'a>(&mut self, agent: Agent, event: Reported, data: &'a str) -> Option<Report<'a>> {
        let known = self.signed_id().or(self.ended_session.as_ref()).cloned();
        let known = known.as_ref().map(SessionId::as_str);
        self.states.of(agent).parse(event, data, known)
    }

    fn accept(&mut self, agent: Agent, report: &Report) -> bool {
        let current = report.id.is_empty() || self.session_id().is_none_or(|id| id == report.id);
        self.states.of(agent).turn(report, current)
    }

    /// Apply a signed event of the running turn. It cannot establish or replace an owner.
    pub(super) fn tool_event(
        &mut self,
        agent: Agent,
        group: u32,
        event: Reported,
        data: &str,
    ) -> bool {
        let (id, detail) = data.split_once(';').unwrap_or((data, ""));
        if !self.owns_group(agent, group) || self.signed_id().map(SessionId::as_str) != Some(id) {
            return false;
        }
        if event == Reported::End {
            *self = Self {
                agent: self.agent,
                process_group: self.process_group,
                ended_session: self.signed_id().cloned(),
                native: Some(Status::Idle),
                ..Self::default()
            };
            return true;
        }
        match self.states.of(agent).tool(self.native, event, detail) {
            Step::Ignore => false,
            Step::Changed => true,
            Step::Report(event) => self.native_event(agent, event, id),
            Step::Asked(preview) => {
                self.native_event(agent, Reported::Waiting, id);
                self.reply_preview = preview.map(|text| (Status::Waiting, text));
                true
            }
        }
    }

    pub(super) fn signed_event(&mut self, agent: Agent, event: Reported, data: &str) {
        let Some(report) = self.parse(agent, event, data) else {
            return;
        };
        let (event, id) = (report.event, report.id);
        if let Some(ended) = &self.ended_session {
            if id.is_empty()
                || !(event == Reported::Start
                    || (event == Reported::Running && ended.as_str() != id))
            {
                return;
            }
            self.ended_session = None;
        }
        if agent.adapter().status.source == Source::Signed {
            if event == Reported::Route {
                let session_id = (!id.is_empty()).then(|| RuntimeId::new(agent, id));
                // Navigating home or selecting another conversation invalidates old input.
                *self = Self {
                    agent: Some(agent),
                    process_group: self.process_group,
                    signed: matches!(session_id, Some(RuntimeId::Session(_))),
                    session_id,
                    native: Some(Status::Idle),
                    ..Self::default()
                };
                return;
            }
            if event == Reported::Title {
                self.update_title(agent, id);
                return;
            }
            if self.signed_id().map(SessionId::as_str) != Some(id) {
                return;
            }
            // A signed turn start confirms Enter. Keep drafts typed after that key.
            if self.draft_enter && event == Reported::Running {
                self.draft_input = false;
            }
            self.draft_enter = false;
        }
        if !self.accept(agent, &report) {
            return;
        }
        self.native_event(agent, event, id);
        // A late completion from a different conversation cannot change ownership.
        if self.agent == Some(agent) && self.session_id() == Some(id) {
            self.signed = self.thread().is_some();
            if self.signed
                && let Some(encoded) = report.preview
            {
                self.reply_preview = display_text(encoded)
                    .filter(|text| !text.is_empty())
                    .map(|text| (self.status, text.into()));
            }
        }
    }

    pub fn agent(&self) -> Option<Agent> {
        self.agent
    }

    pub fn current(&self) -> Status {
        self.status
    }

    pub(crate) fn reply_preview(&self) -> Option<Arc<str>> {
        let (status, text) = self.reply_preview.as_ref()?;
        (*status == self.status).then(|| text.clone())
    }

    pub fn completed(&self, agent: Agent, id: &SessionId) -> bool {
        self.agent == Some(agent)
            && self.native == Some(Status::Done)
            && self.status == Status::Done
            && !self.submitted
            && !self.draft_input
            && self.thread() == Some(id)
    }

    /// The prompt returned after a command. Returns whether a client ran.
    pub(super) fn shell_end(&mut self) -> bool {
        let ran = self.agent.is_some();
        if ran {
            *self = Self::default();
        }
        ran
    }

    /// Owner reports are independently authenticated for this PTY.
    pub(super) fn owner_event(&mut self, agent: Agent, owned: &Owned) -> bool {
        if owned.replaced {
            self.foreground(Some(agent));
        }
        if self.agent != Some(agent) {
            return false;
        }
        let id = owned.id.as_str();
        if self.session_id() != Some(id) {
            self.session_id = (!id.is_empty()).then(|| RuntimeId::new(agent, id));
        }
        self.signed = self.thread().is_some();
        true
    }

    // Structured events are scoped to this PTY. Only the foreground program can
    // own a turn. A command boundary is not an AI turn completion.
    pub(crate) fn native_event(&mut self, agent: Agent, event: Reported, data: &str) -> bool {
        if self.agent != Some(agent) {
            return false;
        }
        let spec = &agent.adapter().status;
        if event == Reported::Title {
            return self.update_title(agent, data);
        }
        let id = data;
        if !id.is_empty() && self.session_id() != Some(id) {
            if (self.session_id.is_some() || self.unverified) && !switches(agent, event, id) {
                return false;
            }
            self.signed = false;
            self.unverified = false;
            self.session_id = Some(RuntimeId::new(agent, id));
            self.conversation_title = None;
        }
        let old = self.status;
        if matches!(
            event,
            Reported::Start
                | Reported::Running
                | Reported::Waiting
                | Reported::Done
                | Reported::Failed
                | Reported::Clear
        ) || (event == Reported::Idle && old == Status::Waiting)
        {
            self.reply_preview = None;
        }
        let next = match event {
            Reported::Start => {
                self.native = None;
                self.states.of(agent).reset();
                self.submitted = false;
                self.approval_cleared = false;
                self.saw_busy = false;
                self.status = Status::Idle;
                return true;
            }
            Reported::Running => Status::Running,
            Reported::Waiting => Status::Waiting,
            Reported::Failed => Status::Failed,
            Reported::Done => Status::Done,
            // Dismissing an approval may return directly to the input prompt.
            Reported::Idle if self.native == Some(Status::Waiting) => Status::Idle,
            Reported::Idle
                if self.approval_cleared && matches!(old, Status::Running | Status::Waiting) =>
            {
                Status::Idle
            }
            Reported::Idle
                if spec.turn == Turn::ExplicitDone && self.native == Some(Status::Running) =>
            {
                Status::Idle
            }
            Reported::Idle if self.native == Some(Status::Running) && self.submitted => {
                Status::Done
            }
            Reported::Clear if spec.source == Source::Signed => Status::Idle,
            Reported::Clear if spec.clear == Clear::Reset => {
                self.native = None;
                self.states.of(agent).reset();
                self.submitted = false;
                self.saw_busy = false;
                self.status = Status::Idle;
                return old != self.status;
            }
            Reported::Clear if self.native == Some(Status::Waiting) => {
                // Clearing progress permits footer fallback. Only a new running
                // event proves the turn resumed before the next idle event.
                self.approval_cleared = self.submitted;
                self.native = None;
                self.status = if self.submitted {
                    Status::Running
                } else {
                    Status::Idle
                };
                return true;
            }
            _ => return false,
        };
        self.approval_cleared = false;
        if self.native != Some(next) {
            self.states.of(agent).status_changed();
        }
        self.native = Some(next);
        self.status = next;
        self.saw_busy = false;
        match next {
            Status::Running => self.submitted = true,
            Status::Done | Status::Failed | Status::Idle => self.submitted = false,
            _ => {}
        }
        old != next
    }

    /// Apply a report by the names that it has in the records.
    #[cfg(test)]
    pub(crate) fn report(&mut self, client: &str, event: &str, data: &str) -> bool {
        match (Agent::from_command(client), event) {
            (None, _) => client == "shell" && event == "end" && self.shell_end(),
            (Some(agent), "owner" | "thread") => {
                let owned = Owned {
                    replaced: event == "owner",
                    id: data.into(),
                };
                self.owner_event(agent, &owned)
            }
            (Some(agent), _) => self.native_event(agent, Reported::parse(event).unwrap(), data),
        }
    }

    // Return titles suitable for session names, excluding process markers and AI status hints.
    pub fn event<'a>(&mut self, event: &'a Event) -> Option<&'a str> {
        match event {
            Event::Title(title) => return self.title(title),
            Event::ResetTitle => return Some(""),
            Event::Bell
                if self.agent.is_some()
                    && self.native.is_none()
                    && !matches!(self.status, Status::Failed | Status::Done) =>
            {
                self.status = Status::Waiting;
            }
            Event::PtyError => self.fail(),
            Event::ChildExit(code) if !code.success() => self.fail(),
            Event::Exit | Event::ChildExit(_) if self.agent.is_some() => *self = Self::default(),
            _ => {}
        }
        None
    }

    fn fail(&mut self) {
        *self = Self {
            status: Status::Failed,
            ..Self::default()
        };
    }

    pub(crate) fn foreground(&mut self, agent: Option<Agent>) {
        self.bind_foreground(agent, None);
    }

    pub(crate) fn owns_group(&self, agent: Agent, group: u32) -> bool {
        self.agent == Some(agent) && self.process_group == Some(group)
    }

    // Launcher hints have no process group. The first verified group binds
    // the hint without erasing a native event that preceded the monitor.
    pub(crate) fn bind_foreground(&mut self, agent: Option<Agent>, group: Option<u32>) -> bool {
        if self.agent != agent || self.process_group.zip(group).is_some_and(|(a, b)| a != b) {
            let replaced = self.agent.is_some();
            *self = Self {
                agent,
                process_group: group,
                ..Self::default()
            };
            return replaced;
        }
        self.process_group = group.or(self.process_group);
        false
    }

    pub(crate) fn command_exit(&mut self, code: u8) {
        *self = Self::default();
        if code != 0 && code != 130 {
            self.status = Status::Failed;
        }
    }

    fn title<'a>(&mut self, title: &'a str) -> Option<&'a str> {
        // Legacy control titles are untrusted, including when restored from a title stack.
        if title.starts_with("n2n:fg:")
            || title.starts_with("n2n:exit:")
            || title.starts_with("n2n:cwd:")
        {
            return None;
        }
        if let Some(agent) = self.agent {
            let (source, signal) = title_signal(title);
            // Even a bare client name can stop a spinner. Ignore foreign titles first.
            if source.is_some_and(|source| source != agent) {
                return None;
            }
            if self.native.is_some() {
                return signal.is_none().then_some(title);
            }
            let spinning = title.trim_start().starts_with(SPINNERS);
            if let Some(status) = signal {
                self.status = status;
                self.saw_busy = false;
                self.spinning = spinning;
                return None;
            } else if spinning && !self.spinning {
                self.status = Status::Running;
            } else if self.spinning
                && !spinning
                && self.status == Status::Running
                && self.footer != Some(Status::Running)
            {
                self.finish_animation();
            }
            self.spinning = spinning;
        }
        Some(title)
    }

    pub fn input(&mut self, bytes: &[u8]) -> bool {
        let old = self.status;
        if self
            .agent
            .is_some_and(|a| a.adapter().status.source == Source::Signed)
            && self.native.is_some()
        {
            // Enter may select a menu item or submit an empty prompt. Wait for the TUI.
            self.draft_enter = bytes == b"\r" && self.draft_input && old != Status::Waiting;
            if bytes != b"\r" {
                self.draft_input = bytes != b"\x03";
            }
            return false;
        }
        // Answering a dialog neither submits nor discards a pending draft.
        if old == Status::Waiting && bytes == b"\r" {
            if self.native.is_none() {
                self.status = if self.submitted {
                    Status::Running
                } else {
                    Status::Idle
                };
            }
            return self.status != old;
        }
        // A draft can arrive while the previous turn is still running, including a bracketed paste.
        self.draft_input = self.agent.is_some() && !matches!(bytes, b"\r" | b"\x03");
        if self.agent.is_none() || bytes == b"\x03" {
            if let Some(agent) = self.agent {
                self.states.of(agent).interrupt();
            }
            self.reply_preview = None;
            self.approval_cleared = false;
            self.native = None;
            self.status = Status::Idle;
            self.saw_busy = false;
            self.submitted = false;
        } else if bytes == b"\x1b" && old == Status::Waiting {
            // agy may clear progress before sending its idle event.
            self.submitted = false;
        } else if bytes == b"\r" {
            // An empty prompt or a local command starts no turn, so keep the status. Native
            // events report a real submit. Without them, or when one is lost, the footer does.
            self.entered = self.native.take().is_some();
            if self.session_id.is_none() {
                self.reply_preview = None;
                self.approval_cleared = false;
                self.submitted = true;
            }
        } else if matches!(old, Status::Done | Status::Failed) && !bytes.starts_with(b"\x1b") {
            // Keep old error text in the scrollback from overriding a new draft.
            self.native = self.native.map(|_| Status::Idle);
            self.status = Status::Idle;
        }
        old != self.status
    }

    /// Whether the client can go on although it reported that the turn is done.
    pub(crate) fn check_stop(&self) -> bool {
        self.native == Some(Status::Done) && self.agent.is_some_and(|a| a.adapter().status.hooks)
    }

    pub fn status(&mut self, grid: &Grid<Cell>) -> Status {
        let Some(agent) = self.agent else {
            return self.status;
        };
        let shown = Shown {
            native: self.native,
            submitted: self.submitted,
        };
        let decided = self.states.of(agent).screen(shown, &mut self.status, grid);
        if !decided && self.native.is_none() {
            let footer = agent.footer(grid);
            // The old prompt can remain visible after Enter until the next frame.
            if self.footer != footer {
                self.footer = footer;
                if let Some(signal) = footer
                    && !(self.entered && matches!(signal, Status::Failed | Status::Done))
                {
                    self.signal(signal);
                }
            }
            self.entered = false;
        }
        self.status
    }

    fn finish_animation(&mut self) {
        // Codex also briefly shows the working animation during startup.
        self.status = if self.submitted {
            Status::Done
        } else {
            Status::Idle
        };
        self.submitted = false;
    }

    fn signal(&mut self, signal: Status) {
        // Infer completion only when the work indicator disappears and the prompt returns.
        // Silence alone carries no status information.
        if signal == Status::Idle {
            if self.saw_busy {
                self.finish_animation();
            }
        } else {
            self.status = signal;
        }
        self.saw_busy = signal == Status::Running;
    }
}

fn title_signal(title: &str) -> (Option<Agent>, Option<Status>) {
    let title = title.trim().to_ascii_lowercase();
    let mut labels = title.split(['·', '|', ':']).map(str::trim);
    let first = labels.next().unwrap_or_default();
    let prefix = first.trim_start_matches(SPINNERS).trim_start();
    let source = Agent::ALL
        .into_iter()
        .find(|agent| agent.command() == prefix || agent.label().eq_ignore_ascii_case(prefix));
    let label = if source.is_some() {
        labels.next().unwrap_or_default()
    } else {
        first
    };
    let status = match label {
        "working" | "thinking" | "running" | "正在处理" => Status::Running,
        "needs input" | "waiting for input" | "approval required" | "等待确认" | "等待输入" => {
            Status::Waiting
        }
        "done" | "completed" | "task complete" | "已完成" => Status::Done,
        "failed" | "error" | "失败" => Status::Failed,
        _ => return (source, None),
    };
    (source, Some(status))
}

/// Whether a report of another conversation means the client switched to it. Only a
/// new turn or session does. Like Orca, a client that shows its open conversation
/// also switches when it rests on another valid conversation ID.
fn switches(agent: Agent, event: Reported, id: &str) -> bool {
    matches!(event, Reported::Start | Reported::Running)
        || agent.adapter().status.ids == crate::ai::status::Ids::Current
            && event == Reported::Idle
            && uuid::Uuid::try_parse(id).is_ok()
}

#[cfg(test)]
mod tests;
