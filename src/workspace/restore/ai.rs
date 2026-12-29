//! Restore only an exact conversation in its original terminal, never the latest in a folder.
use super::Terminal;
use crate::{Agent, SessionId, Tab, Workspace, root, session::Launch};
use gpui::{AppContext, Context};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::io::{
    self,
    ErrorKind::{Interrupted, NotFound, Unsupported},
};
use zoneterm_engine::{ai::recovery::check_session, host::ssh};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedAi {
    agent: Agent,
    id: SessionId,
    auto_approve: bool,
}

impl SavedAi {
    pub(super) fn capture(tab: &Tab, enabled: bool) -> Option<Self> {
        if !enabled || tab.exited && !tab.disconnected {
            return None;
        }
        let (agent, id, auto_approve) = tab.resume_choice()?;
        Some(Self {
            agent,
            id,
            auto_approve,
        })
    }
}

impl Tab {
    /// The session to resume later and whether that may use automatic approval. A client
    /// started from the shell has its own permissions, which ZoneTerm does not know.
    pub(crate) fn resume_choice(&self) -> Option<(Agent, SessionId, bool)> {
        let (agent, id, managed) = if self.disconnected {
            self.lost_ai()?
        } else if self.idle.sleeping {
            let (agent, id) = self
                .pending_resume()
                .or_else(|| self.agent.zip(self.thread.clone()))?;
            (agent, id, true)
        } else {
            self.session.resume_target(self.pending_resume())?
        };
        let auto_approve = managed && self.launch_policy.auto_approves(agent);
        Some((agent, id, auto_approve))
    }
}

// A stale reference should affect only its own terminal, not discard the layout.
pub(super) fn decode<'de, D: Deserializer<'de>>(de: D) -> Result<Option<SavedAi>, D::Error> {
    let value = serde_json::Value::deserialize(de)?;
    Ok(serde_json::from_value::<SavedAi>(value)
        .ok()
        .filter(|s| s.id.valid_for(s.agent)))
}

pub(super) fn reject_duplicates(tabs: &mut [Terminal]) {
    let mut seen = HashMap::new();
    let mut duplicates = Vec::new();
    for (index, tab) in tabs.iter().enumerate() {
        if let Some(s) = &tab.resume
            && let Some(previous) = seen.insert(
                (root::host(&tab.directory), s.agent.command(), &s.id),
                index,
            )
        {
            duplicates.extend([previous, index]);
        }
    }
    for index in duplicates {
        tabs[index].resume = None;
    }
}

impl SavedAi {
    pub(super) fn defer(
        self,
        tabs: &mut crate::tabs::Tabs,
        root: String,
        cwd: String,
        mut policy: crate::session::LaunchPolicy,
    ) -> usize {
        policy.restrict_approval(self.agent, self.auto_approve);
        tabs.defer(
            root,
            cwd,
            policy,
            Some(Launch::Resume(self.agent, self.id)),
            false,
        )
    }
}

impl Workspace {
    pub(in crate::workspace) fn verify_resume(
        &mut self,
        index: usize,
        agent: Agent,
        thread: SessionId,
        cx: &mut Context<Self>,
    ) {
        let root = &self.tabs[index].directory;
        let host = self.hosts.of(root);
        if !host.clients.probed() {
            // The result starts the visible terminals.
            let host = host.id.clone();
            self.ensure_clients(&host, cx);
            return;
        }
        let requested = self.tabs[index].idle.manual_resume;
        // The login shell was too slow, or the connection was lost. The check tells.
        let undetected = host.clients.unavailable();
        if !(self.settings.restore_ai || requested) || !(undetected || host.agents.contains(&agent))
        {
            self.start_sleeping_tab(index, None, cx);
            if requested {
                self.error = Some(self.missing_client(agent));
            }
            return;
        }
        let host = host.id.clone();
        let tab = &mut self.tabs[index];
        let Some((token, query)) = tab.idle.begin_restore() else {
            return;
        };
        let id = tab.id;
        let cwd = tab.cwd.clone();
        let name = host.clone();
        let check = cx.background_spawn(async move {
            let check = || check_session(&host, &cwd, agent, &thread, &query, None);
            let valid = if let Some(alias) = host.alias() {
                // A terminal can wake long after the connection was lost.
                ssh::connect(alias).and_then(|()| verdict(check, 1))
            } else {
                // A server that hung has been replaced by the second time.
                verdict(check, 2)
            };
            (thread, valid)
        });
        cx.spawn(async move |view, cx| {
            let (thread, valid) = check.await;
            let _ = view.update(cx, |app, cx| {
                // Closing, hiding or replacing this tab releases its verification token.
                if token.strong_count() == 0 {
                    return;
                }
                let Some(index) = app.tabs.index_of(id) else {
                    return;
                };
                let valid = match valid {
                    Ok(valid) => valid,
                    Err(message) => {
                        app.lose_session(index, agent, thread, message, cx);
                        return;
                    }
                };
                app.retry_clients(&name, cx);
                let already_open = app.tabs.iter().any(|tab| {
                    tab.id != id
                        && app.hosts.host_of(&tab.directory) == name
                        && tab.matches_history(agent, &thread)
                });
                let refused = !valid && app.tabs[index].idle.manual_resume;
                let launch = (valid
                    && (app.settings.restore_ai || app.tabs[index].idle.manual_resume)
                    && !already_open)
                    .then_some(Launch::Restore(agent, thread));
                app.start_sleeping_tab(index, launch, cx);
                if refused && app.error.is_none() {
                    app.error = Some(
                        tr!(
                            "无法验证原会话，已打开普通终端",
                            "Could not verify the session. A shell was opened instead."
                        )
                        .into(),
                    );
                }
            });
        })
        .detach();
    }

