//! Text entry, paste and IME composition.
mod keyboard;
mod routing;

use super::{clipboard, paste_bytes};
use crate::Workspace;
use alacritty_terminal::{grid::Scroll, term::TermMode};
use gpui::{
    Bounds, ClipboardItem, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window,
};
use routing::{Field, Target, Text};
use std::ops::Range;
use zeroize::{Zeroize, Zeroizing};

#[cfg(windows)]
use crate::desktop::ime as native;

impl Workspace {
    // Pinyin can consume Ctrl+Tab's key-down but still deliver key-up.
    // A switch handled on key-down already ended the composition.
    #[cfg(windows)]
    pub(crate) fn ime_switch_on_release(
        &mut self,
        event: &gpui::KeyUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::shortcuts::Action;
        if event.keystroke.key != "tab"
            || self.text.marked.is_empty()
            || !matches!(self.input_target(), Target::Terminal(_) | Target::Rename(_))
            || self.overlays.menu.is_some()
        {
            return;
        }
        let mut key = event.keystroke.clone();
        if self
            .text
            .composition
            .as_ref()
            .is_some_and(native::Composition::ctrl_tab)
        {
            key.modifiers = gpui::Modifiers::control();
        }
        if let Some(action @ (Action::Next | Action::Previous)) =
            self.settings.shortcuts.resolve(&key)
        {
            self.run_shortcut(action, window, cx);
            cx.stop_propagation();
        }
    }

    fn input_target(&self) -> Target {
        routing::composition_target(
            &self.overlays,
            self.text.edit.is_some(),
            self.active(),
            |id| self.tabs.live(id).is_some(),
        )
    }

    pub(crate) fn begin_edit(&mut self, cx: &mut Context<Self>) {
        self.save_edit(cx);
        self.text.cancel_composition();
        // The macOS menu bar can start this while another field has the text input.
        self.overlays.search = None;
        self.overlays.find = None;
        self.error = None;
        self.text.edit = self.current().map(Rename::new);
        cx.notify();
    }

    pub(crate) fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.text.marked.is_empty() {
            return;
        }
        self.save_edit(cx);
    }

    /// Save the name when the field loses the input. An unfinished composition is dropped.
    pub(crate) fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = self.text.edit.take() else {
            return;
        };
        self.text.cancel_composition();
        if edit.text != edit.initial
            && let Some(tab) = self.tabs.get_mut(edit.id)
        {
            let name = edit.text.trim();
            tab.name = (!name.is_empty()).then(|| name.into());
            self.record_history(edit.id);
            self.refresh_search_tab(edit.id);
        }
        cx.notify();
    }

    pub(super) fn commit(&mut self, text: &str, cx: &mut Context<Self>) {
        self.insert_text(text, false, cx);
    }

    pub(super) fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.insert_text(text, true, cx);
    }

    fn insert_text(&mut self, text: &str, paste: bool, cx: &mut Context<Self>) {
        match routing::field(&self.overlays, self.text.edit.is_some(), Text::Committed) {
            Field::Blocked => return,
            Field::Prompt => self.overlays.prompt.as_mut().unwrap().insert(text),
            Field::Search(_) => return self.search_input(text, cx),
            Field::Find(_) => return self.find_input(text, cx),
            Field::Preferences(_) => self
                .overlays
                .preferences
                .as_mut()
                .unwrap()
                .insert_query(text),
            Field::Rename => {
                self.text.edit.as_mut().unwrap().insert(text);
                self.error = None;
            }
            Field::Terminal if paste => {
                if let Some(id) = self.active() {
                    self.paste_into(id, text, cx);
                }
                return;
            }
            Field::Terminal => {
                if let Some(tab) = self.active().and_then(|id| self.tabs.live_mut(id)) {
                    tab.cancel_restart_check();
                    tab.session.input(text.as_bytes().to_vec());
                }
            }
        }
        cx.notify();
    }

    pub(super) fn paste_into(&mut self, id: usize, text: &str, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.live_mut(id) {
            tab.cancel_restart_check();
            let s = &tab.session;
            let bracketed = s.mode().contains(TermMode::BRACKETED_PASTE);
            s.input(paste_bytes(text, bracketed));
            cx.notify();
        }
    }

    pub(super) fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        // It can be a password for the SSH login.
        if let Some(text) = clipboard::read(cx).map(Zeroizing::new) {
            self.paste_text(&text, cx);
        }
    }
}

