//! Apply a PTY report to one tab before the window acts on it.
use super::Tab;
use crate::session::Update;

pub(crate) struct UpdateResult {
    pub restart_interrupted: bool,
    pub action: UpdateAction,
}

pub(crate) enum UpdateAction {
    ReturnToShell,
    Close,
    Refresh(TabChanges),
}

pub(crate) struct TabChanges {
    /// A report can resync the active host even if the tab's own cwd is unchanged.
    pub reported_cwd: bool,
    pub status_changed: bool,
    pub record_history: bool,
    pub refresh_search: bool,
    pub output: bool,
    /// Metadata can change outside the pane, even when output is hidden.
    pub redraw: bool,
}

impl Tab {
    pub(crate) fn apply_update(&mut self, update: Update) -> UpdateResult {
        let refresh_search = self.agent != update.agent
            || update.cwd.as_ref().is_some_and(|cwd| *cwd != self.cwd)
            || self.conversation_title != update.conversation_title
            || update
                .title
                .as_ref()
                .is_some_and(|title| self.title != *title);
        let status_changed = self.status != update.status;
        let history_change = refresh_search || self.thread != update.thread || status_changed;
        let redraw = self.view.previews.bind(update.input_generation)
            || update.ended.is_some()
            || self.reply_preview != update.reply_preview
            || update.exited
            || history_change;
        if update.output || history_change {
            self.idle.touch();
        }

        // Restart needs the updated identity and the working directory before the exit.
        self.disconnected |= update.disconnected;
        self.update_identity(&update);
        let restart_interrupted = self.update_restart(&update);
        let action = if update.exited && self.shell.is_some() {
            UpdateAction::ReturnToShell
        } else if update.exited && update.shell_eof {
            UpdateAction::Close
        } else {
            let reported_cwd = update.cwd.is_some();
            if let Some(path) = update.cwd {
                self.cwd = path;
            }
            if let Some(title) = update.title {
                self.title = title;
            }
            self.conversation_title = update.conversation_title;
            self.reply_preview = update.reply_preview;
            self.status = update.status;
            UpdateAction::Refresh(TabChanges {
                reported_cwd,
                status_changed,
                record_history: history_change && self.thread.is_some(),
                refresh_search,
                output: update.output,
                redraw,
            })
        };
        UpdateResult {
            restart_interrupted,
            action,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Agent, Session, SessionId, Status};

    fn tab() -> Tab {
        Tab::new(1, 1, "/work".into(), Session::dormant(), Default::default())
    }

    fn refresh(tab: &mut Tab, update: Update) -> TabChanges {
        let UpdateAction::Refresh(changes) = tab.apply_update(update).action else {
            panic!("expected to keep the tab");
        };
        changes
    }

    #[test]
    fn output_and_metadata_refresh_different_views() {
        let mut tab = tab();
        let client = || Update {
            agent: Some(Agent::Pi),
            thread: SessionId::parse(Agent::Pi, &uuid::Uuid::from_u128(1).to_string()),
            status: Status::Running,
            ..Default::default()
        };
        let started = refresh(&mut tab, client());
        assert!(started.status_changed && started.record_history && started.refresh_search);
        let output = refresh(
            &mut tab,
            Update {
                output: true,
                cwd: Some("/work".into()),
                ..client()
            },
        );
        assert!(output.output && output.reported_cwd);
        assert!(!output.redraw && !output.refresh_search && !output.record_history);
        let done = refresh(
            &mut tab,
            Update {
                status: Status::Done,
                ..client()
            },
        );
        assert!(done.redraw && done.status_changed && done.record_history);
        assert!(!done.refresh_search);
        assert_eq!(tab.status, Status::Done);
    }

    #[test]
    fn only_shell_eof_closes_an_exited_tab() {
        for shell_eof in [true, false] {
            let mut tab = tab();
            let result = tab.apply_update(Update {
                exited: true,
                shell_eof,
                title: Some("final".into()),
                ..Default::default()
            });
            assert!(tab.exited);
            if shell_eof {
                assert!(matches!(result.action, UpdateAction::Close));
                assert!(tab.title.is_empty());
            } else {
                assert!(matches!(result.action, UpdateAction::Refresh(_)));
                assert_eq!(tab.title, "final");
            }
        }
    }
}
