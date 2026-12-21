//! One in-pane search at a time. The field owns its pending job, so replacing
//! a query or leaving the terminal also cancels delivery of the old result.
use super::*;
use crate::session::find::{Frame, Hits};
use alacritty_terminal::term::search::Match;
use gpui::Task;
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Find {
    pub id: usize,
    pub query: String,
    pub regex: bool,
    pub case_sensitive: bool,
    pub matches: Vec<Match>,
    pub texts: Vec<Box<str>>,
    pub selected: usize,
    pub truncated: bool,
    pub invalid: bool,
    pub revision: u64,
    /// Hit rows count after this many rows dropped from history.
    pub base: u64,
    pub frame: Frame,
    job: Option<Task<()>>,
    reveal: bool,
}

impl Find {
    pub fn hits(&self) -> Hits<'_> {
        Hits {
            matches: &self.matches,
            texts: &self.texts,
            base: self.base,
            frame: self.frame,
        }
    }

    pub fn counter(&self) -> String {
        if self.invalid {
            return tr!("正则错误", "Invalid regex").into();
        }
        if self.job.is_some() && self.matches.is_empty() {
            return "…".into();
        }
        let count = self.matches.len();
        let suffix = if self.truncated { "+" } else { "" };
        format!("{}/{count}{suffix}", (self.selected + 1).min(count))
    }
}

impl Workspace {
    pub(super) fn open_find(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active else { return };
        self.text.cancel_composition();
        self.text.edit = None;
        self.pointer.pressed.clear();
        self.overlays.find = Some(Find {
            id,
            ..Default::default()
        });
        self.focus.focus(win, cx);
        cx.notify();
    }

    pub(crate) fn close_find(&mut self, cx: &mut Context<Self>) {
        if self.overlays.find.take().is_some() {
            self.text.cancel_composition();
            cx.notify();
        }
    }

    pub(super) fn find_input(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.overlays.find {
            find.query.extend(
                text.chars()
                    .filter(|c| !c.is_control())
                    .take(2048usize.saturating_sub(find.query.chars().count())),
            );
            self.queue_find(true, cx);
        }
    }

    pub(crate) fn toggle_find_option(&mut self, regex: bool, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.overlays.find {
            if regex {
                find.regex = !find.regex;
            } else {
                find.case_sensitive = !find.case_sensitive;
            }
            self.queue_find(true, cx);
        }
    }

    pub(super) fn refresh_find(&mut self, id: usize, cx: &mut Context<Self>) {
        if let Some(find) = &mut self.overlays.find
            && find.id == id
            && !find.query.is_empty()
            && !find.invalid
            && find.job.is_none()
            && self
                .tabs
                .get(id)
                .is_some_and(|t| t.session.grid_revision() != find.revision)
        {
            self.queue_find(false, cx);
        }
    }

    fn queue_find(&mut self, edited: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.overlays.find else {
            return;
        };
        let Some(tab) = self.tabs.get(find.id) else {
            return;
        };
        // Output keeps old hits valid. Only an edit or a reflow replaces them now.
        if edited || find.frame != tab.session.find_frame() {
            find.matches.clear();
            find.texts.clear();
            find.truncated = false;
        }
        if edited {
            find.job = None;
            find.invalid = false;
            find.selected = 0;
            find.reveal = true;
            cx.notify();
        }
        if find.query.is_empty() {
            return;
        }
        let identity = tab.session.identity();
        let query = find.query.clone();
        let case_sensitive = find.case_sensitive;
        let regex = find.regex;
        find.job = Some(cx.spawn(async move |view, cx| {
            // Coalesce typing and cap rescans during sustained output.
            cx.background_executor()
                .timer(Duration::from_millis(if edited { 55 } else { 350 }))
                .await;
            let owner = Arc::new(());
            let token = Arc::downgrade(&owner);
            let (identity, results) = cx
                .background_spawn(async move {
                    let results =
                        identity.scan(&query, regex, case_sensitive, || token.strong_count() == 0);
                    (identity, results)
                })
                .await;
            drop(owner);
            let _ = view.update(cx, |this, cx| {
                let Some(find) = &mut this.overlays.find else {
                    return;
                };
                let Some(tab) = this
                    .tabs
                    .get(find.id)
                    .filter(|t| identity.matches(&t.session))
                else {
                    this.close_find(cx);
                    return;
                };
                find.job = None;
                let Some(results) =
                    results.filter(|r| r.invalid || r.frame == tab.session.find_frame())
                else {
                    this.queue_find(false, cx);
                    return;
                };
                // Keep the selected hit selected when a rescan adds or drops others.
                let selected = find
                    .matches
                    .get(find.selected)
                    .map(|hit| (absolute(hit.start().line.0, find.base), hit.start().column));
                find.revision = results.revision;
                find.base = results.base;
                find.frame = results.frame;
                find.invalid = results.invalid;
                find.truncated = results.truncated;
                find.matches = results.matches;
                find.texts = results.texts;
                let last = find.matches.len().saturating_sub(1);
                let kept = selected.and_then(|(line, column)| {
                    find.matches.iter().position(|hit| {
                        absolute(hit.start().line.0, find.base) == line
                            && hit.start().column == column
                    })
                });
                find.selected = if find.reveal {
                    last
                } else {
                    kept.unwrap_or(find.selected.min(last))
                };
                if std::mem::take(&mut find.reveal) && !find.matches.is_empty() {
                    tab.session.reveal_match(find.hits(), find.selected);
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn step_find(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.overlays.find else {
            return;
        };
        // Skip hits whose text has changed since the scan; the rescan places them again.
        if let Some(tab) = self.tabs.get(find.id)
            && let Some(next) = tab.session.next_hit(find.hits(), find.selected, forward)
        {
            find.selected = next;
            tab.session.reveal_match(find.hits(), next);
            cx.notify();
        }
    }

    pub(super) fn find_key(
        &mut self,
        event: &KeyDownEvent,
        shortcut: Option<Action>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.text.marked.is_empty() {
            return;
        }
        let key = &event.keystroke;
        let mods = key.modifiers;
        let ctrl = mods == Modifiers::control();
        match shortcut {
            Some(Action::Find) => self.close_find(cx),
            Some(
                action @ (Action::Next
                | Action::Previous
                | Action::NextPending
                | Action::NextCompleted),
            ) => {
                self.close_find(cx);
                self.run_shortcut(action, win, cx);
            }
            Some(Action::Paste) => self.paste_clipboard(cx),
            _ => match key.key.as_str() {
                "escape" => self.close_find(cx),
                "up" => self.step_find(false, cx),
                "down" | "enter" => self.step_find(true, cx),
                "backspace" => {
                    self.overlays.find.as_mut().unwrap().query.pop();
                    self.queue_find(true, cx);
                }
                "u" if ctrl => {
                    self.overlays.find.as_mut().unwrap().query.clear();
                    self.queue_find(true, cx);
                }
                "v" if mods == Modifiers::secondary_key(cx) => self.paste_clipboard(cx),
                _ if !mods.platform && (!mods.control || mods.alt) => return,
                _ => {}
            },
        }
        cx.stop_propagation();
    }
}

/// A hit row counted from the start of the terminal, stable across dropped history.
fn absolute(line: i32, base: u64) -> i64 {
    line as i64 + base as i64
}
