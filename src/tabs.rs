//! Terminal tabs: one record per running (or exited) WSL session and the ordered
//! collection the sidebar, panes and persistence share.

pub(crate) mod activity;
pub(crate) mod updates;

use crate::session::LaunchPolicy;
use gpui::{Bounds, Pixels};
use std::collections::HashSet;
use std::ops::{Deref, DerefMut};
use zoneterm_engine::host::windows;

use crate::{
    Agent, Session, SessionId, Status, order::tab_insert_index, screen, ui, workspace::hibernate,
};

/// One terminal: its identity, the PTY session and the state reported by the session.
pub(crate) struct Tab {
    pub id: usize,
    pub number: usize,
    /// Stable workspace root, independent of the shell's working directory.
    pub directory: String,
    /// The shell's current directory, reported by the monitor.
    pub cwd: String,
    pub status: Status,
    pub status_since: std::time::Instant,
    pub reply_preview: Option<std::sync::Arc<str>>,
    pub title: String,
    pub conversation_title: Option<std::sync::Arc<str>>,
    pub agent: Option<Agent>,
    pub thread: Option<SessionId>,
    pub restart: Option<Box<crate::workspace::restart::Restart>>,
    pub shell: Option<Box<crate::workspace::restart::ParkedShell>>,
    /// Used only to deduplicate history requests until the CLI reports its identity.
    pending_resume: Option<(Agent, SessionId)>,
    /// The shell is the Command Prompt instead of PowerShell, on Windows itself.
    pub cmd: bool,
    /// A manual name, which takes precedence over every automatic title.
    pub name: Option<String>,
    /// An explicit tab theme overrides the workspace directory's theme.
    pub theme: Option<crate::theme::Theme>,
    pub session: Session,
    /// Hibernation replaces the PTY but retains the original terminal's permissions.
    pub launch_policy: LaunchPolicy,
    pub idle: hibernate::Idle,
    pub exited: bool,
    /// The connection to the SSH server was lost or never opened.
    pub disconnected: bool,
    /// Presentation state owned by the pane that shows this terminal.
    pub view: TabView,
}

/// Per-terminal presentation state: render cache, on-screen bounds, scroll remainder
/// and dropped-file previews. None of it affects the session.
#[derive(Default)]
pub(crate) struct TabView {
    pub frame: Box<screen::FrameCache>,
    pub bounds: Bounds<Pixels>,
    pub wheel_remainder: f32,
    pub previews: ui::drop_files::Previews,
    pub grip: ui::scrollbar::Grip,
}

impl Tab {
    pub fn new(
        id: usize,
        number: usize,
        directory: String,
        session: Session,
        launch_policy: LaunchPolicy,
    ) -> Self {
        Self {
            id,
            number,
            cwd: directory.clone(),
            directory,
            status: Status::Idle,
            status_since: std::time::Instant::now(),
            reply_preview: None,
            title: String::new(),
            conversation_title: None,
            agent: None,
            thread: None,
            restart: None,
            shell: None,
            pending_resume: None,
            cmd: false,
            name: None,
            theme: None,
            session,
            launch_policy,
            idle: Default::default(),
            exited: false,
            disconnected: false,
            view: Default::default(),
        }
    }

    pub fn track_launch(&mut self, launch: Option<crate::session::Launch>) {
        self.cmd |= launch == Some(crate::session::Launch::Cmd);
        self.pending_resume = match launch {
            Some(
                crate::session::Launch::Resume(agent, id)
                | crate::session::Launch::Restore(agent, id),
            ) => Some((agent, id)),
            _ => None,
        };
    }

    pub fn matches_history(&self, agent: Agent, id: &SessionId) -> bool {
        !self.exited
            && (self.agent.zip(self.thread.as_ref()) == Some((agent, id))
                || self
                    .pending_resume
                    .as_ref()
                    .is_some_and(|(a, i)| *a == agent && i == id))
    }

