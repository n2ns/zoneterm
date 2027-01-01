//! Editing the file of a preview. The text is an editor of GPUI Base, which owns the cursor, undo
//! and the clipboard. This module loads and saves the text, colors it and protects changes that
//! are not saved.
use super::{
    Workspace,
    preview_content::{self, Token, syntax},
};
use crate::CloseTarget;
use engine::app_name;
use engine::host::{self, FileWritten, Query};
use gpui::{
    AppContext, Context, Entity, HighlightStyle, Hsla, SharedString, Subscription, Task, Window,
};
use gpui_base::input::{
    EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputEvent, InputHighlighter, Rope,
    RopeExt, TabSize,
};
use std::{cell::RefCell, ops::Range, rc::Rc, sync::Arc, time::Duration};

/// What the editor does not show, to write it back with the text.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Format {
    bom: bool,
    endings: Endings,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Endings {
    Lf,
    Crlf,
    /// Each line keeps its own ending in the text.
    Mixed,
}

impl Format {
    /// Split the content of a file into its format and the text for the editor.
    fn open(data: &[u8]) -> Option<(Self, String)> {
        let text = std::str::from_utf8(data).ok()?;
        let body = text.strip_prefix('\u{feff}').unwrap_or(text);
        let crlf = body.matches("\r\n").count();
        let endings = match crlf {
            0 => Endings::Lf,
            _ if crlf == body.matches('\n').count() => Endings::Crlf,
            _ => Endings::Mixed,
        };
        let format = Self {
            bom: body.len() < text.len(),
            endings,
        };
        let body = match endings {
            Endings::Crlf => body.replace("\r\n", "\n"),
            Endings::Lf | Endings::Mixed => body.to_owned(),
        };
        Some((format, body))
    }

    fn save(self, text: &Rope) -> Vec<u8> {
        let mut text = text.to_string();
        if self.endings != Endings::Mixed && text.contains("\r\n") {
            // Pasted text brings its own endings.
            text = text.replace("\r\n", "\n");
        }
        if self.endings == Endings::Crlf {
            text = text.replace('\n', "\r\n");
        }
        if self.bom {
            text.insert(0, '\u{feff}');
        }
        text.into_bytes()
    }
}

/// What Tab inserts: a tab if more lines start with one, or else the smallest usual step.
fn indentation(text: &str) -> TabSize {
    let (mut tabs, mut spaces, mut two) = (0, 0, false);
    for line in text.lines() {
        match line.len() - line.trim_start_matches(' ').len() {
            0 => tabs += usize::from(line.starts_with('\t')),
            width => {
                spaces += 1;
                two |= width % 4 == 2;
            }
        }
    }
    TabSize {
        tab_size: if two && tabs <= spaces { 2 } else { 4 },
        hard_tabs: tabs > spaces,
    }
}

type Spans = Vec<(Range<usize>, Token)>;

/// The colors of each line. They follow the edits until the background has colored the new text.
#[derive(Default)]
struct Colors {
    text: Rope,
    lines: Vec<Spans>,
    paint: Option<Box<dyn Fn(Token) -> Option<Hsla>>>,
}

impl Colors {
    fn edit(&mut self, edit: &InputEdit, text: &Rope) {
        if self.text.len() == text.len() && self.text == *text {
            return;
        }
        self.text = text.clone();
        let (start, old, new) = (
            edit.start_position,
            edit.old_end_position,
            edit.new_end_position,
        );
        if old.row >= self.lines.len() {
            self.lines.truncate(start.row);
            return;
        }
        let head = self.lines[start.row]
            .iter()
            .filter(|(range, _)| range.start < start.column)
            .cloned();
        let mut first: Spans = head.collect();
        let tail = self.lines[old.row]
            .iter()
            .filter(|(range, _)| range.end > old.column)
            .map(|(range, token)| {
                let shift = |column: usize| column.max(old.column) - old.column + new.column;
                (shift(range.start)..shift(range.end), *token)
            });
        let mut last: Spans = tail.collect();
        let mut lines = Vec::with_capacity(new.row - start.row + 1);
        if start.row == new.row {
            // A change within a word or string keeps its color.
            if let (Some(left), Some(right)) = (first.last_mut(), last.first())
                && left.0.end > start.column
                && left.1 == right.1
            {
                left.0.end = right.0.end;
                last.remove(0);
            }
            clip(&mut first, start.column.max(new.column));
            let end = first.last().map_or(0, |(range, _)| range.end);
            last.retain(|(range, _)| range.start >= end);
            first.append(&mut last);
            lines.push(first);
        } else {
            clip(&mut first, start.column);
            lines.push(first);
            lines.resize_with(new.row - start.row, Spans::new);
            lines.push(last);
        }
        self.lines.splice(start.row..=old.row, lines);
    }