    /// Keep the session for the next login, or on this computer for the next try.
    fn lose_session(
        &mut self,
        index: usize,
        agent: Agent,
        thread: SessionId,
        message: String,
        cx: &mut Context<Self>,
    ) {
        self.tabs[index].lose(agent, thread);
        // A shell below the client reports itself whether it is lost too.
        self.return_to_shell(index, cx);
        self.error = Some(message);
        cx.notify();
    }
}

/// Whether the session can be resumed, after up to `attempts` checks. An error keeps the session.
fn verdict(check: impl Fn() -> io::Result<bool>, attempts: usize) -> Result<bool, String> {
    for _ in 0..attempts {
        match check() {
            Ok(valid) => return Ok(valid),
            // Without n2n-server, terminals are plain shells.
            Err(error) if matches!(error.kind(), NotFound | Unsupported) => return Ok(false),
            Err(error) if error.kind() == Interrupted => break,
            Err(_) => {}
        }
    }
    Err(tr!(
        "暂时无法验证 AI 会话，已保留，可以重试",
        "The AI session could not be checked yet. It is kept, so you can try again."
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::LaunchPolicy;

    #[test]
    fn only_an_answer_or_a_missing_helper_gives_up_a_session() {
        let run = |answers: Vec<io::Result<bool>>, attempts| {
            let answers = std::cell::RefCell::new(answers.into_iter());
            let checked = verdict(|| answers.borrow_mut().next().unwrap(), attempts);
            (checked.ok(), answers.into_inner().count())
        };
        let timeout = || Err(io::ErrorKind::TimedOut.into());
        assert_eq!(run(vec![timeout(), timeout()], 2), (None, 0));
        assert_eq!(run(vec![timeout(), Ok(true)], 2), (Some(true), 0));
        assert_eq!(run(vec![timeout(), Ok(true)], 1), (None, 1));
        assert_eq!(run(vec![Ok(false), Ok(true)], 2), (Some(false), 1));
        for kind in [NotFound, Unsupported] {
            assert_eq!(run(vec![Err(kind.into())], 2), (Some(false), 0));
        }
        // The terminal was hidden or closed.
        assert_eq!(run(vec![Err(Interrupted.into()), Ok(true)], 2), (None, 1));
    }

    #[test]
    fn sleeping_and_deferred_tabs_keep_their_ids_without_raising_permissions() {
        let mut tab = Tab::new(
            1,
            1,
            "/work".into(),
            crate::Session::dormant(),
            Default::default(),
        );
        let agent = Agent::Claude;
        let id = SessionId::parse(agent, "00000000-0000-0000-0000-000000000005").unwrap();
        tab.idle.sleeping = true;
        tab.agent = Some(agent);
        tab.thread = Some(id.clone());
        assert_eq!(SavedAi::capture(&tab, true).unwrap().id, id);
        tab.agent = None;
        tab.thread = None;
        tab.track_launch(Some(Launch::Resume(agent, id.clone())));
        tab.launch_policy.restrict_approval(agent, false);
        tab.launch_policy.restrict_approval(agent, true);
        let saved = SavedAi::capture(&tab, true).unwrap();
        assert_eq!((saved.agent, &saved.id), (agent, &id));
        assert!(!saved.auto_approve);
        let mut tabs = crate::tabs::Tabs::default();
        let restored = saved.defer(
            &mut tabs,
            "/work".into(),
            "/work/src".into(),
            LaunchPolicy {
                auto_approve: Agent::ALL.map(|_| true),
                ..Default::default()
            },
        );
        let restored = tabs.get(restored).unwrap();
        assert!(!restored.idle.manual_resume && restored.idle.sleeping);
        assert!(!restored.launch_policy.auto_approves(agent));
        assert_eq!(restored.pending_resume(), Some((agent, id.clone())));

        assert!(SavedAi::capture(&tab, false).is_none());
        tab.exited = true;
        assert!(SavedAi::capture(&tab, true).is_none());

        // A session that a lost connection ended is saved without raising permissions.
        tab.launch_policy = LaunchPolicy {
            auto_approve: Agent::ALL.map(|_| true),
            ..Default::default()
        };
        tab.lose(agent, id);
        assert!(SavedAi::capture(&tab, true).unwrap().auto_approve);
        tab.launch_policy.restrict_approval(agent, false);
        assert!(!SavedAi::capture(&tab, true).unwrap().auto_approve);
        assert!(SavedAi::capture(&tab, false).is_none());
    }
}