    pub fn pending_resume(&self) -> Option<(Agent, SessionId)> {
        self.pending_resume.clone()
    }

    pub fn update_identity(&mut self, update: &crate::session::Update) {
        if self.status != update.status
            || self.agent != update.agent
            || self.thread.is_some() && self.thread != update.thread
        {
            self.status_since = std::time::Instant::now();
        }
        if update.exited {
            self.view.previews = Default::default();
        }
        if update.exited && !self.disconnected
            || update.command_exited
            || update.thread.is_some()
            || update.unverified
            || self
                .pending_resume
                .as_ref()
                .is_some_and(|(agent, _)| update.agent.is_some_and(|next| next != *agent))
        {
            self.pending_resume = None;
        }
        self.agent = update.agent;
        self.thread.clone_from(&update.thread);
        self.exited = update.exited;
    }

    pub fn display_name(&self) -> String {
        let title = self.label();
        let Some(agent) = self.agent else {
            return title;
        };
        if self.name.is_some() || self.conversation_title.is_some() {
            return title;
        }
        let text = title
            .trim_start_matches(|c: char| {
                matches!(
                    c,
                    '✳' | '✻' | '✽' | '✶' | '✢' | '●' | '◐' | '◑' | '◒' | '◓' | '\u{2800}'
                        ..='\u{28ff}'
                )
            })
            .trim_start();
        let text = agent.display_title(text, crate::root::path(&self.directory));
        if text.is_empty() || text.len() == title.len() {
            title
        } else {
            text.to_owned()
        }
    }

    pub fn protected(&self) -> bool {
        self.agent.is_some()
            && !self.exited
            && matches!(self.status, Status::Running | Status::Waiting)
    }

    pub fn has_activity(&self) -> bool {
        self.agent.is_some() && !self.exited
    }

    // A deferred restore has an icon but no live foreground client yet.
    pub fn activity_agent(&self) -> Option<Agent> {
        if self.exited {
            return None;
        }
        if self.idle.sleeping
            && let Some((agent, _)) = &self.pending_resume
        {
            return Some(*agent);
        }
        self.agent
    }

    pub fn activity_timed(&self) -> bool {
        self.has_activity()
            && !self.idle.sleeping
            && matches!(self.status, Status::Waiting | Status::Running)
    }

    pub fn label(&self) -> String {
        self.name
            .clone()
            .or_else(|| self.conversation_title.as_deref().map(str::to_owned))
            .or_else(|| session_title(&self.title).map(str::to_owned))
            .unwrap_or_else(|| {
                match self
                    .agent
                    .or_else(|| self.pending_resume.as_ref().map(|(a, _)| *a))
                {
                    Some(agent) => agent.label().into(),
                    None if crate::root::host(&self.directory) == Some(windows::NAME) => {
                        // Short enough to show the number in a narrow sidebar.
                        let shell = if self.cmd { "CMD" } else { "PS" };
                        format!("{shell} {}", self.number)
                    }
                    None => tr_fmt!("终端 {}", "Terminal {}", self.number),
                }
            })
    }
}

/// Terminals in sidebar order, plus the selection, pins and id allocation that refer to
/// them. Structural changes go through the methods here so ids stay unique and numbers
/// stay ordered; reads and in-place edits use the slice.
pub(crate) struct Tabs {
    tabs: Vec<Tab>,
    /// The terminal that receives input.
    pub active: Option<usize>,
    /// Pinned terminals stay at the top of their group and pane.
    pub pinned: HashSet<usize>,
    next_id: usize,
}

impl Default for Tabs {
    fn default() -> Self {
        Self {
            tabs: Vec::new(),
            active: None,
            pinned: HashSet::new(),
            next_id: 1,
        }
    }
}

impl Deref for Tabs {
    type Target = [Tab];
    fn deref(&self) -> &[Tab] {
        &self.tabs
    }
}

impl DerefMut for Tabs {
    fn deref_mut(&mut self) -> &mut [Tab] {
        &mut self.tabs
    }
}