/// Text that has not reached a terminal yet: the IME composition shared by every text
/// target, and the terminal rename field.
#[derive(Default)]
pub(crate) struct TextInput {
    // Windows can deliver the result after a click has changed the active field.
    owner: Option<Target>,
    #[cfg(windows)]
    composition: Option<native::Composition>,
    /// Where the IME candidate window anchors.
    pub caret: Bounds<Pixels>,
    /// The IME composition.
    pub marked: String,
    /// The selection inside the composition, in UTF-16 code units.
    pub marked_selection: Range<usize>,
    /// The rename field, which replaces the name in the tab of the active terminal.
    pub edit: Option<Rename>,
}

pub(crate) struct Rename {
    pub id: usize,
    pub text: String,
    /// The name shown when the field opened. Leaving it unchanged keeps an automatic title.
    initial: String,
    /// The whole name is selected, so typing replaces it.
    pub selected: bool,
}

impl Rename {
    fn new(tab: &crate::Tab) -> Self {
        let name = tab.display_name();
        Self {
            id: tab.id,
            text: name.clone(),
            initial: name,
            selected: true,
        }
    }

    fn insert(&mut self, text: &str) {
        if std::mem::take(&mut self.selected) {
            self.text.clear();
        }
        self.text.extend(text.chars().filter(|c| !c.is_control()));
    }

    fn backspace(&mut self) {
        if std::mem::take(&mut self.selected) {
            self.text.clear();
        } else {
            self.text.pop();
        }
    }

    fn clear(&mut self) {
        self.selected = false;
        self.text.clear();
    }
}

impl TextInput {
    pub(super) fn cancel_composition(&mut self) {
        if self.marked.is_empty() {
            return;
        }
        self.marked.zeroize();
        self.marked_selection = 0..0;
        // All tabs share one HWND. Clearing GPUI preedit alone leaves the old
        // Pinyin buffer alive in Windows, where it joins the next field's input.
        #[cfg(windows)]
        if let Some(composition) = self.composition.take() {
            composition.cancel();
        }
        #[cfg(target_os = "macos")]
        crate::desktop::discard_composition();
        // Keep the old owner until a new composition begins or its late result arrives.
    }

    fn accepts_result(&self, target: Target) -> bool {
        self.owner
            .is_none_or(|owner| owner == target && !self.marked.is_empty())
    }

    pub(super) fn start_character(&mut self) {
        // A fresh character key can follow a cancelled composition with no result.
        if self.marked.is_empty() {
            self.owner = None;
        }
    }
}

// IME positions count UTF-16 code units. GPUI's ShapedLine uses UTF-8 byte offsets.
pub(crate) fn marked_text(text: &str, mut offset: usize) -> (&str, usize) {
    for (index, ch) in text.char_indices() {
        if offset < ch.len_utf16() {
            return (text, index);
        }
        offset -= ch.len_utf16();
    }
    (text, text.len())
}

fn selection(text: &str, range: Option<Range<usize>>) -> Range<usize> {
    let end = text.encode_utf16().count();
    match range {
        Some(range) => range.start.min(range.end).min(end)..range.end.min(end),
        None => end..end,
    }
}

