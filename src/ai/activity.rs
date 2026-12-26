mod approvals;
mod title;

use super::status::{Clear, Source, Turn};
use crate::{Agent, SessionId};
use alacritty_terminal::{event::Event, grid::Grid, term::cell::Cell};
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
    approvals: approvals::Batch,
    // The approval dialog replaced the shortcut that a working Claude shows.
    dialog_shown: bool,
    // A subagent asked for approval. Only the screen shows when its dialog closes.
    subagent_asked: bool,
    // The status that the visible subagent dialog covers.
    covered: Option<Status>,
    // Enter ended the native status, so the next footer can show text from before it.
    entered: bool,
    claude_prompt: Option<String>,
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

    // A delayed interrupt must not discard another turn's pending approval.
    fn claude_turn(&mut self, event: &str, id: &str, prompt: &str) -> bool {
        if matches!(event, "start" | "running") {
            self.claude_prompt = (!prompt.is_empty()).then(|| prompt.to_owned());
            self.approvals = Default::default();
        } else if matches!(event, "done" | "failed" | "clear")
            && (id.is_empty() || self.session_id().is_none_or(|active| active == id))
        {
            if !prompt.is_empty() && self.claude_prompt.as_deref().is_some_and(|p| p != prompt) {
                return false;
            }
            self.approvals = Default::default();
        }
        true
    }

    /// Unsigned reports arrive in terminal output, where any program can print them.
    /// Like Orca's terminal status, they may report status but never set a conversation.
    /// A switch they report still ends the tracked one, which is no longer verified.
    pub(super) fn unsigned_event(&mut self, name: &str, event: &str, id: &str) -> bool {
        if name == "claude" && (event == "end" || self.ended_session.is_some()) {
            return false;
        }
        let id = if name == "claude" && event != "title" {
            let (id, prompt) = id.split_once(';').unwrap_or((id, ""));
            if !self.claude_turn(event, id, prompt) {
                return false;
            }
            id
        } else {
            id
        };
        // Unsigned hooks have no call keys. Keep an approval until the batch ends.
        let event = if name == "claude"
            && matches!(event, "post_tool" | "approval" | "subagent" | "batch")
        {
            if self.agent != Some(Agent::Claude)
                || self.session_id().is_some_and(|active| active != id)
            {
                return false;
            }
            match event {
                "subagent" => {
                    self.subagent_asked = true;
                    return true;
                }
                "approval" => {
                    self.approvals.unverified = Some(id.to_owned());
                    "waiting"
                }
                "batch" if self.approvals.unverified.as_deref() == Some(id) => {
                    self.approvals.unverified = None;
                    if self.approvals.waiting() {
                        return false;
                    }
                    "running"
                }
                "post_tool"
                    if self.native == Some(Status::Waiting) && !self.approvals.waiting() =>
                {
                    "running"
                }
                _ => return false,
            }
        } else {
            event
        };
        if event == "title" {
            // A title applies only to the conversation already tracked.
            return self.native_event(name, event, id);
        }
        let Some(tracked) = self.session_id() else {
            // Only the foreground client's reports can describe what this tab shows.
            self.unverified |=
                !id.is_empty() && self.agent.is_some_and(|agent| agent.command() == name);
            return self.native_event(name, event, "");
        };
        if id.is_empty() || tracked == id {
            return self.native_event(name, event, id);
        }
        let Some(agent) = Agent::from_command(name).filter(|a| self.agent == Some(*a)) else {
            return false;
        };
        if !switches(agent, event, id) {
            // A late report of another conversation, or a forged one.
            return false;
        }
        self.session_id = None;
        self.signed = false;
        self.unverified = true;
        self.conversation_title = None;
        self.native_event(name, event, "");
        true
    }

    pub(super) fn claude_update(&mut self, group: u32, event: &str, id: &str) -> bool {
        let (id, detail) = id.split_once(';').unwrap_or((id, ""));
        if !self.owns_group(Agent::Claude, group)
            || self.signed_id().map(SessionId::as_str) != Some(id)
        {
            return false;
        }
        if event != "end" {
            match event {
                "subagent" => {
                    self.subagent_asked = true;
                    return true;
                }
                "pre_tool" => self.approvals.start(detail),
                "approval" => {
                    let (key, preview) = detail.split_once(';').unwrap_or((detail, ""));
                    self.approvals.request(
                        key,
                        title::display_text(preview)
                            .filter(|text| !text.is_empty())
                            .map(Into::into),
                    );
                }
                "post_tool" => {
                    self.approvals.finish(detail);
                    if self.native != Some(Status::Waiting) {
                        return false;
                    }
                }
                "batch" => {
                    let waiting = self.approvals.waiting();
                    self.approvals = Default::default();
                    if !waiting {
                        return false;
                    }
                }
                _ => return false,
            }
            if self.approvals.waiting() {
                self.native_event("claude", "waiting", id);
                self.reply_preview = self.approvals.preview().map(|text| (Status::Waiting, text));
                return true;
            }
            if event == "pre_tool" && self.native == Some(Status::Waiting) {
                return false;
            }
            return self.native_event("claude", "running", id);
        }
        *self = Self {
            agent: self.agent,
            process_group: self.process_group,
            ended_session: self.signed_id().cloned(),
            native: Some(Status::Idle),
            ..Self::default()
        };
        true
    }

    pub(super) fn signed_event(&mut self, agent: Agent, event: &str, id: &str) {
        let event = if agent == Agent::Claude && event == "compact" {
            // The binding already selected the reporting process group.
            if self
                .signed_id()
                .or(self.ended_session.as_ref())
                .map(SessionId::as_str)
                == Some(id)
            {
                return;
            }
            "start"
        } else {
            event
        };
        let (id, prompt) =
            if agent == Agent::Claude && matches!(event, "running" | "failed" | "clear") {
                id.split_once(';').unwrap_or((id, ""))
            } else {
                (id, "")
            };
        if let Some(ended) = &self.ended_session {
            if id.is_empty() || !(event == "start" || (event == "running" && ended.as_str() != id))
            {
                return;
            }
            self.ended_session = None;
        }
        // Only signed completions and Claude questions can carry an excerpt. The
        // text must never be interpreted as a session ID or a terminal title.
        let (id, preview) = if event == "done" || (agent == Agent::Claude && event == "waiting") {
            id.split_once(';')
                .map_or((id, None), |(id, text)| (id, Some(text)))
        } else {
            (id, None)
        };
        if agent.adapter().status.source == Source::Signed {
            if event == "route" {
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
            if event == "title" {
                self.update_title(agent, id);
                return;
            }
            if self.signed_id().map(SessionId::as_str) != Some(id) {
                return;
            }
            // A signed turn start confirms Enter. Keep drafts typed after that key.
            if self.draft_enter && event == "running" {
                self.draft_input = false;
            }
            self.draft_enter = false;
        }
        if agent == Agent::Claude && !self.claude_turn(event, id, prompt) {
            return;
        }
        self.native_event(agent.command(), event, id);
        // A late completion from a different conversation cannot change ownership.
        if self.agent == Some(agent) && self.session_id() == Some(id) {
            self.signed = self.thread().is_some();
            if self.signed
                && let Some(encoded) = preview
            {
                self.reply_preview = title::display_text(encoded)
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

    // Structured events are scoped to this PTY. Only the foreground program can
    // own a turn. A command boundary is not an AI turn completion.
    pub fn native_event(&mut self, name: &str, event: &str, data: &str) -> bool {
        if name == "shell" {
            if event == "end" && self.agent.is_some() {
                *self = Self::default();
                return true;
            }
            return false;
        }
        let Some(agent) = Agent::from_command(name) else {
            return false;
        };
        let spec = &agent.adapter().status;
        // Owner reports are independently authenticated for this PTY.
        if spec.source == Source::Owner && event == "owner" {
            self.foreground(Some(agent));
        }
        if self.agent != Some(agent) {
            return false;
        }
        if event == "title" {
            return self.update_title(agent, data);
        }
        let id = data;
        if spec.source == Source::Owner && matches!(event, "owner" | "thread") {
            if self.session_id() != Some(id) {
                self.session_id = (!id.is_empty()).then(|| RuntimeId::new(agent, id));
            }
            self.signed = self.thread().is_some();
            return true;
        }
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
            "start" | "running" | "waiting" | "done" | "failed" | "clear"
        ) || (event == "idle" && old == Status::Waiting)
        {
            self.reply_preview = None;
        }
        let next = match event {
            "start" => {
                self.native = None;
                self.covered = None;
                self.submitted = false;
                self.approval_cleared = false;
                self.saw_busy = false;
                self.status = Status::Idle;
                return true;
            }
            "running" => Status::Running,
            "waiting" => Status::Waiting,
            "failed" => Status::Failed,
            "done" => Status::Done,
            // Dismissing an approval may return directly to the input prompt.
            "idle" if self.native == Some(Status::Waiting) => Status::Idle,
            "idle" if self.approval_cleared && matches!(old, Status::Running | Status::Waiting) => {
                Status::Idle
            }
            "idle" if spec.turn == Turn::ExplicitDone && self.native == Some(Status::Running) => {
                Status::Idle
            }
            "idle" if self.native == Some(Status::Running) && self.submitted => Status::Done,
            "clear" if spec.source == Source::Signed => Status::Idle,
            "clear" if spec.clear == Clear::Reset => {
                self.native = None;
                self.covered = None;
                self.submitted = false;
                self.saw_busy = false;
                self.status = Status::Idle;
                return old != self.status;
            }
            "clear" if self.native == Some(Status::Waiting) => {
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
            self.dialog_shown = false;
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
            self.approvals = Default::default();
            self.reply_preview = None;
            self.approval_cleared = false;
            self.native = None;
            self.covered = None;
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

    pub(crate) fn check_stop(&self) -> bool {
        self.agent == Some(Agent::Claude) && self.native == Some(Status::Done)
    }

    pub fn status(&mut self, grid: &Grid<Cell>) -> Status {
        if self.agent == Some(Agent::Claude) {
            match self.native {
                // No hook reports the answer to a dialog, and the approved tool can run for long.
                Some(Status::Waiting) if !super::adapters::claude_continuing(grid) => {
                    self.dialog_shown = true;
                    self.status = Status::Waiting;
                }
                Some(Status::Waiting) if self.dialog_shown => self.status = Status::Running,
                Some(native) if native != Status::Done => self.status = native,
                _ => {}
            }
        }
        if self.subagent_asked && super::adapters::claude_dialog(grid) {
            // The footer can report the dialog before the hook does.
            let before = match self.status {
                Status::Waiting if self.submitted => Status::Running,
                Status::Waiting => Status::Idle,
                status => status,
            };
            self.covered.get_or_insert(before);
            self.status = Status::Waiting;
            return self.status;
        }
        if let Some(status) = self.covered.take()
            && self.native.is_none()
        {
            self.status = status;
        }
        if self.check_stop() {
            // Keep the signed completion and preview pending until Claude stops.
            self.status = if super::adapters::claude_continuing(grid) {
                Status::Running
            } else {
                Status::Done
            };
        } else if let Some(agent) = self.agent
            && self.native.is_none()
        {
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
fn switches(agent: Agent, event: &str, id: &str) -> bool {
    matches!(event, "start" | "running")
        || agent.adapter().status.ids == crate::ai::status::Ids::Current
            && event == "idle"
            && uuid::Uuid::try_parse(id).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::index::{Column, Line};

    fn screen(lines: &[&str]) -> Grid<Cell> {
        let mut grid: Grid<Cell> = Grid::new(lines.len(), 80, 0);
        for (row, line) in lines.iter().enumerate() {
            for (column, c) in line.chars().enumerate() {
                grid[Line(row as i32)][Column(column)].c = c;
            }
        }
        grid
    }

    #[test]
    fn only_the_selected_adapter_interprets_its_custom_footer() {
        let spinner = screen(&["⠋ Working", "────────"]);
        let shortcuts = screen(&["esc to cancel   auto"]);
        for agent in Agent::ALL {
            assert_eq!(
                agent.footer(&spinner),
                (agent == Agent::Pi).then_some(Status::Running),
                "{agent:?}"
            );
            assert_eq!(
                agent.footer(&shortcuts),
                (agent == Agent::Antigravity).then_some(Status::Running),
                "{agent:?}"
            );
        }
    }

    #[test]
    fn status_titles_are_scoped_to_the_current_client() {
        for foreground in Agent::ALL {
            for source in Agent::ALL {
                for label in [source.command(), source.label()] {
                    let mut activity = Activity::default();
                    activity.foreground(Some(foreground));
                    if source != foreground {
                        let stale = Event::Title(format!("⠙ {label} · Working"));
                        assert_eq!(activity.event(&stale), None);
                        assert_eq!(activity.current(), Status::Idle);
                    }
                    activity.input(b"\r");
                    if source != foreground {
                        activity.event(&Event::Title(format!("⠙ {label}")));
                        activity.event(&Event::Title(label.into()));
                        // Enter alone starts no turn.
                        assert_eq!(
                            activity.current(),
                            Status::Idle,
                            "{label} -> {foreground:?}"
                        );
                    }
                    activity.event(&Event::Title("⠋ Working".into()));
                    if source != foreground {
                        assert_eq!(activity.event(&Event::Title(label.into())), None);
                        assert_eq!(activity.current(), Status::Running);
                    }
                    let title = Event::Title(format!("{label}: Done"));
                    assert_eq!(activity.event(&title), None);
                    assert_eq!(
                        activity.current(),
                        if source == foreground {
                            Status::Done
                        } else {
                            Status::Running
                        },
                        "{label} -> {foreground:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn codex_thread_changes_are_isolated_from_turn_status() {
        let mut terminal = Activity::default();
        terminal.native_event("codex", "owner", "first");
        terminal.native_event("codex", "running", "");
        terminal.native_event("codex", "thread", "second");
        assert_eq!(terminal.session_id(), Some("second"));
        assert_eq!(terminal.current(), Status::Running);
        terminal.native_event("codex", "thread", "");
        assert_eq!(terminal.session_id(), None);
        assert_eq!(terminal.current(), Status::Running);
        terminal.foreground(Some(Agent::Claude));
        assert!(!terminal.native_event("codex", "thread", "late"));
        assert_eq!(terminal.agent(), Some(Agent::Claude));
        assert_eq!(terminal.session_id(), None);
    }

    fn pi_id(value: u128) -> SessionId {
        SessionId::parse(Agent::Pi, &uuid::Uuid::from_u128(value).to_string()).unwrap()
    }

    #[test]
    fn transient_and_unsigned_owners_cannot_inherit_a_signature() {
        let mut a = Activity::default();
        let first = pi_id(7);
        let second = pi_id(8);
        a.foreground(Some(Agent::Pi));
        a.signed_event(Agent::Pi, "running", first.as_str());
        assert_eq!(a.signed_id(), Some(&first));
        a.signed_event(Agent::Pi, "start", "draft");
        let owner = a.input_owner();
        assert_eq!(a.session_id(), Some("draft"));
        assert!(a.thread().is_none() && a.signed_id().is_none());
        a.native_event("pi", "running", "other");
        assert!(owner != a.input_owner());
        a.native_event("pi", "running", second.as_str());
        a.signed_event(Agent::Pi, "done", first.as_str());
        assert_eq!(a.thread(), Some(&second));
        assert!(a.signed_id().is_none());
        a.signed_event(Agent::Pi, "done", second.as_str());
        assert_eq!(a.signed_id(), Some(&second));
    }

    #[test]
    fn signed_turn_requires_confirmation_before_releasing_a_draft() {
        let mut a = Activity::default();
        let agent = Agent::OpenCode;
        let id = SessionId::parse(agent, "ses_012345abcdefABCxyz01234567").unwrap();
        a.foreground(Some(agent));
        a.signed_event(agent, "route", id.as_str());
        a.signed_event(agent, "done", id.as_str());
        a.input(b"@file");
        a.input(b"\r");
        assert!(!a.completed(agent, &id));
        a.signed_event(agent, "running", id.as_str());
        a.signed_event(agent, "done", id.as_str());
        assert!(a.completed(agent, &id));
        a.input(b"first");
        a.input(b"\r");
        a.input(b"next");
        a.signed_event(agent, "running", id.as_str());
        a.signed_event(agent, "done", id.as_str());
        assert!(!a.completed(agent, &id));
    }

    #[test]
    fn unsent_draft_prevents_sleep_even_if_completion_arrives_later() {
        let mut a = Activity::default();
        let id = pi_id(7);
        let thread = id.as_str();
        a.foreground(Some(Agent::Pi));
        assert!(a.native_event("pi", "running", thread));
        a.input(b"draft");
        assert!(a.native_event("pi", "done", thread));
        assert!(!a.completed(Agent::Pi, &id));
        a.input(b"\r");
        a.native_event("pi", "running", thread);
        a.native_event("pi", "done", thread);
        assert!(a.completed(Agent::Pi, &id));
        assert!(!a.completed(Agent::Pi, &pi_id(8)));
        a.input(b"\x1b[200~draft\x1b[201~");
        assert!(!a.completed(Agent::Pi, &id));
    }

    #[test]
    fn authoritative_turns_ignore_stale_grid_titles_and_other_sessions() {
        let mut a = Activity::default();
        a.foreground(Some(Agent::Pi));
        assert!(a.native_event("pi", "start", "old"));
        assert!(a.native_event("pi", "running", "new"));
        assert!(!a.native_event("pi", "done", "old"));
        assert!(!a.native_event("claude", "done", "new"));
        a.event(&Event::Title("Pi · Done".into()));
        assert_eq!(a.status(&screen(&["error: old output"])), Status::Running);
        assert!(a.native_event("pi", "done", "new"));
        a.event(&Event::Bell);
        assert_eq!(a.status(&screen(&["⠙ Working"])), Status::Done);
        assert!(a.input(b"x"));
        assert_eq!(a.current(), Status::Idle);
        a.native_event("pi", "running", "new");
        assert!(a.native_event("pi", "clear", "new"));
        assert_eq!(a.current(), Status::Idle);
        assert!(a.native_event("shell", "end", ""));
        assert!(a.session_id.is_none() && a.agent().is_none());
        assert!(!a.native_event("pi", "done", "new"));
    }

    #[test]
    fn startup_confirmation_is_not_a_submission() {
        let mut a = Activity::default();
        a.foreground(Some(Agent::Codex));
        a.native_event("codex", "waiting", "");
        a.input(b"\r");
        assert!(!a.submitted);
        a.native_event("codex", "clear", "");
        a.native_event("codex", "idle", "");
        assert_eq!(a.current(), Status::Idle);

        a.input(b"\r");
        a.native_event("codex", "running", "");
        a.native_event("codex", "waiting", "");
        a.input(b"\r");
        a.native_event("codex", "clear", "");
        assert_eq!(a.current(), Status::Running);
        a.native_event("codex", "running", "");
        a.native_event("codex", "done", "");
        assert_eq!(a.current(), Status::Done);
    }

    #[test]
    fn approval_preserves_an_existing_draft_but_does_not_create_one() {
        let id = pi_id(7);
        let thread = id.as_str();
        for draft in [false, true] {
            let mut a = Activity::default();
            a.foreground(Some(Agent::Pi));
            a.native_event("pi", "running", thread);
            if draft {
                a.input(b"next turn");
            }
            a.native_event("pi", "waiting", thread);
            a.input(b"\r");
            a.native_event("pi", "running", thread);
            a.native_event("pi", "done", thread);
            assert_eq!(a.completed(Agent::Pi, &id), !draft);
        }
    }

    fn after_approval_clear(agent: &str, draft: bool) -> Activity {
        let mut a = Activity::default();
        a.foreground(Agent::from_command(agent));
        a.input(b"\r");
        a.native_event(agent, "running", "");
        if draft {
            a.input(b"next turn");
        }
        a.native_event(agent, "waiting", "");
        a.input(b"\r");
        a.native_event(agent, "clear", "");
        assert_eq!(a.current(), Status::Running);
        a
    }

    #[test]
    fn cleared_approval_preserves_footer_fallback_and_ignores_late_idle() {
        for agent in ["codex", "agy"] {
            let mut a = after_approval_clear(agent, false);
            assert_eq!(a.status(&screen(&["API Error: 403"])), Status::Failed);
            assert!(!a.native_event(agent, "idle", ""));
            assert_eq!(a.current(), Status::Failed);
            a.input(b"\r");
            assert!(!a.native_event(agent, "idle", ""));
            assert_eq!(a.current(), Status::Failed);
            a.native_event(agent, "running", "");
            assert_eq!(a.current(), Status::Running);
        }
    }

    #[test]
    fn cleared_approval_can_return_to_idle_or_resume_without_losing_a_draft() {
        for agent in ["codex", "agy"] {
            for resume in [false, true] {
                let mut a = after_approval_clear(agent, true);
                if resume {
                    a.native_event(agent, "running", "");
                    a.native_event(agent, "done", "");
                    assert_eq!(a.current(), Status::Done, "{agent}");
                } else {
                    a.native_event(agent, "idle", "");
                    assert_eq!(a.current(), Status::Idle, "{agent}");
                }
                assert!(!a.submitted && a.draft_input);
            }
        }
    }

    #[test]
    fn claude_question_stays_with_its_signed_wait() {
        let mut a = Activity::default();
        let id = uuid::Uuid::from_u128(5).to_string();
        let other = uuid::Uuid::from_u128(6).to_string();
        a.foreground(Some(Agent::Claude));
        a.signed_event(Agent::Claude, "start", &id);
        a.signed_event(Agent::Claude, "waiting", &format!("{id};5Lit5paH"));
        assert_eq!(a.current(), Status::Waiting);
        assert_eq!(a.reply_preview().as_deref(), Some("中文"));
        a.signed_event(Agent::Claude, "waiting", &format!("{other};WA=="));
        assert_eq!(a.reply_preview().as_deref(), Some("中文"));
        a.signed_event(Agent::Claude, "waiting", &id);
        assert!(a.reply_preview().is_none());
        a.signed_event(Agent::Claude, "waiting", &format!("{id};WA=="));
        a.signed_event(Agent::Claude, "done", &id);
        assert!(a.reply_preview().is_none());
        a.signed_event(Agent::Claude, "done", &format!("{id};WA=="));
        a.input(b"\r");
        a.event(&Event::Title("Claude Code · Waiting for input".into()));
        assert_eq!(a.current(), Status::Waiting);
        assert!(a.reply_preview().is_none());
    }

    #[test]
    fn claude_enter_waits_for_the_submit_hook() {
        let prompt = screen(&["❯ ", "? for shortcuts"]);
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        a.native_event("claude", "start", &uuid::Uuid::from_u128(5).to_string());
        assert_eq!(a.status(&prompt), Status::Idle);
        a.input(b"\r");
        for _ in 0..100 {
            a.status(&prompt);
        }
        assert_eq!(a.status(&prompt), Status::Idle);
        let id = uuid::Uuid::from_u128(5).to_string();
        a.input(b"\r");
        a.native_event("claude", "running", &id);
        assert_eq!(a.status(&prompt), Status::Running);
        a.native_event("claude", "done", &id);
        assert_eq!(a.status(&prompt), Status::Done);
        a.input(b"\r");
        assert_eq!(a.status(&prompt), Status::Done);
    }

    #[test]
    fn an_empty_enter_starts_no_turn_in_any_client() {
        let prompt = screen(&["› Ask anything", "? for shortcuts"]);
        for agent in [Agent::Codex, Agent::Pi, Agent::Antigravity] {
            let id = uuid::Uuid::from_u128(5).to_string();
            let name = agent.command();
            let mut a = Activity::default();
            a.foreground(Some(agent));
            a.native_event(name, "idle", &id);
            a.status(&prompt);
            a.input(b"\r");
            a.native_event(name, "idle", &id);
            assert_eq!(a.status(&prompt), Status::Idle, "{agent:?}");
            a.native_event(name, "running", &id);
            a.native_event(name, "done", &id);
            a.input(b"\r");
            assert_eq!(a.status(&prompt), Status::Done, "{agent:?}");
        }
    }

    #[test]
    fn enter_does_not_report_old_text_above_the_prompt() {
        let id = uuid::Uuid::from_u128(5).to_string();
        for line in ["■ Conversation interrupted", "─ Worked for 3s"] {
            let prompt = screen(&[line, "› Ask anything", "? for shortcuts"]);
            let busy = screen(&["• Working (esc to interrupt)", "› Ask anything"]);
            let mut a = Activity::default();
            a.foreground(Some(Agent::Codex));
            a.native_event("codex", "running", &id);
            a.native_event("codex", "idle", &id);
            assert_eq!(a.status(&prompt), Status::Idle);
            a.input(b"\r");
            assert_eq!(a.status(&prompt), Status::Idle, "{line}");
            assert_eq!(a.status(&prompt), Status::Idle, "{line}");
            // The footer still reports a turn whose native event was lost, and its result.
            assert_eq!(a.status(&busy), Status::Running);
            assert_ne!(a.status(&prompt), Status::Running);
        }
    }

    const APPROVAL: [&str; 6] = [
        "──────────",
        "Bash command",
        "Do you want to proceed?",
        "❯ 1. Yes",
        "  2. No",
        "tab to amend · esc to cancel",
    ];

    #[test]
    fn claude_runs_again_as_soon_as_an_approval_is_answered() {
        let id = uuid::Uuid::from_u128(5).to_string();
        let busy = screen(&[
            "──────────",
            "❯ ",
            "──────────",
            "manual mode on · esc to interrupt",
        ]);
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        a.bind_foreground(Some(Agent::Claude), Some(42));
        a.signed_event(Agent::Claude, "running", &id);
        a.status(&busy);
        for call in ["a", "b"] {
            a.claude_update(42, "pre_tool", &format!("{id};{call};{call}"));
            a.claude_update(42, "approval", &format!("{id};{call}"));
        }
        // The hook can report before Claude draws the dialog.
        assert_eq!(a.status(&busy), Status::Waiting);
        assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
        assert_eq!(a.status(&busy), Status::Running);
        // The next queued dialog waits again.
        assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
        assert_eq!(a.status(&busy), Status::Running);
        a.claude_update(42, "post_tool", &format!("{id};a"));
        a.claude_update(42, "post_tool", &format!("{id};b"));
        assert_eq!(
            (a.status(&busy), a.native),
            (Status::Running, Some(Status::Running))
        );
        a.claude_update(42, "approval", &format!("{id};c"));
        assert_eq!(a.status(&busy), Status::Waiting);
    }

    #[test]
    fn claude_subagent_approval_waits_while_its_dialog_is_visible() {
        let id = uuid::Uuid::from_u128(5).to_string();
        let idle = screen(&[
            "──────────",
            "❯ 1. my draft",
            "──────────",
            "? for shortcuts",
        ]);
        for signed in [true, false] {
            for event in ["running", "done"] {
                let mut a = Activity::default();
                a.foreground(Some(Agent::Claude));
                a.bind_foreground(Some(Agent::Claude), Some(42));
                a.signed_event(Agent::Claude, "running", &id);
                a.signed_event(Agent::Claude, event, &id);
                let before = a.status(&idle);
                assert_eq!(a.status(&screen(&APPROVAL)), before);
                if signed {
                    a.claude_update(42, "subagent", &id);
                } else {
                    a.unsigned_event("claude", "subagent", &id);
                }
                assert_eq!(a.status(&idle), before);
                assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
                assert!(!a.completed(Agent::Claude, a.thread().unwrap()));
                assert_eq!(a.status(&idle), before);
            }
        }
    }

    #[test]
    fn claude_subagent_approval_ends_with_its_dialog() {
        let id = uuid::Uuid::from_u128(5).to_string();
        let idle = screen(&["──────────", "❯ ", "──────────", "? for shortcuts"]);
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        a.bind_foreground(Some(Agent::Claude), Some(42));
        a.signed_event(Agent::Claude, "running", &id);
        a.signed_event(Agent::Claude, "done", &id);
        assert_eq!(a.status(&idle), Status::Done);
        // Two agents ask at once. Claude can redraw between or during their dialogs.
        a.claude_update(42, "subagent", &id);
        a.claude_update(42, "subagent", &id);
        for _ in 0..4 {
            assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
            assert_eq!(a.status(&idle), Status::Done);
        }
        // A menu that lists numbered options is no approval.
        let menu = screen(&["Select model", "❯ 1. Default", "  2. Opus", "esc to exit"]);
        assert_eq!(a.status(&menu), Status::Done);
        // A local command such as /usage leaves only the footer to report.
        a.input(b"/usage");
        a.input(b"\r");
        let before = a.status(&idle);
        a.claude_update(42, "subagent", &id);
        assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
        a.input(b"1");
        assert_eq!(a.status(&idle), before);
        // Claude can draw the dialog before the hook reports.
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        a.bind_foreground(Some(Agent::Claude), Some(42));
        a.signed_event(Agent::Claude, "running", &id);
        a.signed_event(Agent::Claude, "done", &id);
        a.input(b"/usage");
        a.input(b"\r");
        a.status(&idle);
        assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
        a.claude_update(42, "subagent", &id);
        assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
        a.input(b"1");
        assert_eq!(a.status(&idle), Status::Idle);
        // Interrupting the turn under the dialog must not bring it back.
        a.signed_event(Agent::Claude, "running", &id);
        assert_eq!(a.status(&screen(&APPROVAL)), Status::Waiting);
        a.input(b"\x03");
        assert_eq!(a.status(&idle), Status::Idle);
    }

    #[test]
    fn claude_without_hooks_keeps_its_status_on_an_empty_enter() {
        // Claude started with arguments runs without ZoneTerm's hooks. Only its screen reports.
        let prompt = screen(&["❯ ", "? for shortcuts"]);
        let busy = screen(&["✻ Thinking… (esc to interrupt)", "❯ "]);
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        a.input(b"\r");
        assert_eq!(a.status(&busy), Status::Running);
        assert_eq!(a.status(&prompt), Status::Done);
        a.input(b"\r");
        for _ in 0..100 {
            a.status(&prompt);
        }
        assert_eq!(a.status(&prompt), Status::Done);
        a.input(b"\r");
        assert_eq!(a.status(&busy), Status::Running);
        assert_eq!(a.status(&prompt), Status::Done);
    }

    #[test]
    fn claude_stop_can_continue_without_a_new_submit() {
        let id = uuid::Uuid::from_u128(5).to_string();
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        a.signed_event(Agent::Claude, "running", &id);
        a.signed_event(Agent::Claude, "done", &format!("{id};WA=="));
        let busy = screen(&[
            "✻ Thinking…",
            "❯ ",
            "bypass permissions on · esc to interrupt",
        ]);
        assert_eq!(a.status(&busy), Status::Running);
        assert!(a.reply_preview().is_none());
        assert!(!a.completed(Agent::Claude, a.thread().unwrap()));
        a.signed_event(Agent::Claude, "done", &format!("{id};WQ=="));
        assert_eq!(a.status(&busy), Status::Running);
        let idle = screen(&["esc to interrupt", "❯ ", "? for shortcuts"]);
        assert_eq!(a.status(&idle), Status::Done);
        assert_eq!(a.reply_preview().as_deref(), Some("Y"));
        assert!(a.completed(Agent::Claude, a.thread().unwrap()));
        a.signed_event(Agent::Claude, "waiting", &id);
        assert_eq!(a.status(&busy), Status::Waiting);
        a.signed_event(Agent::Claude, "failed", &id);
        assert_eq!(a.status(&busy), Status::Failed);
    }

    #[test]
    fn claude_footer_still_shows_a_turn_whose_submit_hook_was_lost() {
        let id = uuid::Uuid::from_u128(5).to_string();
        let prompt = screen(&["❯ ", "? for shortcuts"]);
        let busy = screen(&["✻ Thinking… (esc to interrupt)", "❯ "]);
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        a.native_event("claude", "start", &id);
        a.input(b"\r");
        a.native_event("claude", "running", &id);
        a.native_event("claude", "done", &id);
        assert_eq!(a.status(&prompt), Status::Done);
        // The next submit hook times out; only the screen shows the turn.
        a.input(b"\r");
        assert_eq!(a.status(&prompt), Status::Done);
        assert_eq!(a.status(&busy), Status::Running);
        a.native_event("claude", "done", &id);
        assert_eq!(a.status(&prompt), Status::Done);
    }

    #[test]
    fn unsigned_claude_approval_waits_for_its_batch() {
        use crate::ai::identity::Binding;
        let mut binding = Binding::new("this-pty".into());
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        binding.dispatch(&mut a, b"7502;claude;approval;one");
        binding.dispatch(&mut a, b"7502;claude;post_tool;one");
        binding.dispatch(&mut a, b"7502;claude;batch;two");
        assert_eq!(a.current(), Status::Waiting);
        binding.dispatch(&mut a, b"7502;claude;batch;one");
        assert_eq!((a.current(), a.session_id()), (Status::Running, None));
        binding.dispatch(&mut a, b"7502;claude;approval;one");
        binding.dispatch(&mut a, b"7502;claude;done;one");
        binding.dispatch(&mut a, b"7502;claude;batch;one");
        assert_eq!(a.current(), Status::Done);
    }

    #[test]
    fn unsigned_claude_tool_result_clears_waiting_without_switching_sessions() {
        use crate::ai::identity::Binding;
        let mut binding = Binding::new("this-pty".into());
        let mut a = Activity::default();
        a.foreground(Some(Agent::Claude));
        binding.dispatch(&mut a, b"7502;claude;waiting;one");
        assert_eq!(a.current(), Status::Waiting);
        binding.dispatch(&mut a, b"7502;claude;post_tool;one");
        assert_eq!((a.current(), a.session_id()), (Status::Running, None));

        let id = uuid::Uuid::from_u128(1).to_string();
        a.signed_event(Agent::Claude, "start", &id);
        a.signed_event(Agent::Claude, "waiting", &id);
        binding.dispatch(&mut a, b"7502;claude;post_tool;other");
        assert_eq!(a.current(), Status::Waiting);
        binding.dispatch(&mut a, format!("7502;claude;post_tool;{id}").as_bytes());
        assert_eq!(a.current(), Status::Running);
        assert_eq!(a.signed_id().map(SessionId::as_str), Some(id.as_str()));
    }

    #[test]
    fn unsigned_reports_never_change_the_conversation() {
        use crate::ai::identity::{Binding, signature};
        let x = uuid::Uuid::from_u128(1).to_string();
        let y = uuid::Uuid::from_u128(2).to_string();
        let mut a = Activity::default();
        let mut binding = Binding::new("this-pty".into());
        let mut send = |a: &mut Activity, body: &str| {
            binding.dispatch(a, body.as_bytes());
        };
        let signed = |body: &str| format!("7506;{body}:{}", signature(body, b"this-pty"));
        send(&mut a, &signed("fg:claude:13"));
        send(&mut a, &signed(&format!("source:claude:13:start:{x}")));
        assert_eq!(a.signed_id().map(SessionId::as_str), Some(x.as_str()));
        // Terminal output can carry these bytes. A late or forged report of another
        // conversation changes nothing.
        send(&mut a, &format!("7502;claude;done;{y}"));
        assert_eq!(a.signed_id().map(SessionId::as_str), Some(x.as_str()));
        send(&mut a, &format!("7502;claude;running;{x}"));
        assert_eq!(a.current(), Status::Running);
        assert_eq!(a.signed_id().map(SessionId::as_str), Some(x.as_str()));
        // A reported switch ends the verified binding but never sets another one.
        send(&mut a, &format!("7502;claude;start;{y}"));
        assert_eq!((a.session_id(), a.signed_id()), (None, None));
        send(&mut a, &format!("7502;claude;running;{y}"));
        assert_eq!((a.session_id(), a.current()), (None, Status::Running));
        // A late signed report of the old conversation cannot bind it again.
        send(&mut a, &signed(&format!("source:claude:13:done:{x}")));
        assert_eq!((a.session_id(), a.signed_id()), (None, None));
        send(&mut a, &signed(&format!("source:claude:13:running:{y}")));
        assert_eq!(a.signed_id().map(SessionId::as_str), Some(y.as_str()));
        let mut b = Activity::default();
        b.foreground(Some(Agent::Claude));
        Binding::new("this-pty".into())
            .dispatch(&mut b, format!("7502;claude;running;{y}").as_bytes());
        assert_eq!((b.session_id(), b.current()), (None, Status::Running));
        assert!(b.unverified());
        // Another client's report, e.g. a log printed in the shell, says nothing here.
        let mut c = Activity::default();
        c.foreground(Some(Agent::Claude));
        Binding::new("this-pty".into()).dispatch(&mut c, format!("7502;pi;idle;{y}").as_bytes());
        assert!(!c.unverified());
    }

    #[test]
    fn agy_switches_only_on_an_idle_report_of_another_uuid() {
        let x = uuid::Uuid::from_u128(1).to_string();
        let y = uuid::Uuid::from_u128(2).to_string();
        let mut a = Activity::default();
        a.foreground(Some(Agent::Antigravity));
        a.native_event("agy", "running", &x);
        for (event, id) in [
            ("waiting", y.as_str()),
            ("failed", y.as_str()),
            ("idle", "not-a-uuid"),
        ] {
            a.native_event("agy", event, id);
            assert_eq!(a.session_id(), Some(x.as_str()), "{event} {id}");
        }
        a.native_event("agy", "idle", &y);
        assert_eq!(a.session_id(), Some(y.as_str()));
    }

    #[test]
    fn agy_resume_follows_the_conversation_its_status_line_shows() {
        let x = uuid::Uuid::from_u128(1).to_string();
        let y = uuid::Uuid::from_u128(2).to_string();
        let mut a = Activity::default();
        a.foreground(Some(Agent::Antigravity));
        a.input(b"\r");
        a.native_event("agy", "running", &x);
        a.native_event("agy", "idle", &x);
        a.conversation_title = Some("old".into());
        assert_eq!(a.session_id(), Some(x.as_str()));
        // /resume reported no conversation, then the resumed one, both idle.
        a.native_event("agy", "idle", "");
        assert_eq!(a.session_id(), Some(x.as_str()));
        a.native_event("agy", "idle", &y);
        assert_eq!(a.session_id(), Some(y.as_str()));
        assert!(a.conversation_title.is_none());
        assert_eq!(a.current(), Status::Done);
        // Claude still keeps its ID until a new session or turn.
        let mut c = Activity::default();
        c.foreground(Some(Agent::Claude));
        c.native_event("claude", "start", &x);
        c.native_event("claude", "done", &y);
        assert_eq!(c.session_id(), Some(x.as_str()));
    }

    #[test]
    fn waiting_progress_clear_is_not_completion() {
        let mut a = Activity::default();
        a.foreground(Some(Agent::Antigravity));
        a.native_event("agy", "waiting", "");
        assert!(a.native_event("agy", "idle", ""));
        assert_eq!(a.current(), Status::Idle);
        a.input(b"\r");
        a.native_event("agy", "running", "one");
        assert!(!a.native_event("agy", "clear", ""));
        assert_eq!(a.current(), Status::Running);
        assert!(a.native_event("agy", "waiting", "one"));
        assert_eq!(a.current(), Status::Waiting);
        assert!(a.native_event("agy", "clear", ""));
        assert_eq!(a.current(), Status::Running);
        a.native_event("agy", "running", "one");
        assert!(a.native_event("agy", "idle", "one"));
        assert_eq!(a.current(), Status::Done);
        assert!(!a.native_event("agy", "idle", "one"));
        a.foreground(Some(Agent::Codex));
        assert!(a.session_id.is_none());
        a.native_event("codex", "running", "");
        a.native_event("codex", "failed", "");
        assert_eq!(a.current(), Status::Failed);
    }

    #[test]
    fn cancelling_approval_is_not_a_successful_turn() {
        for (agent, events) in [
            ("codex", ["running", "idle"]),
            ("agy", ["idle", "clear"]),
            ("agy", ["clear", "idle"]),
        ] {
            let mut a = Activity::default();
            a.foreground(Agent::from_command(agent));
            a.input(b"\r");
            a.native_event(agent, "running", "one");
            a.native_event(agent, "waiting", "one");
            a.input(b"\x1b");
            for event in events {
                a.native_event(agent, event, "one");
            }
            assert_eq!(a.current(), Status::Idle, "{agent}");
            assert!(!a.submitted);
            a.input(b"\r");
            a.native_event(agent, "running", "one");
            a.native_event(agent, "done", "one");
            a.native_event(agent, "idle", "one");
            assert_eq!(a.current(), Status::Done);
        }
    }

    #[test]
    fn pi_permission_prompt_and_old_errors_do_not_mask_a_new_draft() {
        let mut a = Activity::default();
        a.foreground(Some(Agent::Pi));
        a.native_event("pi", "running", "one");
        a.native_event("pi", "waiting", "one");
        assert_eq!(a.status(&screen(&["⠋ Working"])), Status::Waiting);
        a.native_event("pi", "running", "one");
        assert_eq!(a.current(), Status::Running);
        a.native_event("pi", "failed", "one");
        assert_eq!(a.current(), Status::Failed);
        assert!(a.input(b"z"));
        assert_eq!(
            a.status(&screen(&["Error: Retry failed", "────────"])),
            Status::Idle
        );
        a.input(b"\r");
        a.native_event("pi", "running", "one");
        a.native_event("pi", "failed", "one");
        assert_eq!(a.current(), Status::Failed);
    }

    #[test]
    fn agy_footer_tracks_consecutive_turns_even_above_blank_rows() {
        for row in [8, 47] {
            let mut lines = [""; 48];
            lines[row] = "  ? for shortcuts   auto · Gemini 4 Neon · high";
            let idle = screen(&lines);
            lines[row] = "  esc to cancel   auto · Gemini 4 Neon · high";
            let busy = screen(&lines);
            let mut a = Activity::default();
            a.foreground(Some(Agent::Antigravity));
            assert_eq!(a.status(&idle), Status::Idle);
            for _ in 0..2 {
                a.input(b"\r");
                assert_ne!(a.status(&idle), Status::Running);
                assert_eq!(a.status(&busy), Status::Running);
                assert_eq!(a.status(&idle), Status::Done);
                assert_eq!(a.status(&idle), Status::Done);
            }
        }
    }

    #[test]
    fn agy_shortcut_phrases_in_answers_are_not_footer_signals() {
        for line in [
            "Use esc to cancel a running request.",
            "Press ? for shortcuts in the command line.",
            "esc to cancel a request",
            "? for shortcuts in the menu",
        ] {
            assert_eq!(Agent::Antigravity.footer(&screen(&[line])), None);
        }
        let grid = screen(&["esc to cancel", "? for shortcuts", "another line"]);
        assert_eq!(Agent::Antigravity.footer(&grid), None);
    }

    #[test]
    fn agy_directory_prompt_can_appear_above_the_footer() {
        let mut lines = [""; 24];
        lines[4] = "Do you trust this directory?";
        assert_eq!(Agent::Antigravity.footer(&screen(&lines)), None);
        lines[9] = "Confirm";
        assert_eq!(
            Agent::Antigravity.footer(&screen(&lines)),
            Some(Status::Waiting)
        );
    }

    #[test]
    fn only_foreground_agents_track_turns() {
        let mut a = Activity::default();
        let busy = screen(&["• Working (4s • esc to interrupt)", "› "]);
        let prompt = screen(&["› "]);
        a.event(&Event::Bell);
        assert_eq!(a.status(&busy), Status::Idle);
        a.foreground(Some(Agent::Codex));
        assert_eq!(a.status(&prompt), Status::Idle);
        a.input(b"\r");
        assert_eq!(a.status(&prompt), Status::Idle);
        assert_eq!(a.status(&busy), Status::Running);
        assert_eq!(a.status(&screen(&["Enter to confirm"])), Status::Waiting);
        assert!(a.input(b"\r"));
        assert_eq!(a.status(&screen(&["Enter to confirm"])), Status::Running);
        assert_eq!(a.status(&busy), Status::Running);
        assert_eq!(a.status(&prompt), Status::Done);
        a.event(&Event::Bell);
        assert_eq!(a.status(&prompt), Status::Done);
        assert!(a.input(b"x"));
        assert_eq!(a.status(&prompt), Status::Idle);
        a.foreground(None);
        assert_eq!(a.status(&busy), Status::Idle);
    }

    #[test]
    fn title_animation_tracks_the_turn_across_cwd_updates() {
        let mut a = Activity::default();
        let grid = screen(&["› "]);
        a.foreground(Some(Agent::Codex));
        a.event(&Event::Title("⠙ Codex".into()));
        a.event(&Event::Title("Codex".into()));
        assert_eq!(a.status(&grid), Status::Idle);
        a.input(b"\r");
        a.event(&Event::Title("⠏ 修复登录流程".into()));
        assert_eq!(a.status(&grid), Status::Running);
        a.event(&Event::Title("n2n:cwd:/tmp".into()));
        assert_eq!(a.status(&grid), Status::Running);
        a.event(&Event::Title("修复登录流程".into()));
        assert_eq!(a.status(&grid), Status::Done);
    }

    #[test]
    fn pi_working_indicator_and_title_signals() {
        let mut a = Activity::default();
        a.foreground(Some(Agent::Pi));
        a.input(b"\r");
        a.event(&Event::Title("Pi · Working".into()));
        let idle = screen(&["──────────"]);
        assert_eq!(a.status(&idle), Status::Running);
        assert_eq!(
            a.status(&screen(&["⠙ Working", "──────────"])),
            Status::Running
        );
        a.event(&Event::Bell);
        assert_eq!(a.status(&idle), Status::Done);
        a.command_exit(0);
        assert_eq!(a.status(&idle), Status::Idle);
    }

    #[test]
    fn explicit_notifications_and_command_failures() {
        let mut a = Activity::default();
        let grid = screen(&["error handling is done"]);
        a.foreground(Some(Agent::Claude));
        a.event(&Event::Bell);
        assert_eq!(a.status(&grid), Status::Waiting);
        a.event(&Event::Title("Working · 项目".into()));
        assert_eq!(a.status(&grid), Status::Running);
        a.event(&Event::Title("n2n:cwd:/done".into()));
        assert_eq!(a.status(&grid), Status::Running);
        assert_eq!(a.status(&screen(&["API Error: 403"])), Status::Failed);
        a.command_exit(127);
        a.foreground(None);
        assert_eq!(a.status(&grid), Status::Failed);
        assert!(a.input(b"x"));
        assert_eq!(a.status(&grid), Status::Idle);
    }
}
