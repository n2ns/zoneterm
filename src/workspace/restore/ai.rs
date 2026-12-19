//! Restore only an exact conversation in its original terminal, never the latest in a folder.
use super::Terminal;
use crate::{Agent, Session, SessionId, Tab, Workspace, session::Launch};
use gpui::{AppContext, Context};
use n2n_terminal::ai::recovery::check_session;
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SavedAi {
    agent: Agent,
    id: SessionId,
    auto_approve: bool,
}

impl SavedAi {
    pub(super) fn capture(tab: &Tab, enabled: bool) -> Option<Self> {
        if !enabled || tab.exited {
            return None;
        }
        let (agent, id, managed) = if tab.idle.sleeping {
            let (agent, id) = tab
                .pending_resume()
                .or_else(|| tab.agent.zip(tab.thread.clone()))?;
            (agent, id, true)
        } else {
            tab.session.resume_target(tab.pending_resume())?
        };
        Some(Self {
            agent,
            id,
            auto_approve: managed && tab.launch_policy.auto_approves(agent),
        })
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
            && let Some(previous) = seen.insert((s.agent.command(), &s.id), index)
        {
            duplicates.extend([previous, index]);
        }
    }
    for index in duplicates {
        tabs[index].resume = None;
    }
}

impl Workspace {
    pub(super) fn defer_ai(&mut self, root: String, cwd: String, saved: SavedAi) -> usize {
        let mut policy = self.settings.launch_policy();
        policy.restrict_approval(saved.agent, saved.auto_approve);
        self.queue_resume(
            root,
            cwd,
            policy,
            Launch::Resume(saved.agent, saved.id),
            false,
        )
    }

    pub(in crate::workspace) fn queue_resume(
        &mut self,
        root: String,
        cwd: String,
        policy: crate::session::LaunchPolicy,
        launch: Launch,
        manual: bool,
    ) -> usize {
        let id = self.tabs.insert(root, Session::dormant(), policy);
        let tab = self.tabs.get_mut(id).unwrap();
        tab.cwd = cwd;
        tab.track_launch(Some(launch));
        tab.idle.manual_resume = manual;
        tab.idle.sleeping = true;
        id
    }

    pub(in crate::workspace) fn verify_resume(
        &mut self,
        index: usize,
        agent: Agent,
        thread: SessionId,
        cx: &mut Context<Self>,
    ) {
        if !self.host.clients.probed() {
            return;
        }
        let requested = self.tabs[index].idle.manual_resume;
        if !(self.settings.restore_ai || requested) || !self.host.agents.contains(&agent) {
            self.start_sleeping_tab(index, None, cx);
            if requested {
                self.error = Some(if cfg!(windows) {
                    tr_fmt!(
                        "当前 WSL 未检测到 {}",
                        "{} was not found in this WSL distribution.",
                        agent.label()
                    )
                } else {
                    tr_fmt!("未检测到 {}", "{} was not found.", agent.label())
                });
            }
            return;
        }
        let tab = &mut self.tabs[index];
        let Some((token, query)) = tab.idle.begin_restore() else {
            return;
        };
        let id = tab.id;
        let cwd = tab.cwd.clone();
        let host = self.host.name.clone();
        let check = cx.background_spawn(async move {
            let valid = check_session(&host, &cwd, agent, &thread, &query, None);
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
                let already_open = app
                    .tabs
                    .iter()
                    .any(|tab| tab.id != id && tab.matches_history(agent, &thread));
                let launch = (valid
                    && (app.settings.restore_ai || app.tabs[index].idle.manual_resume)
                    && !already_open)
                    .then_some(Launch::Restore(agent, thread));
                app.start_sleeping_tab(index, launch, cx);
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleeping_and_deferred_tabs_keep_their_ids_without_raising_permissions() {
        let mut tab = Tab::new(1, 1, "/work".into(), Session::dormant(), Default::default());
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
        assert_eq!((saved.agent, saved.id), (agent, id));
        assert!(!saved.auto_approve);
        assert!(SavedAi::capture(&tab, false).is_none());
        tab.exited = true;
        assert!(SavedAi::capture(&tab, true).is_none());
    }
}
