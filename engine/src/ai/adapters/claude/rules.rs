//! How Claude's hooks and dialogs change the status of a turn.
use super::{
    approvals::Batch,
    status::{claude_continuing, claude_dialog},
};
use crate::Status;
use crate::ai::{
    activity::display_text,
    status::{Report, Rules, Shown, Step},
};
use alacritty_terminal::{grid::Grid, term::cell::Cell};
use n2n_protocol::reports::Event;

#[derive(Default)]
pub(crate) struct State {
    prompt: Option<String>,
    approvals: Batch,
    // The approval dialog replaced the shortcut that a working Claude shows.
    dialog_shown: bool,
    // A subagent asked for approval. Only the screen shows when its dialog closes.
    subagent_asked: bool,
    // The status that the visible subagent dialog covers.
    covered: Option<Status>,
}

impl Rules for State {
    fn parse<'a>(&self, event: Event, data: &'a str, known: Option<&str>) -> Option<Report<'a>> {
        Some(match event {
            Event::Compact if known == Some(data) => return None,
            Event::Compact => Report::new(Event::Start, data),
            Event::Running | Event::Failed | Event::Clear => {
                let (id, prompt) = data.split_once(';').unwrap_or((data, ""));
                Report {
                    prompt,
                    ..Report::new(event, id)
                }
            }
            Event::Done | Event::Waiting => Report::with_preview(event, data),
            _ => Report::new(event, data),
        })
    }

    // A delayed interrupt must not discard another turn's pending approval.
    fn turn(&mut self, report: &Report, current: bool) -> bool {
        let prompt = report.prompt;
        match report.event {
            Event::Start | Event::Running => {
                self.prompt = (!prompt.is_empty()).then(|| prompt.to_owned());
                self.approvals = Batch::default();
            }
            Event::Done | Event::Failed | Event::Clear if current => {
                if !prompt.is_empty() && self.prompt.as_deref().is_some_and(|p| p != prompt) {
                    return false;
                }
                self.approvals = Batch::default();
            }
            _ => {}
        }
        true
    }

    fn tool(&mut self, native: Option<Status>, event: Event, detail: &str) -> Step {
        let waiting = native == Some(Status::Waiting);
        match event {
            Event::Subagent => {
                self.subagent_asked = true;
                return Step::Changed;
            }
            Event::PreTool => self.approvals.start(detail),
            Event::Approval => {
                let (key, preview) = detail.split_once(';').unwrap_or((detail, ""));
                let preview = display_text(preview).filter(|text| !text.is_empty());
                self.approvals.request(key, preview.map(Into::into));
            }
            Event::PostTool => {
                self.approvals.finish(detail);
                if !waiting {
                    return Step::Ignore;
                }
            }
            Event::Batch => {
                if !std::mem::take(&mut self.approvals).waiting() {
                    return Step::Ignore;
                }
            }
            _ => return Step::Ignore,
        }
        if self.approvals.waiting() {
            Step::Asked(self.approvals.preview())
        } else if event == Event::PreTool && waiting {
            Step::Ignore
        } else {
            Step::Report(Event::Running)
        }
    }

    // Unsigned hooks have no call keys. Keep an approval until the batch ends.
    fn unsigned_tool(&mut self, native: Option<Status>, event: Event, id: &str) -> Step {
        match event {
            Event::Subagent => {
                self.subagent_asked = true;
                Step::Changed
            }
            Event::Approval => {
                self.approvals.unverified = Some(id.to_owned());
                Step::Report(Event::Waiting)
            }
            Event::Batch if self.approvals.unverified.as_deref() == Some(id) => {
                self.approvals.unverified = None;
                if self.approvals.waiting() {
                    Step::Ignore
                } else {
                    Step::Report(Event::Running)
                }
            }
            Event::PostTool if native == Some(Status::Waiting) && !self.approvals.waiting() => {
                Step::Report(Event::Running)
            }
            _ => Step::Ignore,
        }
    }

    fn status_changed(&mut self) {
        self.dialog_shown = false;
    }

    fn reset(&mut self) {
        self.covered = None;
    }

    fn interrupt(&mut self) {
        self.approvals = Batch::default();
        self.covered = None;
    }

    fn screen(&mut self, turn: Shown, status: &mut Status, grid: &Grid<Cell>) -> bool {
        match turn.native {
            // No hook reports the answer to a dialog, and the approved tool can run for long.
            Some(Status::Waiting) if !claude_continuing(grid) => {
                self.dialog_shown = true;
                *status = Status::Waiting;
            }
            Some(Status::Waiting) if self.dialog_shown => *status = Status::Running,
            Some(native) if native != Status::Done => *status = native,
            _ => {}
        }
        if self.subagent_asked && claude_dialog(grid) {
            // The footer can report the dialog before the hook does.
            self.covered.get_or_insert(match *status {
                Status::Waiting if turn.submitted => Status::Running,
                Status::Waiting => Status::Idle,
                status => status,
            });
            *status = Status::Waiting;
            return true;
        }
        if let Some(covered) = self.covered.take()
            && turn.native.is_none()
        {
            *status = covered;
        }
        if turn.native == Some(Status::Done) {
            // Keep the signed completion and preview pending until Claude stops.
            *status = if claude_continuing(grid) {
                Status::Running
            } else {
                Status::Done
            };
        }
        false
    }
}
