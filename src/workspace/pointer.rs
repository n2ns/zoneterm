use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{TermMode, viewport_to_point};
use gpui::{
    Bounds, Context, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    ScrollDelta, ScrollEvent, Window,
};

use crate::Workspace;
use crate::screen::Metrics;

mod links;

fn cell(
    bounds: Bounds<Pixels>,
    pos: gpui::Point<Pixels>,
    grid: &impl Dimensions,
    metrics: &Metrics,
) -> (Point<usize>, Side) {
    let x = f32::from(pos.x - bounds.left()) / metrics.cell_w;
    let y = f32::from(pos.y - bounds.top()) / metrics.cell_h;
    let col = (x as usize).min(grid.columns() - 1);
    let row = (y as usize).min(grid.screen_lines() - 1);
    let side = if x < col as f32 + 0.5 {
        Side::Left
    } else {
        Side::Right
    };
    (Point::new(row, Column(col)), side)
}

/// The cell on the program's own screen of `p` in a view scrolled back by `offset`. `None` in the
/// history above that screen.
fn live_cell(p: Point<usize>, offset: usize) -> Option<Point<usize>> {
    Some(Point::new(p.line.checked_sub(offset)?, p.column))
}

/// ZoneTerm copies selections unless a program reports the mouse.
/// An exited program leaves its mouse mode behind.
fn n2n_owns_mouse(exited: bool, mode: TermMode) -> bool {
    exited || !mode.intersects(TermMode::MOUSE_MODE)
}