    /// Runs that cover `range` without a gap.
    fn runs(&self, range: &Range<usize>) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut runs = Vec::new();
        let mut at = range.start;
        let first = self
            .text
            .offset_to_point(range.start.min(self.text.len()))
            .row;
        if let Some(paint) = &self.paint {
            for (row, spans) in self.lines.iter().enumerate().skip(first) {
                let start = self.text.line_start_offset(row);
                if start >= range.end {
                    break;
                }
                for (span, token) in spans {
                    let (from, to) = (
                        (start + span.start).max(at),
                        (start + span.end).min(range.end),
                    );
                    let Some(color) = (from < to).then(|| paint(*token)).flatten() else {
                        continue;
                    };
                    if at < from {
                        runs.push((at..from, HighlightStyle::default()));
                    }
                    let style = HighlightStyle {
                        color: Some(color),
                        ..Default::default()
                    };
                    runs.push((from..to, style));
                    at = to;
                }
            }
        }
        if at < range.end {
            runs.push((at..range.end, HighlightStyle::default()));
        }
        runs
    }
}

/// Cut a span that reaches past `end` when the text behind it is gone.
fn clip(spans: &mut Spans, end: usize) {
    if let Some((range, _)) = spans.last_mut() {
        range.end = range.end.min(end.max(range.start));
    }
}

struct Highlighter(Rc<RefCell<Colors>>);

impl InputHighlighter for Highlighter {
    fn language(&self) -> SharedString {
        LANGUAGE.into()
    }

    fn update(
        &mut self,
        edit: Option<InputEdit>,
        text: &Rope,
        _: bool,
        _: &mut Window,
        _: &mut Context<EditorState>,
    ) {
        if let Some(edit) = edit {
            self.0.borrow_mut().edit(&edit, text);
        }
    }

    fn styles(
        &self,
        range: &Range<usize>,
        _: &dyn HighlightStyleResolver,
    ) -> Vec<(Range<usize>, HighlightStyle)> {
        self.0.borrow().runs(range)
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}

const LANGUAGE: &str = "file";

/// What to do once the changes are saved or given up.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Leave {
    Close,
    Open(SharedString),
    Window,
}

pub(crate) struct Editor {
    pub state: Entity<EditorState>,
    /// The editor is shown, not the preview of its text.
    pub visible: bool,
    /// The text differs from the file as it was last read or written, or is on its way there.
    pub unsaved: bool,
    /// The content of the file as it was last read or written.
    disk: Arc<Vec<u8>>,
    saved: Rope,
    format: Format,
    /// The text on its way to the file.
    saving: Option<Rope>,
    /// Save once more after that, because the user asked again in the meantime.
    save_again: bool,
    leave: Option<Leave>,
    colors: Rc<RefCell<Colors>>,
    coloring: bool,
    save_task: Task<()>,
    color_task: Task<()>,
    _changes: Subscription,
}

impl Editor {
    /// Set the colors of the tokens for the current theme.
    pub(crate) fn paint(&self, color: impl Fn(Token) -> Option<Hsla> + 'static) {
        self.colors.borrow_mut().paint = Some(Box::new(color));
    }

    pub(crate) fn saving(&self) -> bool {
        self.saving.is_some()
    }
}

impl Workspace {
    fn editor(&mut self) -> Option<&mut Editor> {
        self.overlays.preview.as_mut()?.editor.as_mut()
    }