impl<'a> IntoIterator for &'a Tabs {
    type Item = &'a Tab;
    type IntoIter = std::slice::Iter<'a, Tab>;
    fn into_iter(self) -> Self::IntoIter {
        self.tabs.iter()
    }
}

impl<'a> IntoIterator for &'a mut Tabs {
    type Item = &'a mut Tab;
    type IntoIter = std::slice::IterMut<'a, Tab>;
    fn into_iter(self) -> Self::IntoIter {
        self.tabs.iter_mut()
    }
}

impl Tabs {
    /// The id the next inserted terminal receives.
    pub fn next_id(&self) -> usize {
        self.next_id
    }

    pub fn index_of(&self, id: usize) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    pub fn contains(&self, id: usize) -> bool {
        self.tabs.iter().any(|t| t.id == id)
    }

    pub fn get(&self, id: usize) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: usize) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    /// A terminal with a live or starting PTY. Never send input to a placeholder.
    pub fn live(&self, id: usize) -> Option<&Tab> {
        self.get(id).filter(|t| !t.exited && !t.idle.sleeping)
    }

    pub fn live_mut(&mut self, id: usize) -> Option<&mut Tab> {
        self.get_mut(id).filter(|t| !t.exited && !t.idle.sleeping)
    }

    pub fn current(&self) -> Option<&Tab> {
        self.get(self.active?)
    }

    pub fn current_mut(&mut self) -> Option<&mut Tab> {
        self.get_mut(self.active?)
    }

    pub fn is_pinned(&self, id: usize) -> bool {
        self.pinned.contains(&id)
    }

    /// Flip a pin and report whether the terminal is now pinned.
    pub fn toggle_pin(&mut self, id: usize) -> bool {
        if self.pinned.remove(&id) {
            false
        } else {
            self.pinned.insert(id);
            true
        }
    }

    /// Insert a terminal for `session` with a fresh id and the lowest unused number,
    /// in numerical order within its starting directory. Returns its id.
    pub fn insert(&mut self, directory: String, session: Session, policy: LaunchPolicy) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        let mut number = 1;
        while self.tabs.iter().any(|tab| tab.number == number) {
            number += 1;
        }
        let index = tab_insert_index(
            self.tabs.iter().map(|t| (t.directory.as_str(), t.number)),
            &directory,
            number,
        );
        self.tabs
            .insert(index, Tab::new(id, number, directory, session, policy));
        id
    }

    /// Remove a terminal and its pin. The caller updates panes and selection.
    pub fn remove(&mut self, id: usize) -> Option<Tab> {
        let index = self.index_of(id)?;
        self.pinned.remove(&id);
        Some(self.tabs.remove(index))
    }

    /// Positions for a manual reorder: both terminals share a starting directory and
    /// pin state.
    pub fn move_indices(&self, from: usize, to: usize) -> Option<(usize, usize)> {
        let (a, b) = (self.index_of(from)?, self.index_of(to)?);
        (a != b
            && self.tabs[a].directory == self.tabs[b].directory
            && self.is_pinned(from) == self.is_pinned(to))
        .then_some((a, b))
    }

    /// Move `from` to the position of `to` in the sidebar order.
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        let Some((a, b)) = self.move_indices(from, to) else {
            return false;
        };
        let tab = self.tabs.remove(a);
        self.tabs.insert(b, tab);
        true
    }
}

/// A console without a title of its own has that of its program.
const WINDOWS_SHELLS: [&str; 4] = ["wsl.exe", "powershell.exe", "pwsh.exe", "cmd.exe"];