fn reports_mouse(mode: TermMode, modifiers: Modifiers) -> bool {
    !modifiers.shift && mode.intersects(TermMode::MOUSE_MODE)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Press {
    Selection,
    Report(u8),
}

impl Press {
    fn new(button: MouseButton, report: bool) -> Option<Self> {
        match (button, report) {
            (MouseButton::Left, false) => Some(Self::Selection),
            (MouseButton::Left, true) => Some(Self::Report(0)),
            (MouseButton::Middle, true) => Some(Self::Report(1)),
            _ => None,
        }
    }

    fn matches(self, button: MouseButton) -> bool {
        Self::new(button, self != Self::Selection) == Some(self)
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TerminalDrag {
    pub(crate) id: usize,
    pub(crate) from_sidebar: bool,
}

/// Pointer state over terminals: pressed buttons and a tab being dragged.
#[derive(Default)]
pub(crate) struct PointerState {
    pub(super) pressed: Pressed,
    pub(crate) drag: Option<TerminalDrag>,
}

#[derive(Default)]
pub(super) struct Pressed {
    buttons: [Option<Press>; 2],
    link: Option<(gpui::Point<Pixels>, String)>,
    hovered: Option<usize>,
    /// The last motion report (tab, cell, button). xterm reports motion only when the
    /// pointer enters another cell.
    motion: Option<(usize, Point<usize>, u8)>,
}

impl Pressed {
    fn press(&mut self, press: Press) {
        let index = match press {
            Press::Selection => 0,
            Press::Report(code) => code as usize,
        };
        self.buttons[index] = Some(press);
    }

    fn find(&mut self, button: MouseButton) -> Option<&mut Option<Press>> {
        self.buttons
            .iter_mut()
            .find(|slot| slot.is_some_and(|p| p.matches(button)))
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

fn mouse_report(
    mode: TermMode,
    point: Point<usize>,
    button: u8,
    modifiers: Modifiers,
    release: bool,
) -> Option<Vec<u8>> {
    if !mode.intersects(TermMode::MOUSE_MODE) {
        return None;
    }
    let modifiers = 8 * u8::from(modifiers.alt) + 16 * u8::from(modifiers.control);
    if mode.contains(TermMode::SGR_MOUSE) {
        let code = button + modifiers;
        let end = if release { 'm' } else { 'M' };
        return Some(
            format!(
                "\x1b[<{code};{};{}{end}",
                point.column.0 + 1,
                point.line + 1
            )
            .into_bytes(),
        );
    }
    // X10 adds 32 to one-based coordinates. The UTF-8 extension allows up to two bytes.
    // Ignore out-of-range presses, but clamp releases so a drag can end at the edge.
    let utf8 = mode.contains(TermMode::UTF8_MOUSE);
    let max = if utf8 { 0x7ff - 33 } else { 0xff - 33 };
    if !release && (point.column.0 > max || point.line > max) {
        return None;
    }
    let mut bytes = Vec::with_capacity(8);
    let code = if release { 3 } else { button };
    bytes.extend_from_slice(&[0x1b, b'[', b'M', 32 + code + modifiers]);
    for index in [point.column.0, point.line] {
        let value = index.min(max) + 33;
        if utf8 && value >= 128 {
            bytes.push(0xc0 | (value >> 6) as u8);
            bytes.push(0x80 | (value & 0x3f) as u8);
        } else {
            bytes.push(value as u8);
        }
    }
    Some(bytes)
}

impl Workspace {
    pub(crate) fn terminal_cursor(&self, id: usize) -> gpui::CursorStyle {
        if self.pointer.pressed.hovered == Some(id) {
            gpui::CursorStyle::PointingHand
        } else {
            gpui::CursorStyle::IBeam
        }
    }

    pub(crate) fn link_modifiers_changed(
        &mut self,
        e: &gpui::ModifiersChangedEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if e.modifiers != Modifiers::secondary_key(cx) {
            self.pointer.pressed.link = None;
            self.link_hover(None, win.mouse_position(), e.modifiers, cx);
            return;
        }
        let pos = win.mouse_position();
        let visible = self.projects.panes().visible();
        let id = self
            .tabs
            .iter()
            .find(|t| t.view.bounds.contains(&pos) && visible.contains(&t.id))
            .map(|t| t.id);
        self.link_hover(id, pos, e.modifiers, cx);
    }

    fn link_hover(
        &mut self,
        id: Option<usize>,
        position: gpui::Point<Pixels>,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        let hovered = id.filter(|id| {
            modifiers == Modifiers::secondary_key(cx)
                && self
                    .tabs
                    .iter()
                    .find(|t| t.id == *id)
                    .is_some_and(|t| links::at(t, position, &self.metrics).is_some())
        });
        if hovered != self.pointer.pressed.hovered {
            self.pointer.pressed.hovered = hovered;
            cx.notify();
        }
    }

    pub(crate) fn mouse_down(
        &mut self,
        id: usize,
        e: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(id) else {
            return;
        };
        let mut term = tab.session.grid_lock();
        let mode = *term.mode();
        // Right-click always pastes. Claude Code reports the mouse but ignores this button.
        if e.button == MouseButton::Right {
            drop(term);
            if self.active() != Some(id) || self.text.edit.is_some() {
                self.activate(id, cx);
            }
            self.focus.focus(window, cx);
            if let Some(text) = super::clipboard::read(cx) {
                self.paste_into(id, &text, cx);
            }
            return;
        }
        let Some(press) = Press::new(e.button, !tab.exited && reports_mouse(mode, e.modifiers))
        else {
            return;
        };
        let (p, side) = cell(tab.view.bounds, e.position, term.grid(), &self.metrics);
        if e.button == MouseButton::Left {
            self.pointer.pressed.link = None;
            // Ctrl+click on a link, Cmd+click on macOS, opens it, also while a program reports
            // the mouse. Clicks elsewhere still reach the program.
            if e.modifiers == Modifiers::secondary_key(cx)
                && let Some(url) = links::at(tab, e.position, &self.metrics)
            {
                drop(term);
                if self.active() != Some(id) || self.text.edit.is_some() {
                    self.activate(id, cx);
                }
                self.focus.focus(window, cx);
                self.pointer.pressed.link = Some((e.position, url));
                return;
            }
        }
        // A press on the history or one X10 cannot encode is not reported, but it still selects
        // the pane.
        let mut tracked = true;
        let offset = term.grid().display_offset();
        let live = live_cell(p, offset);
        if let Press::Report(code) = press {
            if let Some(bytes) = live.and_then(|p| mouse_report(mode, p, code, e.modifiers, false))
            {
                term.selection = None;
                tab.session.reply(bytes);
            } else {
                tracked = false;
            }
        } else {
            let ty = match e.click_count {
                2 => SelectionType::Semantic,
                3 => SelectionType::Lines,
                _ => SelectionType::Simple,
            };
            let start = viewport_to_point(offset, p);
            term.selection = Some(Selection::new(ty, start, side));
        }
        drop(term);
        if self.active() != Some(id) || self.text.edit.is_some() {
            self.activate(id, cx);
        }
        self.focus.focus(window, cx);
        if tracked {
            // Choose the drag owner on press so releasing Shift cannot send an unmatched release.
            self.pointer.pressed.press(press);
            // Like xterm, count drag motion from the pressed cell.
            self.pointer.pressed.motion = match press {
                Press::Report(code) => live.map(|p| (id, p, 32 + code)),
                Press::Selection => None,
            };
        }
        cx.notify();
    }

    pub(crate) fn mouse_move(
        &mut self,
        id: usize,
        e: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.text.edit.is_some() {
            return;
        }
        let pressed = if let Some(button) = e.pressed_button {
            if self.active() != Some(id) {
                return;
            }
            if let Some((start, _)) = &self.pointer.pressed.link
                && (*start - e.position).magnitude() > 4.
            {
                self.pointer.pressed.link = None;
            }
            match self.pointer.pressed.find(button).copied().flatten() {
                Some(Press::Selection) => {
                    self.extend_selection(e.position, cx);
                    return;
                }
                Some(Press::Report(code)) => Some(code),
                None => return,
            }
        } else {
            self.pointer.pressed.buttons.fill(None);
            self.pointer.pressed.link = None;
            self.link_hover(Some(id), e.position, e.modifiers, cx);
            None
        };
        let Some(tab) = self.tabs.live(id) else {
            return;
        };
        let term = tab.session.grid_lock();
        let mode = *term.mode();
        let button = if let Some(code) = pressed
            && mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
        {
            32 + code
        } else if e.pressed_button.is_none()
            && mode.contains(TermMode::MOUSE_MOTION)
            && reports_mouse(mode, e.modifiers)
        {
            35
        } else {
            return;
        };
        let (p, _) = cell(tab.view.bounds, e.position, term.grid(), &self.metrics);
        // A drag into the history stays in the first row.
        let p = match live_cell(p, term.grid().display_offset()) {
            Some(p) => p,
            None if pressed.is_some() => Point::new(0, p.column),
            None => return,
        };
        if self.pointer.pressed.motion.replace((id, p, button)) == Some((id, p, button)) {
            return;
        }
        if let Some(bytes) = mouse_report(mode, p, button, e.modifiers, false) {
            tab.session.reply(bytes);
        }
    }

    pub(crate) fn mouse_up(
        &mut self,
        id: usize,
        e: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Other panes get mouse_up_out before mouse_up reaches the pane that started the drag.
        // Only that pane can end it.
        if self.active() != Some(id) {
            return;
        }
        if e.button == MouseButton::Left
            && let Some((start, url)) = self.pointer.pressed.link.take()
        {
            if e.modifiers == Modifiers::secondary_key(cx)
                && (start - e.position).magnitude() <= 4.
                && self
                    .current()
                    .and_then(|tab| links::at(tab, e.position, &self.metrics))
                    .as_ref()
                    == Some(&url)
            {
                cx.open_url(&url);
            }
            return;
        }
        let Some(press) = self.pointer.pressed.find(e.button).and_then(Option::take) else {
            return;
        };
        if self.text.edit.is_some() {
            return;
        }
        match press {
            Press::Selection => {
                self.extend_selection(e.position, cx);
                self.copy_selection(cx);
            }
            Press::Report(code) => {
                let Some(tab) = self.current().filter(|tab| !tab.exited) else {
                    return;
                };
                let term = tab.session.grid_lock();
                let (p, _) = cell(tab.view.bounds, e.position, term.grid(), &self.metrics);
                let p =
                    live_cell(p, term.grid().display_offset()).unwrap_or(Point::new(0, p.column));
                if let Some(bytes) = mouse_report(*term.mode(), p, code, e.modifiers, true) {
                    tab.session.reply(bytes);
                }
            }
        }
    }

    /// Copy on select, unless a program reports the mouse. Such programs copy themselves.
    fn copy_selection(&self, cx: &mut Context<Self>) {
        let Some(tab) = self.current() else { return };
        if !n2n_owns_mouse(tab.exited, tab.session.mode()) {
            return;
        }
        if let Some(text) = tab.session.selection_text().filter(|text| !text.is_empty()) {
            super::clipboard::write(cx, text);
        }
    }

    fn extend_selection(&self, position: gpui::Point<Pixels>, cx: &mut Context<Self>) {
        let Some(tab) = self.current() else { return };
        let mut term = tab.session.grid_lock();
        let (p, side) = cell(tab.view.bounds, position, term.grid(), &self.metrics);
        let point = viewport_to_point(term.grid().display_offset(), p);
        if let Some(selection) = &mut term.selection {
            selection.update(point, side);
            cx.notify();
        }
    }

    pub(crate) fn wheel(
        &mut self,
        id: usize,
        e: &ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.text.edit.is_some() {
            return;
        }
        let delta = match e.delta {
            ScrollDelta::Lines(lines) => lines,
            ScrollDelta::Pixels(p) => gpui::point(
                f32::from(p.x) / self.metrics.cell_w,
                f32::from(p.y) / self.metrics.cell_h,
            ),
        };
        if e.modifiers.secondary(cx) && !e.modifiers.shift && !e.modifiers.alt {
            if delta.y != 0. {
                self.zoom_terminal(delta.y.signum() as i32, cx);
            }
            return;
        }
        let Some(tab) = self.tabs.get_mut(id) else {
            return;
        };
        // On Windows, GPUI converts Shift + wheel to horizontal scrolling.
        tab.view.wheel_remainder += if e.modifiers.shift && delta.y == 0. {
            delta.x
        } else {
            delta.y
        };
        let lines = tab.view.wheel_remainder.trunc() as i32;
        if lines == 0 {
            return;
        }
        tab.view.wheel_remainder = tab.view.wheel_remainder.fract();
        let term = tab.session.grid_lock();
        let mode = *term.mode();
        // Windows can use u32::MAX as the line count for page scrolling.
        let count = (lines.unsigned_abs() as usize).min(term.screen_lines());
        let (p, _) = cell(tab.view.bounds, e.position, term.grid(), &self.metrics);
        let live = live_cell(p, term.grid().display_offset());
        drop(term);
        if let Some(p) = live.filter(|_| !tab.exited && reports_mouse(mode, e.modifiers)) {
            let button = if lines > 0 { 64 } else { 65 };
            if let Some(bytes) = mouse_report(mode, p, button, e.modifiers, false) {
                tab.session.reply(bytes.repeat(count));
            }
        } else if !tab.exited
            && !e.modifiers.shift
            && mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL)
        {
            let prefix = if mode.contains(TermMode::APP_CURSOR) {
                b'O'
            } else {
                b'['
            };
            let key = [0x1b, prefix, if lines > 0 { b'A' } else { b'B' }];
            tab.session.input(key.repeat(count));
        } else {
            tab.session.scroll(lines.signum() * count as i32);
            cx.notify();
        }
    }
}

impl Workspace {
    /// GPUI started dragging a tab.
    pub(crate) fn start_terminal_drag(&mut self, drag: super::pointer::TerminalDrag) {
        self.pointer.drag = Some(drag);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alacritty_terminal::term::test::TermSize;
    use gpui::{point, px, size};

    #[test]
    fn n2n_owns_the_mouse_unless_a_live_program_reports_it() {
        assert!(n2n_owns_mouse(false, TermMode::empty()));
        assert!(!n2n_owns_mouse(false, TermMode::MOUSE_REPORT_CLICK));
        // A program that exited while reporting the mouse leaves the mode behind.
        assert!(n2n_owns_mouse(true, TermMode::MOUSE_REPORT_CLICK));
    }

    #[test]
    fn simultaneous_presses_release_independently() {
        use MouseButton::{Left, Middle};
        for order in [[Left, Middle], [Middle, Left]] {
            let mut held = Pressed::default();
            for button in [Left, Middle] {
                held.press(Press::new(button, true).unwrap());
            }
            for button in order {
                assert_eq!(
                    held.find(button).and_then(Option::take),
                    Press::new(button, true)
                );
                assert!(held.find(button).is_none());
            }
        }
    }

    #[test]
    fn adjacent_columns_use_their_own_grid_origin() {
        let grid = TermSize::new(12, 5);
        let mut metrics = Metrics::default();
        metrics.cell_w = 13.;
        metrics.cell_h = 29.;
        let area = size(px(12. * metrics.cell_w), px(5. * metrics.cell_h));
        let left = Bounds::new(point(px(20.), px(10.)), area);
        let right = Bounds::new(point(left.right(), left.top()), area);
        let pos = point(
            right.left() + px(2.5 * metrics.cell_w),
            right.top() + px(3. * metrics.cell_h),
        );
        assert_eq!(
            cell(right, pos, &grid, &metrics),
            (Point::new(3, Column(2)), Side::Right)
        );
        assert_eq!(
            cell(left, pos, &grid, &metrics),
            (Point::new(3, Column(11)), Side::Right)
        );
    }

    #[test]
    fn drag_clamps_to_visible_grid() {
        let grid = TermSize::new(12, 5);
        let metrics = Metrics::default();
        let bounds = Bounds::new(
            point(px(20.), px(10.)),
            size(px(12. * metrics.cell_w), px(5. * metrics.cell_h)),
        );
        let (p, side) = cell(bounds, point(px(0.), px(9999.)), &grid, &metrics);
        assert_eq!((p, side), (Point::new(4, Column(0)), Side::Left));
        let (p, side) = cell(bounds, point(px(9999.), px(0.)), &grid, &metrics);
        assert_eq!((p, side), (Point::new(0, Column(11)), Side::Right));
    }

    #[test]
    fn sgr_coordinates_are_one_based_and_shift_selects_locally() {
        let mode = TermMode::MOUSE_DRAG | TermMode::SGR_MOUSE;
        let p = Point::new(4, Column(2));
        let mut m = Modifiers::default();
        assert!(reports_mouse(mode, m));
        assert_eq!(mouse_report(mode, p, 0, m, true).unwrap(), b"\x1b[<0;3;5m");
        m.control = true;
        assert_eq!(
            mouse_report(mode, p, 32, m, false).unwrap(),
            b"\x1b[<48;3;5M"
        );
        m.shift = true;
        assert!(!reports_mouse(mode, m));
        assert!(!reports_mouse(TermMode::MOUSE_REPORT_CLICK, m));
        assert_eq!(Press::new(MouseButton::Left, false), Some(Press::Selection));
        assert_eq!(Press::new(MouseButton::Middle, false), None);
    }

    #[test]
    fn tracks_the_initiating_button_across_drag_and_release() {
        let mode = TermMode::MOUSE_DRAG | TermMode::SGR_MOUSE;
        let p = Point::new(0, Column(1));
        let report =
            |code, release| mouse_report(mode, p, code, Modifiers::default(), release).unwrap();
        for (button, n) in [(MouseButton::Left, 0), (MouseButton::Middle, 1)] {
            let press = Press::new(button, true).unwrap();
            assert!(press.matches(button));
            assert_eq!(press.matches(MouseButton::Left), n == 0);
            let Press::Report(code) = press else {
                panic!("missing report")
            };
            assert_eq!(report(code, false), format!("\x1b[<{n};2;1M").as_bytes());
            assert_eq!(
                report(32 + code, false),
                format!("\x1b[<{};2;1M", 32 + n).as_bytes()
            );
            assert_eq!(report(code, true), format!("\x1b[<{n};2;1m").as_bytes());
        }
        assert_eq!(report(64, false), b"\x1b[<64;2;1M");
    }

    #[test]
    fn legacy_coordinates_never_wrap_and_release_after_dragging_out() {
        let mode = TermMode::MOUSE_REPORT_CLICK;
        assert!(reports_mouse(mode, Modifiers::default()));
        let report = |mode, x, code, release| {
            mouse_report(
                mode,
                Point::new(0, Column(x)),
                code,
                Modifiers::default(),
                release,
            )
        };
        assert_eq!(report(mode, 0, 2, false).unwrap(), b"\x1b[M\x22!!");
        assert_eq!(report(mode, 222, 65, false).unwrap(), b"\x1b[Ma\xff!");
        assert_eq!(report(mode, 223, 2, false), None);
        assert_eq!(report(mode, 223, 2, true).unwrap(), b"\x1b[M#\xff!");
        assert_eq!(report(TermMode::empty(), 0, 0, true), None);
        let mode = mode | TermMode::UTF8_MOUSE;
        assert_eq!(report(mode, 95, 1, false).unwrap(), b"\x1b[M!\xc2\x80!");
        assert_eq!(report(mode, 2014, 34, false).unwrap(), b"\x1b[MB\xdf\xbf!");
        assert_eq!(report(mode, 2015, 34, false), None);
    }
}