    /// Edit the file of the preview, or return to its editor.
    pub(crate) fn edit_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.editor() {
            editor.visible = true;
            cx.notify();
        } else if let Some(preview) = &self.overlays.preview {
            // An AI client may have changed the file since the preview was opened.
            self.open_preview(preview.path.clone(), true, win, cx);
        }
    }

    /// Put the preview of the edited text in place of the editor.
    pub(crate) fn preview_edited(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = &mut self.overlays.preview else {
            return;
        };
        let path = preview.path.clone();
        let Some(editor) = &mut preview.editor else {
            return;
        };
        if !editor.unsaved && editor.saving.is_none() {
            return self.open_preview(path, false, win, cx);
        }
        editor.visible = false;
        let (format, text) = (editor.format, editor.state.read(cx).text().clone());
        let decode = cx.background_spawn(async move {
            (preview_content::decode(&path, &format.save(&text)), None)
        });
        preview.content = None;
        preview.scroll = Default::default();
        self.show_content(decode, None, false, win, cx);
        cx.notify();
    }

    /// Open an editor for the file of the preview, whose content is `data`.
    pub(super) fn start_editor(
        &mut self,
        data: Vec<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((format, text)) = Format::open(&data) else {
            return;
        };
        let colors = Rc::new(RefCell::new(Colors::default()));
        let numbers = self.settings.preview_line_numbers;
        // Prose has one long line for each paragraph.
        let path = self.overlays.preview.as_ref().map(|p| p.path.as_ref());
        let wrap = path.is_some_and(preview_content::is_markdown);
        let state = cx.new(|cx| {
            let mut state = EditorState::new(window, cx)
                .language(LANGUAGE)
                .folding(false)
                .auto_close(false)
                .indent_guides(false)
                .soft_wrap(wrap)
                .searchable(false)
                .line_number(numbers)
                .tab_size(indentation(&text));
            let colors = colors.clone();
            state.set_highlighter_factory(
                Rc::new(move |_| Some(Box::new(Highlighter(colors.clone())))),
                cx,
            );
            state.set_value(text, window, cx);
            state
        });
        let changes = cx.subscribe(&state, |app, state, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            if let Some(editor) = app.editor().filter(|editor| editor.state == state) {
                // Until a save ends, the file can get another text than the last known one.
                editor.unsaved = editor.saving.is_some() || *state.read(cx).text() != editor.saved;
                app.color_editor(Duration::from_millis(120), cx);
                cx.notify();
            }
        });
        let saved = state.read(cx).text().clone();
        colors.borrow_mut().text = saved.clone();
        let Some(preview) = &mut self.overlays.preview else {
            return;
        };
        preview.editor = Some(Editor {
            state,
            visible: true,
            unsaved: false,
            disk: Arc::new(data),
            saved,
            format,
            saving: None,
            save_again: false,
            leave: None,
            colors,
            coloring: false,
            save_task: Task::ready(()),
            color_task: Task::ready(()),
            _changes: changes,
        });
        self.color_editor(Duration::ZERO, cx);
        cx.notify();
    }

    /// Color the text in the background, and again if it changed in the meantime.
    fn color_editor(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let Some(preview) = &mut self.overlays.preview else {
            return;
        };
        let path = preview.path.clone();
        let Some(editor) = &mut preview.editor else {
            return;
        };
        if std::mem::replace(&mut editor.coloring, true) {
            return;
        }
        let state = editor.state.downgrade();
        editor.color_task = cx.spawn(async move |view, cx| {
            let mut wait = delay;
            loop {
                cx.background_executor().timer(wait).await;
                wait = Duration::from_millis(120);
                let Ok(text) = state.read_with(cx, |state, _| state.text().clone()) else {
                    return;
                };
                let (path, source) = (path.clone(), text.clone());
                let lines = cx
                    .background_spawn(async move { syntax::source(&path, &source.to_string()) })
                    .await;
                let done = view.update(cx, |app, cx| {
                    let Some(editor) = app.editor() else {
                        return true;
                    };
                    if *editor.state.read(cx).text() != text {
                        return false;
                    }
                    editor.coloring = false;
                    let lines = lines.into_iter().flatten().map(|line| line.spans);
                    {
                        let mut colors = editor.colors.borrow_mut();
                        colors.text = text;
                        colors.lines = lines.collect();
                    }
                    editor.state.update(cx, |state, cx| state.refresh(cx));
                    true
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        });
    }

    /// The editor takes the keyboard while nothing covers it, and gives it back afterwards.
    pub(crate) fn sync_editor_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self
            .overlays
            .preview
            .as_ref()
            .and_then(|p| p.editor.as_ref())
        else {
            return;
        };
        let covered = self.overlays.blocks_chrome()
            || self.overlays.search.is_some()
            || self.overlays.preferences.is_some()
            || self.overlays.menu.is_some()
            || self.text.edit.is_some();
        let handle = editor.state.read(cx).presentation().focus_handle().clone();
        if editor.visible && !covered {
            if self.focus.is_focused(window) {
                editor.state.update(cx, |state, cx| state.focus(window, cx));
            }
        } else if handle.is_focused(window) {
            self.focus.focus(window, cx);
        }
    }

    pub(crate) fn save_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.write_editor(false, win, cx);
    }

    /// Write the text to the file. Without `overwrite`, only if the file still has the content
    /// that was last read or written. During another save, this one follows it.
    fn write_editor(&mut self, overwrite: bool, win: &mut Window, cx: &mut Context<Self>) {
        let Some(preview) = &mut self.overlays.preview else {
            return;
        };
        let (host, path) = (preview.host.clone(), preview.path.clone());
        let Some(editor) = &mut preview.editor else {
            return;
        };
        let state = editor.state.read(cx);
        if state.is_composing() {
            // Nothing is saved now, so a later save must not close anything.
            editor.leave = None;
            return;
        }
        if editor.saving.is_some() {
            editor.save_again = true;
            return;
        }
        if !editor.unsaved {
            return;
        }
        let text = state.text().clone();
        editor.saving = Some(text.clone());
        let (format, disk) = (editor.format, editor.disk.clone());
        let write = cx.background_spawn(async move {
            let data = format.save(&text);
            let expected = (!overwrite).then_some(disk.as_slice());
            let result = host::write_file(&Query::default(), &host, &path, expected, &data);
            (result, data)
        });
        editor.save_task = cx.spawn_in(win, async move |view, cx| {
            let (result, data) = write.await;
            let _ = view.update_in(cx, |app, win, cx| app.finish_save(result, data, win, cx));
        });
        self.error = None;
        cx.notify();
    }

    fn finish_save(
        &mut self,
        result: FileWritten,
        data: Vec<u8>,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.notify();
        let asking = self.overlays.pending_close.is_some();
        let Some(editor) = self.editor() else {
            return;
        };
        let Some(text) = editor.saving.take() else {
            return;
        };
        let again = std::mem::take(&mut editor.save_again);
        match result {
            FileWritten::Done => {
                editor.unsaved = *editor.state.read(cx).text() != text;
                editor.saved = text;
                editor.disk = Arc::new(data);
                if !editor.unsaved {
                    if let Some(leave) = editor.leave.take() {
                        self.leave_file(leave, win, cx);
                    }
                } else if again {
                    self.save_file(win, cx);
                } else if !asking {
                    // The user went on typing instead of leaving.
                    editor.leave = None;
                }
            }
            FileWritten::Changed if !asking => self.ask_close(CloseTarget::Changed),
            FileWritten::Changed => {
                editor.leave = None;
                self.error = Some(
                    tr!(
                        "未保存：文件已在外部改动",
                        concat!(
                            "Not saved: the file was changed outside of ",
                            app_name!(),
                            "."
                        )
                    )
                    .into(),
                );
            }
            FileWritten::Denied => {
                editor.leave = None;
                self.error = Some(
                    tr!(
                        "未保存：没有写入此文件的权限",
                        "Not saved: you do not have permission to write this file."
                    )
                    .into(),
                );
            }
            FileWritten::Failed => {
                editor.leave = None;
                self.error = Some(
                    tr!(
                        "未保存：主机无响应或无法写入文件",
                        "Not saved: the host did not answer or could not write the file."
                    )
                    .into(),
                );
            }
        }
    }

    /// Ask what to do with unsaved changes before `leave`. Returns false if there are none.
    pub(super) fn keep_unsaved(&mut self, leave: Leave, cx: &mut Context<Self>) -> bool {
        if !self.overlays.unsaved() {
            return false;
        }
        let asking = self.overlays.pending_close.is_some();
        if !asking && let Some(editor) = self.editor() {
            editor.leave = Some(leave);
            // The save that is running decides if it has all changes.
            if editor.saving.as_ref() != Some(editor.state.read(cx).text()) {
                self.ask_close(CloseTarget::Unsaved);
            }
        }
        cx.notify();
        true
    }

    /// Close the preview because its place is needed. Unsaved changes stay in front until the
    /// user decides about them.
    pub(super) fn yield_preview(&mut self, cx: &mut Context<Self>) {
        if !self.keep_unsaved(Leave::Close, cx) {
            self.overlays.preview = None;
        }
    }

    fn leave_file(&mut self, leave: Leave, win: &mut Window, cx: &mut Context<Self>) {
        self.overlays.preview = None;
        match leave {
            Leave::Close => self.close_preview(win, cx),
            Leave::Open(path) => self.preview_file(path, win, cx),
            Leave::Window => {
                if self.request_window_close(win, cx) {
                    win.remove_window();
                }
            }
        }
    }

    pub(super) fn cancel_leave(&mut self) {
        if let Some(editor) = self.editor() {
            editor.leave = None;
        }
    }

    pub(super) fn discard_changes(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let leave = self.editor().and_then(|editor| editor.leave.take());
        self.leave_file(leave.unwrap_or(Leave::Close), win, cx);
    }

    pub(super) fn overwrite_file(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(win, cx);
        self.write_editor(true, win, cx);
    }

    /// The second choice of the dialog about unsaved changes, or about a file that changed.
    pub(crate) fn close_alternative(
        &mut self,
        target: CloseTarget,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.overlays.pending_close != Some(target) {
            return;
        }
        self.overlays.pending_close = None;
        self.focus.focus(win, cx);
        match target {
            CloseTarget::Unsaved => self.save_file(win, cx),
            CloseTarget::Changed => {
                // Read the file again and drop the changes.
                if let Some(preview) = &self.overlays.preview {
                    self.open_preview(preview.path.clone(), true, win, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_base::input::Point;

    #[test]
    fn saving_restores_the_mark_and_the_line_endings() {
        for (data, endings) in [
            ("a\nb\n", Endings::Lf),
            ("", Endings::Lf),
            ("\u{feff}a\r\nb\r\n", Endings::Crlf),
            ("a\r\nb\nc", Endings::Mixed),
        ] {
            let (format, text) = Format::open(data.as_bytes()).unwrap();
            assert_eq!(format.endings, endings);
            assert!(!text.starts_with('\u{feff}'));
            assert_eq!(format.save(&Rope::from(text.as_str())), data.as_bytes());
        }
        let save = |endings, text: &str| {
            let format = Format {
                bom: false,
                endings,
            };
            String::from_utf8(format.save(&Rope::from(text))).unwrap()
        };
        assert_eq!(save(Endings::Lf, "a\r\npasted\n"), "a\npasted\n");
        assert_eq!(save(Endings::Crlf, "a\r\npasted\n"), "a\r\npasted\r\n");
    }

    #[test]
    fn indentation_follows_the_file() {
        let of = |text| {
            let size = indentation(text);
            (size.tab_size, size.hard_tabs)
        };
        assert_eq!(of("a\n    b\n        c\n"), (4, false));
        assert_eq!(of("a:\n  b:\n    c\n"), (2, false));
        assert_eq!(of("a:\n\tb\n\tc\n  # d\n"), (4, true));
        assert_eq!(of(""), (4, false));
    }

    fn colors(text: &str) -> Colors {
        Colors {
            text: Rope::from(text),
            lines: syntax::source("a.json", text)
                .unwrap()
                .into_iter()
                .map(|line| line.spans)
                .collect(),
            paint: Some(Box::new(|_| Some(gpui::red()))),
        }
    }

    fn replace(colors: &mut Colors, range: Range<usize>, new: &str) {
        let old = colors.text.clone();
        let mut text = old.to_string();
        text.replace_range(range.clone(), new);
        let text = Rope::from(text.as_str());
        let end = range.start + new.len();
        let edit = InputEdit {
            start_byte: range.start,
            old_end_byte: range.end,
            new_end_byte: end,
            start_position: old.offset_to_point(range.start),
            old_end_position: old.offset_to_point(range.end),
            new_end_position: text.offset_to_point(end),
        };
        colors.edit(&edit, &text);
        // Every row has its spans, in order and within the line, and the runs leave no gap.
        for (row, spans) in colors.lines.iter().enumerate() {
            let mut at = 0;
            for (span, _) in spans {
                assert!(at <= span.start && span.end <= text.line_len(row), "{row}");
                at = span.end;
            }
        }
        let mut at = 0;
        for (run, _) in colors.runs(&(0..text.len())) {
            assert_eq!(run.start, at);
            at = run.end;
        }
        assert_eq!(at, text.len());
    }

    #[test]
    fn colors_follow_edits_before_the_text_is_colored_again() {
        let text = "{\n  \"a\": \"text\",\n  \"b\": 12\n}\n";
        let mut one = colors(text);
        let spans = one.lines[1].clone();
        let at = text.find("ext").unwrap();
        replace(&mut one, at..at, "é");
        assert_eq!(one.lines[1].len(), spans.len());
        assert_eq!(
            one.lines[1].last().unwrap().0.end,
            spans.last().unwrap().0.end + 2
        );
        replace(&mut one, at..at + 4, "");

        let mut many = colors(text);
        let last = many.lines[2].clone();
        replace(&mut many, at..at, "x\ny\nz");
        assert_eq!(many.lines[5 - 1], last);
        let end = at + "x\ny\nz".len();
        replace(&mut many, at..end, "");
        assert_eq!(many.lines[2], last);
        let all = many.text.len();
        replace(&mut many, 0..all, "new\ntext");
        replace(&mut many, 0..0, "a");

        let mut empty = Colors {
            text: Rope::from("a\nb"),
            ..Default::default()
        };
        replace(&mut empty, 1..2, "\n\n");
        assert_eq!(empty.text.offset_to_point(2), Point::new(1, 0));
    }
}