// The shell owns committed text. GPUI keeps only the IME composition and its UTF-16 offsets.
impl EntityInputHandler for Workspace {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let utf16 = self.text.marked.encode_utf16().collect::<Vec<_>>();
        let text = String::from_utf16(utf16.get(range.clone())?).ok()?;
        *adjusted_range = Some(range);
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: if self.text.marked.is_empty() {
                0..0
            } else {
                self.text.marked_selection.clone()
            },
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.text.marked.is_empty()).then(|| 0..self.text.marked.encode_utf16().count())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.text.owner = None;
        #[cfg(windows)]
        self.text.composition.take();
        if !self.text.marked.is_empty() {
            self.text.marked.zeroize();
            self.text.marked_selection = 0..0;
            window.notify_text_input_changed(&self.focus);
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let accept = self.text.accepts_result(self.input_target());
        self.unmark_text(window, cx);
        if accept && !text.is_empty() {
            self.commit(text, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        new_selected_range: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            self.unmark_text(window, cx);
            return;
        }
        let target = self.input_target();
        if !self.text.marked.is_empty() && !self.text.accepts_result(target) {
            return;
        }
        #[cfg(windows)]
        if self.text.marked.is_empty() {
            self.text.composition = native::Composition::begin(window);
        }
        self.text.owner = Some(target);
        // The composition is drawn at the cursor, so bring it back into view like typed input.
        if let Target::Terminal(id) = target
            && let Some(tab) = self.tabs.live(id)
        {
            tab.session.scroll_display(Scroll::Bottom);
        }
        text.clone_into(&mut self.text.marked);
        self.text.marked_selection = selection(text, new_selected_range);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text().map(Zeroizing::new) {
            self.unmark_text(window, cx);
            self.paste_text(&text, cx);
        }
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(self.text.caret)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}

#[test]
fn late_composition_cannot_follow_focus_or_a_cancelled_rename() {
    let mut input = TextInput {
        marked: "pin".into(),
        owner: Some(Target::Terminal(1)),
        ..Default::default()
    };
    assert!(input.accepts_result(Target::Terminal(1)));
    assert!(!input.accepts_result(Target::Terminal(2)));
    input.owner = Some(Target::Rename(1));
    assert!(!input.accepts_result(Target::Terminal(1)));
    input.marked.clear();
    assert!(!input.accepts_result(Target::Rename(1)));
    input.start_character();
    assert!(input.accepts_result(Target::Terminal(2)));
}

#[test]
fn composition_preserves_utf16_selection_and_maps_the_caret_to_bytes() {
    let text = "a😃中";
    assert_eq!(selection(text, Some(1..3)), 1..3);
    assert_eq!(selection(text, Some(3..3)), 3..3);
    assert_eq!(selection(text, None), 4..4);
    assert_eq!(selection("", Some(1..1)), 0..0);
    assert_eq!(marked_text(text, 1).1, 1);
    assert_eq!(marked_text(text, 2).1, 1);
    assert_eq!(marked_text(text, 3).1, 5);
    assert_eq!(marked_text(text, 4).1, text.len());
}

impl Workspace {
    /// Leave the rename field without renaming.
    pub(crate) fn cancel_rename(&mut self, cx: &mut Context<Self>) {
        self.text.edit = None;
        self.text.cancel_composition();
        self.error = None;
        cx.notify();
    }

    pub(crate) fn rename_selected(&self) -> bool {
        self.text.edit.as_ref().is_some_and(|edit| edit.selected)
    }

    /// Keep the name and continue at its end.
    pub(crate) fn deselect_rename(&mut self, cx: &mut Context<Self>) {
        if let Some(edit) = &mut self.text.edit {
            edit.selected = false;
            cx.notify();
        }
    }

    /// Where the IME candidate window anchors, measured while painting.
    pub(crate) fn set_caret(&mut self, bounds: gpui::Bounds<Pixels>, window: &mut Window) {
        if self.text.caret != bounds {
            self.text.caret = bounds;
            if cfg!(target_os = "linux") || !self.text.marked.is_empty() {
                window.invalidate_character_coordinates();
            }
        }
    }
}