pub fn session_title(title: &str) -> Option<&str> {
    // The Command Prompt adds the running command to its title.
    let title = title.split_once("cmd.exe - ").map_or(title, |(_, t)| t);
    let title = title.trim();
    let shell_prompt = title.split_once(':').is_some_and(|(host, path)| {
        host.contains('@') && path.trim_start().starts_with(['~', '/'])
    });
    if shell_prompt
        || WINDOWS_SHELLS
            .iter()
            .any(|shell| title.to_ascii_lowercase().ends_with(shell))
        || matches!(
            title,
            "" | "WSL" | "bash" | "-bash" | "zsh" | "-zsh" | "sh" | "fish"
        )
    {
        None
    } else {
        Some(title)
    }
}

#[test]
fn uses_application_titles_and_skips_shell_prompts() {
    for title in [
        "",
        "  ",
        "user@host: ~/_projects",
        "user@host:/src",
        r"C:\Windows\System32\wsl.exe",
        r"C:\Windows\System32\cmd.exe",
    ] {
        assert_eq!(session_title(title), None);
    }
    assert_eq!(session_title("  修复登录流程  "), Some("修复登录流程"));
    assert_eq!(
        session_title(r"C:\Windows\System32\cmd.exe - ping host"),
        Some("ping host")
    );
    assert_eq!(session_title("Codex · n2n"), Some("Codex · n2n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(tabs: &mut Tabs, directory: &str) -> usize {
        tabs.insert(directory.into(), Session::dormant(), Default::default())
    }

    fn order(tabs: &Tabs) -> Vec<(usize, usize)> {
        tabs.iter().map(|t| (t.id, t.number)).collect()
    }

    #[test]
    fn task_navigation_orders_live_decisions_and_completions_independently() {
        use Status::*;
        use std::time::{Duration, Instant};
        let mut tabs = Tabs::default();
        let start = Instant::now();
        let ids = [
            Waiting, Failed, Done, Waiting, Done, Waiting, Done, Running, Idle,
        ]
        .into_iter()
        .enumerate()
        .map(|(i, status)| {
            let id = add(&mut tabs, if i % 2 == 0 { "/a" } else { "/b" });
            let tab = tabs.get_mut(id).unwrap();
            tab.agent = Some(Agent::Claude);
            tab.status = status;
            tab.status_since = start + Duration::from_secs([3, 0, 1, 1, 4, 2, 2, 8, 9][i]);
            id
        });
        let ids: Vec<_> = ids.collect();
        for (state, order) in [(Waiting, [3, 5, 0]), (Done, [4, 6, 2])] {
            let [first, second, last] = order.map(|i| ids[i]);
            let next = |active| activity::next_task(&tabs, active, state);
            assert_eq!(next(None), Some(first));
            assert_eq!(next(Some(ids[1])), Some(first));
            assert_eq!(next(Some(first)), Some(second));
            assert_eq!(next(Some(second)), Some(last));
            assert_eq!(next(Some(last)), Some(first));
        }
        tabs.get_mut(ids[3]).unwrap().exited = true;
        tabs.get_mut(ids[5]).unwrap().status = Running;
        tabs.get_mut(ids[4]).unwrap().idle.sleeping = true;
        assert_eq!(activity::next_task(&tabs, None, Done), Some(ids[6]));
        assert_eq!(activity::next_task(&tabs, None, Waiting), Some(ids[0]));
        assert_eq!(activity::next_task(&tabs, Some(ids[0]), Waiting), None);
        tabs.get_mut(ids[0]).unwrap().status = Failed;
        assert_eq!(activity::next_task(&tabs, None, Waiting), None);
    }

    #[test]
    fn deferred_activity_is_visible_but_not_actionable() {
        let mut tabs = Tabs::default();
        let id = add(&mut tabs, "/work");
        let tab = tabs.get_mut(id).unwrap();
        let thread = SessionId::parse(Agent::Pi, &uuid::Uuid::from_u128(7).to_string()).unwrap();
        tab.track_launch(Some(crate::session::Launch::Resume(Agent::Pi, thread)));
        tab.idle.sleeping = true;
        assert_eq!(tab.activity_agent(), Some(Agent::Pi));
        assert!(!tab.has_activity());
        assert!(activity::summary(&tabs).is_none());
        assert!(activity::next_task(&tabs, None, Status::Waiting).is_none());
    }

    #[test]
    fn resume_intent_is_not_a_confirmed_identity() {
        use crate::session::{Launch, Update};
        let mut tabs = Tabs::default();
        let index = add(&mut tabs, "/work");
        let tab = tabs.get_mut(index).unwrap();
        let pi_id = |i| SessionId::parse(Agent::Pi, &uuid::Uuid::from_u128(i).to_string()).unwrap();
        let id = pi_id(1);
        let other = pi_id(2);
        for end in [
            Update {
                command_exited: true,
                ..Default::default()
            },
            Update {
                exited: true,
                ..Default::default()
            },
            Update {
                agent: Some(Agent::Claude),
                ..Default::default()
            },
            Update {
                agent: Some(Agent::Pi),
                unverified: true,
                ..Default::default()
            },
            Update {
                agent: Some(Agent::Pi),
                thread: Some(other.clone()),
                ..Default::default()
            },
        ] {
            tab.track_launch(Some(Launch::Resume(Agent::Pi, id.clone())));
            tab.update_identity(&Update::default());
            assert!(tab.matches_history(Agent::Pi, &id));
            assert!(!tab.matches_history(Agent::Claude, &id));
            assert_eq!(tab.thread, None);
            tab.update_identity(&Update {
                agent: Some(Agent::Pi),
                ..Default::default()
            });
            assert!(tab.matches_history(Agent::Pi, &id));
            tab.update_identity(&end);
            assert!(!tab.matches_history(Agent::Pi, &id));
        }
        assert!(tab.matches_history(Agent::Pi, &other));
    }

    #[test]
    fn insert_reuses_lowest_number_and_groups_by_directory() {
        let mut tabs = Tabs::default();
        let a = add(&mut tabs, "/a");
        let b = add(&mut tabs, "/b");
        let c = add(&mut tabs, "/a");
        assert_eq!((a, b, c), (1, 2, 3));
        assert_eq!(order(&tabs), [(1, 1), (3, 3), (2, 2)]);
        tabs.remove(a).unwrap();
        // The freed number 1 is reused, and the new terminal sorts first in /a.
        let d = add(&mut tabs, "/a");
        assert_eq!(d, 4);
        assert_eq!(order(&tabs), [(4, 1), (3, 3), (2, 2)]);
        assert_eq!(tabs.next_id(), 5);
    }

    #[test]
    fn lookups_selection_and_pins_follow_ids() {
        let mut tabs = Tabs::default();
        let a = add(&mut tabs, "/a");
        let b = add(&mut tabs, "/a");
        assert!(tabs.current().is_none());
        tabs.active = Some(b);
        assert_eq!(tabs.current().unwrap().id, b);
        assert_eq!(tabs.index_of(b), Some(1));
        tabs.get_mut(a).unwrap().exited = true;
        assert!(tabs.live(a).is_none() && tabs.get(a).is_some());
        assert!(tabs.toggle_pin(b) && tabs.is_pinned(b));
        assert!(!tabs.toggle_pin(b) && !tabs.is_pinned(b));
        tabs.toggle_pin(b);
        tabs.remove(b).unwrap();
        assert!(!tabs.contains(b) && !tabs.is_pinned(b));
        assert!(tabs.remove(b).is_none());
    }

    #[test]
    fn reorder_stays_within_directory_and_pin_state() {
        let mut tabs = Tabs::default();
        let a = add(&mut tabs, "/a");
        let b = add(&mut tabs, "/a");
        let c = add(&mut tabs, "/b");
        let d = add(&mut tabs, "/a");
        assert!(!tabs.reorder(a, c), "different directories");
        assert!(!tabs.reorder(a, a), "same terminal");
        tabs.toggle_pin(b);
        assert!(!tabs.reorder(a, b), "different pin state");
        assert!(tabs.reorder(d, a));
        assert_eq!(tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [d, a, b, c]);
    }
}
