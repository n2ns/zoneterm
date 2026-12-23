use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::{Dimensions, Indexed};
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::selection::SelectionRange;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{RenderableCursor, TermDamage, point_to_viewport};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor};
use gpui::{
    App, Bounds, ContentMask, Pixels, ShapedLine, SharedString, StrikethroughStyle, TextAlign,
    TextRun, UnderlineStyle, Window, fill, outline, point, px, rgb, size,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use crate::colors::{Palette, cell_colors, resolve};
use crate::session::Session;
mod graphics;
mod ink;
mod redraw;
use graphics::Graphic;

pub struct Metrics {
    face: gpui::Font,
    shapes: RefCell<ShapeCache>,
    font_size: Pixels,
    monospace: bool,
    pub cell_w: f32,
    pub cell_h: f32,
    pub palette: &'static Palette,
}

impl Metrics {
    pub fn new(settings: &crate::settings::Settings, palette: &'static Palette, cx: &App) -> Self {
        use crate::settings::FontTarget::Terminal;
        let text = cx.text_system();
        let face = Terminal.font(settings);
        let size = settings.terminal_size as f32;
        let font_size = Terminal.preview_size(settings);
        let id = text.resolve_font(&face);
        let advance = |ch| text.advance(id, font_size, ch).ok().map(|v| v.width);
        let wide = advance('W');
        let monospace = wide.is_some() && wide == advance('i') && wide == advance('0');
        let cell_w = wide
            .map(f32::from)
            .unwrap_or(size * 0.6)
            .max(size * 0.5)
            .round();
        let height = text.ascent(id, font_size) - text.descent(id, font_size);
        let cell_h = cell_height(size, height.into(), settings.terminal_line_height);
        Self {
            face,
            shapes: RefCell::default(),
            font_size,
            monospace,
            cell_w,
            cell_h,
            palette,
        }
    }
}

fn cell_height(size: f32, measured: f32, percent: u32) -> f32 {
    let natural = (size * 21. / 16.).round().max(measured.ceil());
    (natural * percent as f32 / 100.).round()
}

#[test]
fn spacing_scales_the_grid_without_clipping_tall_glyphs() {
    assert_eq!(cell_height(16., 18., 100), 21.);
    assert_eq!(cell_height(16., 18., 105), 22.);
    assert_eq!(cell_height(18., 20., 105), 25.);
    assert_eq!(cell_height(18., 26.2, 100), 27.);
    assert_eq!(cell_height(18., 26.2, 120), 32.);
}

#[cfg(any(test, feature = "window-test"))]
impl Default for Metrics {
    fn default() -> Self {
        Self {
            face: gpui::font("Cascadia Mono"),
            shapes: RefCell::default(),
            font_size: px(15.36),
            monospace: true,
            cell_w: 9.,
            cell_h: 21.,
            palette: &crate::colors::DARK,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Style {
    fg: u32,
    bg: u32,
    flags: Flags,
    underline: Option<u32>,
}

// Keep only the GPUI glyph layout for plain text to avoid retaining a ShapedLine decoration
// array for every short span.
enum PaintLine {
    Plain(Arc<gpui::LineLayout>, gpui::Hsla, Outline),
    Graphic(Graphic, gpui::Hsla),
    /// Emoji or decorated text. The decorations follow the cells, not the glyph advances.
    Rich(Box<ShapedLine>, Outline, Style),
}

/// The left and right edges of a lone glyph's ink, which can lie outside its advance.
type Outline = Option<(Pixels, Pixels)>;

/// Keep a lone glyph's ink inside the cells it was assigned.
fn fit_ink(inset: Pixels, extent: Pixels, outline: Outline) -> Pixels {
    outline.map_or(inset, |(left, right)| inset.min(extent - right).max(-left))
}

fn has_emoji(line: &gpui::LineLayout) -> bool {
    line.runs
        .iter()
        .any(|run| run.glyphs.iter().any(|g| g.is_emoji))
}

impl PaintLine {
    fn new(style: Style, (line, outline): (ShapedLine, Outline)) -> Self {
        if style
            .flags
            .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
            || has_emoji(&line)
        {
            Self::Rich(Box::new(line), outline, style)
        } else {
            Self::Plain(Arc::clone(&line), rgb(style.fg).into(), outline)
        }
    }
}

type ShapedLines = HashMap<(Style, bool, SharedString), Rc<PaintLine>>;

// All panes in a window share this cache. Rebuild it with Metrics when the font or size changes.
#[derive(Default)]
struct ShapeCache {
    scale: f32,
    lines: ShapedLines,
    /// The full cache that `lines` replaced. Text still in use moves back from it.
    older: ShapedLines,
    contrast: ink::Cache,
}

impl ShapeCache {
    // A screen of Chinese holds over a thousand different characters, each its own entry.
    const LIMIT: usize = 4096;

    fn line(
        &mut self,
        style: Style,
        ascii: bool,
        text: SharedString,
        scale: f32,
        shape: impl FnOnce(SharedString) -> (ShapedLine, Outline),
    ) -> Rc<PaintLine> {
        let key = (style, ascii, text);
        if self.scale != scale {
            self.lines.clear();
            self.older.clear();
            self.scale = scale;
        }
        if self.lines.len() >= Self::LIMIT && !self.lines.contains_key(&key) {
            self.older = std::mem::take(&mut self.lines);
        }
        self.lines
            .entry(key)
            .or_insert_with_key(|key| {
                if let Some(line) = self.older.remove(key) {
                    return line;
                }
                if !ascii
                    && !style
                        .flags
                        .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
                    && let Some(graphic) = Graphic::parse(&key.2)
                {
                    return Rc::new(PaintLine::Graphic(graphic, rgb(style.fg).into()));
                }
                Rc::new(PaintLine::new(style, shape(key.2.clone())))
            })
            .clone()
    }
}

impl Style {
    fn underline_style(&self) -> Option<UnderlineStyle> {
        self.flags
            .intersects(Flags::ALL_UNDERLINES)
            .then(|| UnderlineStyle {
                thickness: px(1.),
                color: Some(rgb(self.underline.unwrap_or(self.fg)).into()),
                wavy: self.flags.contains(Flags::UNDERCURL),
            })
    }

    /// Draw the decorations over `width`, at the heights GPUI gives them.
    fn decorate(
        &self,
        base: gpui::Point<Pixels>,
        width: Pixels,
        cell_h: Pixels,
        line: &gpui::LineLayout,
        window: &mut Window,
    ) {
        let baseline = (cell_h - line.ascent - line.descent) / 2. + line.ascent;
        if let Some(style) = self.underline_style() {
            let y = gpui::underline_y_offset(cell_h, line.ascent, line.descent);
            window.paint_underline(base + point(px(0.), y), width, &style);
        }
        if self.flags.contains(Flags::STRIKEOUT) {
            let y = (line.ascent * 0.5 + baseline) * 0.5;
            let style = StrikethroughStyle {
                thickness: px(1.),
                color: Some(rgb(self.fg).into()),
            };
            window.paint_strikethrough(base + point(px(0.), y), width, &style);
        }
    }

    fn shape(
        &self,
        text: SharedString,
        metrics: &Metrics,
        span: Option<&Span>,
        window: &Window,
    ) -> (ShapedLine, Outline) {
        let mut face = metrics.face.clone();
        if self.flags.contains(Flags::BOLD) {
            face = face.bold();
        }
        if self.flags.contains(Flags::ITALIC) {
            face = face.italic();
        }
        let run = TextRun {
            len: text.len(),
            font: face,
            color: rgb(self.fg).into(),
            background_color: None,
            // Only IME text, which has no cells, takes its underline from the glyphs.
            underline: span.is_none().then(|| self.underline_style()).flatten(),
            strikethrough: None,
        };
        let ascii = span.is_some_and(|span| span.ascii);
        let shape = |text, size| {
            window.text_system().shape_line(
                text,
                size,
                std::slice::from_ref(&run),
                ascii.then_some(px(metrics.cell_w)),
            )
        };
        let line = shape(text.clone(), metrics.font_size);
        // Fit only individual clusters, leaving ASCII runs and IME composition intact.
        let Some(span) = span.filter(|s| !s.ascii) else {
            return (line, None);
        };
        // Symbol fallbacks can advance an em even when the terminal assigns one cell, with ink
        // that still fits it. Like VS Code, fit such glyphs by their ink.
        let available = px(metrics.cell_w * span.width as f32);
        let outline = glyph_ink(&line, &text, window);
        let width = outline.map_or(line.width, |(left, right)| right - left);
        if width > available {
            let line = shape(text.clone(), metrics.font_size * (available / width));
            let outline = glyph_ink(&line, &text, window);
            return (line, outline);
        }
        (line, outline)
    }
}

/// The ink of a cluster shaped to one glyph. Glyphs of larger clusters all carry the
/// cluster's first index, so their characters are unknown.
fn glyph_ink(line: &ShapedLine, text: &str, window: &Window) -> Outline {
    let [run] = line.runs.as_slice() else {
        return None;
    };
    let mut glyphs = run.glyphs.iter();
    let (Some(glyph), None) = (glyphs.next(), glyphs.next()) else {
        return None;
    };
    let ch = text[glyph.index..].chars().next()?;
    let bounds = window
        .text_system()
        .typographic_bounds(run.font_id, line.font_size, ch)
        .ok()?;
    let left = glyph.position.x + bounds.origin.x;
    Some((left, left + bounds.size.width))
}

#[cfg_attr(any(test, feature = "window-test"), derive(Clone))]
struct Span {
    column: usize,
    width: usize,
    ascii: bool,
    ink: ink::Ink,
    style: Style,
    text: String,
}

#[derive(Default)]
pub struct FrameCache {
    redraw: redraw::ResizeRedraw,
    ansi: Option<ink::Ansi>,
    view: Option<Snapshot>,
    rows: Vec<Vec<PaintSpan>>,
    dirty: Vec<usize>,
    cells: Vec<Vec<Cell>>,
    scratch: String,
    deferred: bool,
    /// Find hits checked against this frame: rows count after `.0` dropped rows.
    hits: (u64, Vec<(alacritty_terminal::term::search::Match, bool)>),
}

#[derive(Clone)]
struct PaintSpan {
    column: usize,
    width: usize,
    ascii: bool,
    bg: u32,
    line: Option<Rc<PaintLine>>,
}

impl PaintSpan {
    fn paint_plain(
        &self,
        base: gpui::Point<Pixels>,
        color: gpui::Hsla,
        metrics: &Metrics,
        window: &mut Window,
    ) {
        let cell_h = px(metrics.cell_h);
        let cell_w = metrics.cell_w;
        let extent = px(cell_w * self.width as f32);
        let line = match self.line.as_deref() {
            Some(PaintLine::Graphic(graphic, _)) => {
                graphic.draw(
                    Bounds::new(base, size(extent, cell_h)),
                    window.scale_factor(),
                    |rect| {
                        window.paint_quad(fill(rect, color));
                    },
                );
                return;
            }
            Some(PaintLine::Plain(line, _, outline)) => (line, *outline),
            _ => return,
        };
        let (line, outline) = line;
        self.paint_glyphs(base, line, outline, color, metrics, window);
    }

    fn paint_glyphs(
        &self,
        base: gpui::Point<Pixels>,
        line: &gpui::LineLayout,
        outline: Outline,
        color: gpui::Hsla,
        metrics: &Metrics,
        window: &mut Window,
    ) {
        let cell_h = px(metrics.cell_h);
        let cell_w = metrics.cell_w;
        let inset = self.inset(line, outline, cell_w);
        let y = base.y + ((cell_h - line.ascent - line.descent) / 2. + line.ascent);
        for run in &line.runs {
            for glyph in &run.glyphs {
                // GPUI tolerates up to one pixel of drift in forced-width
                // layouts. ASCII byte indices are exact grid offsets.
                let mut offset = glyph.position;
                if self.ascii {
                    offset.x = px(glyph.index as f32 * cell_w);
                }
                let _ = window.paint_glyph(
                    point(base.x + inset, y) + offset,
                    run.font_id,
                    glyph.id,
                    line.font_size,
                    color,
                );
            }
        }
    }

    /// Where a plain line's origin is painted relative to its first cell.
    fn inset(&self, line: &gpui::LineLayout, outline: Outline, cell_w: f32) -> Pixels {
        if self.ascii {
            px(0.)
        } else {
            let extent = px(cell_w * self.width as f32);
            fit_ink((extent - line.width).max(px(0.)) / 2., extent, outline)
        }
    }

    fn plain_color(&self) -> Option<gpui::Hsla> {
        match self.line.as_deref()? {
            PaintLine::Plain(_, fg, _) | PaintLine::Graphic(_, fg) => Some(*fg),
            PaintLine::Rich(..) => None,
        }
    }
}

struct Snapshot {
    alternate: bool,
    cursor: RenderableCursor,
    position: Option<Point<usize>>,
    wide: bool,
    colors: Colors,
    background: u32,
    cursor_color: u32,
    selection: Option<SelectionRange>,
    history: usize,
    dropped: u64,
    offset: usize,
    columns: usize,
    lines: usize,
    face: gpui::Font,
    font_size: Pixels,
    scale: f32,
    palette: &'static Palette,
    active: bool,
    composing: bool,
}

impl Snapshot {
    fn compatible(&self, other: &Self) -> bool {
        self.columns == other.columns
            && self.lines == other.lines
            && self.offset == other.offset
            && self.selection == other.selection
            && std::ptr::eq(self.palette, other.palette)
            && self.scale == other.scale
            && self.font_size == other.font_size
            && self.face == other.face
    }
}

impl FrameCache {
    /// The lines above the screen, and how many of them the view is scrolled back.
    pub(crate) fn scroll(&self) -> (usize, usize) {
        self.view.as_ref().map_or((0, 0), |v| (v.history, v.offset))
    }

    pub(crate) fn highlight_matches(
        &self,
        bounds: Bounds<Pixels>,
        metrics: &Metrics,
        window: &mut Window,
    ) {
        // A deferred frame reuses cells and hits captured together, so its hits still apply.
        if self.redraw.holding() {
            return;
        }
        let Some(view) = &self.view else { return };
        // Hits count rows after `base`; this frame counts them after `view.dropped`.
        let (base, hits) = &self.hits;
        let shift = (view.dropped as i64 - *base as i64) as i32;
        let first = (view.history - view.offset) as i32 + shift;
        let last = first + view.lines as i32 - 1;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for (hit, selected) in hits {
                let (a, b) = (hit.start(), hit.end());
                if b.line.0 < first || a.line.0 > last {
                    continue;
                }
                let color = if *selected { 0xff992399 } else { 0xf6d86158 };
                for y in a.line.0.max(first)..=b.line.0.min(last) {
                    let x = if y == a.line.0 { a.column.0 } else { 0 };
                    let end = if y == b.line.0 {
                        b.column.0 + 1
                    } else {
                        view.columns
                    };
                    let origin = bounds.origin
                        + point(
                            px(x as f32 * metrics.cell_w),
                            px((y - first) as f32 * metrics.cell_h),
                        );
                    let extent = size(
                        px(end.saturating_sub(x) as f32 * metrics.cell_w),
                        px(metrics.cell_h),
                    );
                    window.paint_quad(fill(Bounds::new(origin, extent), gpui::rgba(color)));
                }
            }
        });
    }

    // Use the frame under the pointer. The PTY may have advanced since the last paint.
    // Links stay available when a program reports the mouse: Ctrl+click opens them.
    pub(crate) fn link_cells(&self) -> Option<(&[Vec<Cell>], usize)> {
        let view = self.view.as_ref()?;
        (!self.redraw.holding()).then_some((&self.cells, view.columns))
    }

    #[cfg(any(test, feature = "window-test"))]
    pub(crate) fn painted_char(&self, row: usize, column: usize) -> Option<char> {
        let view = self.view.as_ref()?;
        if column >= view.columns || row >= view.lines {
            return None;
        }
        Some(self.cells[row].get(column).map_or(' ', |cell| cell.c))
    }

    /// The glyph layout at a cell, and where its origin is painted relative to the cell.
    #[cfg(any(test, feature = "window-test"))]
    pub(crate) fn painted_glyphs(
        &self,
        row: usize,
        column: usize,
        cell_w: f32,
    ) -> Option<(Pixels, Arc<gpui::LineLayout>)> {
        let span = self
            .rows
            .get(row)?
            .iter()
            .find(|span| span.column == column)?;
        let (line, outline): (&Arc<gpui::LineLayout>, _) = match span.line.as_deref()? {
            PaintLine::Plain(line, _, outline) => (line, outline),
            PaintLine::Rich(line, outline, _) if !has_emoji(line) => (line, outline),
            _ => return None,
        };
        Some((span.inset(line, *outline, cell_w), Arc::clone(line)))
    }

    #[cfg(any(test, feature = "window-test"))]
    pub(crate) fn painted_font_size(&self, row: usize, column: usize) -> Option<Pixels> {
        let span = self
            .rows
            .get(row)?
            .iter()
            .find(|span| span.column == column)?;
        match span.line.as_deref()? {
            PaintLine::Plain(line, ..) => Some(line.font_size),
            PaintLine::Rich(line, ..) => Some(line.font_size),
            PaintLine::Graphic(..) => None,
        }
    }

    // damage() covers both cursor rows, scrolling and palette changes.
    // Check selection and font changes separately.
    fn capture<T: EventListener>(
        &mut self,
        term: &mut Term<T>,
        metrics: &Metrics,
        palette: &'static Palette,
        scale: f32,
        active: bool,
        composing: bool,
    ) {
        self.dirty.clear();
        let full = match term.damage() {
            TermDamage::Full => true,
            TermDamage::Partial(lines) => {
                self.dirty.extend(lines.map(|damage| damage.line));
                false
            }
        };
        term.reset_damage();
        let view = term.renderable_content();
        let mut cursor = view.cursor;
        let position = point_to_viewport(view.display_offset, cursor.point)
            .filter(|point| point.line < term.screen_lines());
        if position.is_none() || (active && composing) {
            cursor.shape = CursorShape::Hidden;
        } else if !active && cursor.shape != CursorShape::Hidden {
            cursor.shape = CursorShape::HollowBlock;
        }
        let mut snapshot = Snapshot {
            alternate: term
                .mode()
                .contains(alacritty_terminal::term::TermMode::ALT_SCREEN),
            cursor,
            position,
            wide: term.grid()[cursor.point].flags.contains(Flags::WIDE_CHAR),
            colors: *view.colors,
            background: resolve(Color::Named(NamedColor::Background), view.colors, palette),
            cursor_color: resolve(Color::Named(NamedColor::Cursor), view.colors, palette),
            selection: view.selection,
            history: term.history_size(),
            dropped: term.grid().dropped(),
            offset: view.display_offset,
            columns: term.columns(),
            lines: term.screen_lines(),
            face: metrics.face.clone(),
            font_size: metrics.font_size,
            scale,
            palette,
            active,
            composing,
        };
        let was_held = self.redraw.holding();
        if self.hold_resize_redraw(term, &mut snapshot) {
            self.ansi = None;
            self.view = Some(snapshot);
            return;
        }
        // The erase may already have consumed damage for rows the new output leaves blank.
        let colors_changed = was_held
            || self.view.as_ref().is_none_or(|old| {
                !std::ptr::eq(old.palette, snapshot.palette)
                    || (full
                        && (0..alacritty_terminal::term::color::COUNT)
                            .any(|i| old.colors[i] != snapshot.colors[i]))
            });
        if colors_changed {
            self.ansi = None;
        }
        let rebuild = colors_changed
            || self
                .view
                .as_ref()
                .is_none_or(|old| !snapshot.compatible(old));
        if rebuild || full {
            self.dirty.clear();
            self.dirty.extend(0..snapshot.lines);
        }
        // Trim only default trailing spaces. Keep backgrounds, wrap flags and combining marks.
        let blank = Cell::default();
        let source = |row: usize| {
            let cells = &term.grid()[Line(row as i32 - snapshot.offset as i32)][..];
            let end = cells
                .iter()
                .rposition(|cell| cell != &blank)
                .map_or(0, |i| i + 1);
            &cells[..end]
        };
        if let Some(old) = self.view.as_ref().filter(|_| !rebuild) {
            let cursor_changed = old.cursor != cursor || old.cursor_color != snapshot.cursor_color;
            let cursors = [old.position, position].map(|pos| pos.map(|p| p.line));
            if cursor_changed && !full {
                for row in cursors.into_iter().flatten() {
                    if !self.dirty.contains(&row) {
                        self.dirty.push(row);
                    }
                }
            }
            // Alacritty marks the cursor row every frame, and TUIs often redraw identical rows.
            self.dirty.retain(|&row| {
                let cached = &mut self.cells[row];
                let cells = source(row);
                if cached.as_slice() == cells {
                    return cursor_changed && cursors.contains(&Some(row));
                }
                cells.clone_into(cached);
                true
            });
        } else {
            self.cells.resize_with(snapshot.lines, Vec::new);
            for (row, cached) in self.cells.iter_mut().enumerate() {
                source(row).clone_into(cached);
            }
        }
        self.view = Some(snapshot);
    }

    // Lay out dirty rows outside the lock and reuse glyphs for unchanged rows.
    // GPUI still paints the entire viewport each frame.
    fn layout(&mut self, metrics: &Metrics, window: &Window) {
        if self.dirty.is_empty() {
            return;
        }
        let view = self.view.as_ref().unwrap();
        let ansi = self.ansi.get_or_insert_with(|| ink::Ansi::new(view));
        self.rows.resize_with(view.lines, Vec::new);
        let mut shapes = metrics.shapes.borrow_mut();
        let mut recent = [usize::MAX; 16];
        for &row in &self.dirty {
            let previous = matching_row(&mut recent, row, &self.cells, view);
            let cells = &mut self.cells[row];
            let (before, current) = self.rows.split_at_mut(row);
            let rendered = &mut current[0];
            rendered.clear();
            trim_row(cells, view.columns);
            trim_row(rendered, view.columns);
            if let Some(previous) = previous {
                rendered.extend_from_slice(&before[previous]);
                continue;
            }
            row_spans(&mut self.scratch, row, cells, view, metrics, |span| {
                let text = if span
                    .style
                    .flags
                    .intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
                {
                    span.text.as_str()
                } else {
                    span.text.trim_end_matches(' ')
                };
                let line = (!text.is_empty()).then(|| {
                    let style = shapes.contrast.paint_style(span, ansi);
                    let shape = |text| style.shape(text, metrics, Some(span), window);
                    if text.len() > 256 {
                        Rc::new(PaintLine::new(style, shape(text.into())))
                    } else {
                        shapes.line(style, span.ascii, text.into(), view.scale, shape)
                    }
                });
                rendered.push(PaintSpan {
                    column: span.column,
                    width: span.width,
                    ascii: span.ascii,
                    bg: span.style.bg,
                    line,
                });
            });
        }
    }
}

// Reuse rows laid out in this frame only. The first character and length identify candidates.
// Colors, flags and combining marks must also match.
fn matching_row(
    recent: &mut [usize; 16],
    row: usize,
    cells: &[Vec<Cell>],
    view: &Snapshot,
) -> Option<usize> {
    if view.selection.is_some() || view.position.is_some_and(|pos| pos.line == row) {
        return None;
    }
    let line = &cells[row];
    let slot = (line.first()?.c as usize ^ line.len()) % recent.len();
    let previous = std::mem::replace(&mut recent[slot], row);
    (previous < row && cells[previous] == *line).then_some(previous)
}

// Shrink oversized buffers only after a large width reduction. Keep room for a full row.
fn trim_row<T>(row: &mut Vec<T>, columns: usize) {
    if row.capacity() > columns.max(32) * 4 {
        row.shrink_to(columns);
    }
}

fn row_spans(
    scratch: &mut String,
    row: usize,
    cells: &[Cell],
    view: &Snapshot,
    metrics: &Metrics,
    mut emit: impl FnMut(&Span),
) {
    let Snapshot {
        cursor,
        background,
        cursor_color,
        ..
    } = *view;
    let line = Line(row as i32 - view.offset as i32);
    let mut blanks = 0;
    let mut pending: Option<Span> = None;
    let blank = Cell::default();
    // The cursor and selection can extend into trimmed whitespace.
    let end = if view.selection.is_some() {
        view.columns
    } else if cursor.point.line == line {
        cells.len().max(cursor.point.column.0 + 1)
    } else {
        cells.len()
    };
    for (column, cell) in cells
        .iter()
        .chain(std::iter::repeat(&blank))
        .take(end)
        .enumerate()
    {
        let indexed = Indexed {
            cell,
            point: Point::new(line, Column(column)),
        };
        if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        // Skip color lookup and text allocation for blanks. Restore gaps only when joining
        // adjacent monospace runs.
        if cell.c == ' '
            && cell.flags.is_empty()
            && cell.bg == Color::Named(NamedColor::Background)
            && cell.zerowidth().is_none()
            && view.selection.is_none()
            && indexed.point != cursor.point
        {
            blanks += 1;
            continue;
        }
        let gap = std::mem::take(&mut blanks);
        let overlay = if indexed.point == cursor.point && cursor.shape == CursorShape::Block {
            Some((background, cursor_color))
        } else if view
            .selection
            .is_some_and(|s| s.contains_cell(&indexed, cursor.point, cursor.shape))
        {
            Some(view.palette.selection)
        } else {
            None
        };
        let (fg, bg) = overlay.unwrap_or_else(|| cell_colors(cell, &view.colors, view.palette));
        let hidden = cell
            .flags
            .intersects(Flags::HIDDEN | Flags::LEADING_WIDE_CHAR_SPACER);
        let ink = if overlay.is_some() || hidden {
            ink::Ink::Original
        } else {
            ink::Ink::for_cell(cell)
        };
        let flags = if hidden {
            Flags::empty()
        } else {
            cell.flags & (Flags::BOLD | Flags::ITALIC | Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
        };
        let style = Style {
            fg,
            bg,
            flags,
            underline: cell
                .underline_color()
                .map(|c| resolve(c, &view.colors, view.palette)),
        };
        let ch = if hidden || cell.c.is_control() {
            ' '
        } else {
            cell.c
        };
        let width = if cell.flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        let marks = if hidden {
            &[][..]
        } else {
            cell.zerowidth().unwrap_or_default()
        };

        // Position proportional text, non-ASCII characters and combining marks by cell
        // to keep later columns aligned.
        let ascii = metrics.monospace && ch.is_ascii() && marks.is_empty() && width == 1;
        if ascii
            && let Some(last) = &mut pending
            && last.column + last.width + gap == column
            && last.style == style
            && last.ink == ink
            && last.ascii
            && (gap == 0
                || (bg == background
                    && !flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)))
        {
            last.text.extend(std::iter::repeat_n(' ', gap));
            last.text.push(ch);
            last.width += gap + 1;
            continue;
        }
        if ch == ' '
            && marks.is_empty()
            && bg == background
            && !flags.intersects(Flags::ALL_UNDERLINES | Flags::STRIKEOUT)
        {
            continue;
        }
        // Build one styled span at a time, reusing a single string across dirty rows.
        let mut text = if let Some(last) = pending.take() {
            emit(&last);
            last.text
        } else {
            std::mem::take(scratch)
        };
        text.clear();
        text.push(ch);
        text.extend(marks);
        pending = Some(Span {
            column,
            width,
            ascii,
            ink,
            style,
            text,
        });
    }
    if let Some(last) = pending {
        emit(&last);
        *scratch = last.text;
    }
}

fn ime_caret_x(bounds: Bounds<Pixels>, x: Pixels) -> Pixels {
    x.min(bounds.right() - px(1.)).max(bounds.left())
}

pub fn paint(
    (session, frame, find): (
        &Session,
        &mut FrameCache,
        Option<(crate::session::find::Hits<'_>, usize)>,
    ),
    bounds: Bounds<Pixels>,
    (marked, marked_caret): (&str, usize),
    focused: bool,
    (metrics, palette): (&Metrics, &'static Palette),
    window: &mut Window,
    cx: &mut App,
) -> Bounds<Pixels> {
    let active = focused && window.is_window_active();
    // While the PTY parses output, reuse the painted frame once. Queue fairly on the next
    // frame so continuous output cannot starve rendering.
    let can_reuse = || {
        frame.view.as_ref().is_some_and(|view| {
            view.active == active
                && view.composing == !marked.is_empty()
                && std::ptr::eq(view.palette, palette)
                && view.scale == window.scale_factor()
                && view.face == metrics.face
                && view.font_size == metrics.font_size
                && view.columns == (f32::from(bounds.size.width) / metrics.cell_w) as usize
                && view.lines == (f32::from(bounds.size.height) / metrics.cell_h) as usize
        })
    };
    let guard = session.paint_grid(frame.deferred).or_else(|| {
        if can_reuse() {
            None
        } else {
            session.paint_grid(true)
        }
    });
    if let Some(mut term) = guard {
        frame.redraw.restoring = session.restore_viewport(&mut term);
        frame.capture(
            &mut term,
            metrics,
            palette,
            window.scale_factor(),
            active,
            !marked.is_empty(),
        );
        // Check hits in the same lock as the frame, so both show one grid state.
        frame.hits = find
            .map(|(hits, selected)| {
                let visible = session.visible_in(&term, hits).into_iter();
                let drawn = visible.map(|i| (hits.matches[i].clone(), i == selected));
                (hits.base, drawn.collect())
            })
            .unwrap_or_default();
        drop(term);
        frame.layout(metrics, window);
        if frame.redraw.holding() {
            window.request_animation_frame();
        }
        frame.deferred = false;
    } else {
        frame.deferred = true;
        window.request_animation_frame();
    }

    let view = frame.view.as_ref().unwrap();
    let marked = if active && view.position.is_some() {
        marked
    } else {
        ""
    };
    let position = view.position.unwrap_or_default();
    let background = view.background;
    let cell_w = metrics.cell_w;
    let cell_h = px(metrics.cell_h);
    let origin = |col, row| bounds.origin + point(px(col as f32 * cell_w), cell_h * row as f32);
    let cursor_width = if view.wide { cell_w * 2. } else { cell_w };
    let mut caret = Bounds::new(
        origin(position.column.0, position.line),
        size(px(cursor_width), cell_h),
    );
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        window.paint_quad(fill(bounds, rgb(background)));
        for (row, spans) in frame.rows.iter().enumerate() {
            for span in spans {
                if span.bg != background {
                    let rect = Bounds::new(
                        origin(span.column, row),
                        size(px(span.width as f32 * cell_w), cell_h),
                    );
                    window.paint_quad(fill(rect, rgb(span.bg)));
                }
            }
        }
        for (row, spans) in frame.rows.iter().enumerate() {
            // Adjacent glyphs of the same color share a layer. Preserve paint order across
            // color changes, decorations and emoji.
            for group in spans.chunk_by(|a, b| a.plain_color() == b.plain_color()) {
                if let Some(color) = group[0].plain_color() {
                    window.paint_layer(|window| {
                        for span in group {
                            span.paint_plain(origin(span.column, row), color, metrics, window);
                        }
                    });
                } else {
                    for span in group {
                        if let Some(PaintLine::Rich(line, outline, style)) = span.line.as_deref() {
                            let base = origin(span.column, row);
                            let extent = px(span.width as f32 * cell_w);
                            if has_emoji(line) {
                                let inset = fit_ink(px(0.), extent, *outline);
                                let _ = line.paint(
                                    base + point(inset, px(0.)),
                                    cell_h,
                                    TextAlign::Left,
                                    None,
                                    window,
                                    cx,
                                );
                            } else {
                                let color = rgb(style.fg).into();
                                span.paint_glyphs(base, line, *outline, color, metrics, window);
                            }
                            style.decorate(base, extent, cell_h, line, window);
                        }
                    }
                }
            }
        }
        if !marked.is_empty() {
            let (fg, bg) = view.palette.selection;
            let style = Style {
                fg,
                bg,
                flags: Flags::UNDERLINE,
                underline: None,
            };
            let (line, _) = style.shape(
                marked.replace(['\r', '\n'], " ").into(),
                metrics,
                None,
                window,
            );
            caret.origin.x = caret
                .origin
                .x
                .min(bounds.right() - line.width())
                .max(bounds.left());
            let rect = Bounds::new(caret.origin, size(line.width(), cell_h));
            window.paint_quad(fill(rect, rgb(style.bg)));
            let _ = line.paint(caret.origin, cell_h, TextAlign::Left, None, window, cx);
            // Anchor candidates under the start of the preedit, independently of
            // the insertion bar that moves as the user types.
            let bar_x = ime_caret_x(bounds, rect.left() + line.x_for_index(marked_caret));
            window.paint_quad(fill(
                Bounds::new(point(bar_x, caret.top()), size(px(1.), cell_h)),
                rgb(style.fg),
            ));
        }
        let ink = rgb(view.cursor_color);
        match view.cursor.shape {
            CursorShape::Beam => {
                window.paint_quad(fill(Bounds::new(caret.origin, size(px(2.), cell_h)), ink))
            }
            CursorShape::Underline => window.paint_quad(fill(
                Bounds::new(
                    point(caret.left(), caret.bottom() - px(2.)),
                    size(caret.size.width, px(2.)),
                ),
                ink,
            )),
            CursorShape::HollowBlock => window.paint_quad(outline(caret, ink, Default::default())),
            CursorShape::Hidden | CursorShape::Block => {}
        }
    });
    caret
}

#[cfg(test)]
mod font_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colors::contrast::{Role, readable};
    use crate::colors::{BACKGROUND, FOREGROUND};
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::{Config, Term, test::TermSize};
    use alacritty_terminal::vte::ansi::Processor;

    #[test]
    fn pane_palettes_invalidate_only_their_own_frame_with_shared_metrics() {
        let metrics = Metrics::default();
        let size = TermSize::new(12, 6);
        let mut left = Term::new(Config::default(), &size, VoidListener);
        let mut right = Term::new(Config::default(), &size, VoidListener);
        let mut first = FrameCache::default();
        let mut second = FrameCache::default();
        let custom = crate::colors::Scheme::OneDark.palette(false);
        first.capture(&mut left, &metrics, metrics.palette, 1., true, false);
        second.capture(&mut right, &metrics, metrics.palette, 1., false, false);

        first.capture(&mut left, &metrics, custom, 1., true, false);
        assert_eq!(first.dirty.len(), 6);
        let view = first.view.as_ref().unwrap();
        assert_eq!(view.background, 0x282c34);
        assert_eq!(view.cursor_color, 0x61afef);
        second.capture(&mut right, &metrics, metrics.palette, 1., false, false);
        assert!(second.dirty.is_empty());
        assert_eq!(second.view.as_ref().unwrap().background, BACKGROUND);

        first.capture(&mut left, &metrics, custom, 1., true, false);
        assert!(first.dirty.is_empty());
        first.capture(&mut left, &metrics, metrics.palette, 1., true, false);
        assert_eq!(first.dirty.len(), 6);
        assert_eq!(first.view.as_ref().unwrap().background, BACKGROUND);
    }

    #[test]
    fn damage_rebuilds_only_changed_rows_and_invalidates_global_state() {
        use alacritty_terminal::grid::Scroll;
        use alacritty_terminal::index::Side;
        use alacritty_terminal::selection::{Selection, SelectionType};
        let mut term = Term::new(Config::default(), &TermSize::new(12, 6), VoidListener);
        let mut parser: Processor = Processor::new();
        let mut frame = FrameCache::default();
        let mut metrics = Metrics::default();
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty.len(), 6);
        parser.advance(&mut term, b"hello");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty, [0]);
        parser.advance(&mut term, b"\x1b[4;1Hxyz");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty, [0, 3]);
        assert_eq!(frame.cells[3][0].c, 'x');
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert!(frame.dirty.is_empty());
        frame.capture(&mut term, &metrics, metrics.palette, 1., false, false);
        assert_eq!(frame.dirty, [3]);
        assert!(frame.view.as_ref().unwrap().cursor.shape == CursorShape::HollowBlock);
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, true);
        assert_eq!(frame.dirty, [3]);
        assert!(frame.view.as_ref().unwrap().cursor.shape == CursorShape::Hidden);
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        metrics.font_size = px(20.);
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty.len(), 6);
        let mut sel = Selection::new(
            SelectionType::Simple,
            Point::new(Line(0), Column(0)),
            Side::Left,
        );
        sel.update(Point::new(Line(2), Column(2)), Side::Right);
        term.selection = Some(sel);
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty.len(), 6);
        term.selection = None;
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty.len(), 6);
        parser.advance(&mut term, b"\x1b]4;1;rgb:00/ff/00\x07");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty.len(), 6);
        parser.advance(&mut term, b"\r\n\r\n\r\n\r\n");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert!(frame.dirty.contains(&0));
        assert!(frame.dirty.contains(&1));
        term.scroll_display(Scroll::Top);
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.dirty.len(), 6);
        assert_eq!(frame.cells[0][0].c, 'h');
        term.resize(TermSize::new(20, 4));
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.cells.len(), 4);
        assert_eq!(frame.painted_char(3, 19), Some(' '));
        assert_eq!(frame.painted_char(3, 20), None);
    }

    fn first_row(term: &mut Term<VoidListener>, metrics: &Metrics) -> Vec<Span> {
        capture_first_row(&mut FrameCache::default(), term, metrics)
    }

    fn capture_first_row(
        frame: &mut FrameCache,
        term: &mut Term<VoidListener>,
        metrics: &Metrics,
    ) -> Vec<Span> {
        frame.capture(term, metrics, metrics.palette, 1., true, false);
        let mut spans = Vec::new();
        row_spans(
            &mut frame.scratch,
            0,
            &frame.cells[0],
            frame.view.as_ref().unwrap(),
            metrics,
            |span| spans.push(span.clone()),
        );
        spans
    }

    #[test]
    fn dim_and_normal_text_keep_distinct_contrast_even_with_identical_resolved_rgb() {
        let mut term = Term::new(Config::default(), &TermSize::new(40, 2), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(
            &mut term,
            b"\x1b[?25l\x1b[90mA\x1b[2mB\x1b[0;38;2;68;68;68mC\x1b[2;38;2;102;102;102mD",
        );
        let metrics = Metrics {
            palette: &crate::colors::VSCODE_DARK_PLUS,
            ..Metrics::default()
        };
        let mut frame = FrameCache::default();
        let runs = capture_first_row(&mut frame, &mut term, &metrics);
        assert_eq!(runs.len(), 4);
        assert_eq!(runs[1].style.fg, runs[2].style.fg);
        let ansi = ink::Ansi::new(frame.view.as_ref().unwrap());
        let mut cache = ink::Cache::default();
        let colors: Vec<_> = runs
            .iter()
            .map(|s| cache.paint_style(s, &ansi).fg)
            .collect();
        assert!(colors[0] > colors[1]);
        assert_eq!(colors[1], colors[3]);
        assert_eq!(colors[2], readable(0x444444, 0x1e1e1e, Role::Text));
        assert_eq!(colors[1], readable(0x444444, 0x1e1e1e, Role::Dim));
    }

    #[test]
    fn ansi_table_tracks_osc_overrides_and_pane_themes() {
        let mut term = Term::new(Config::default(), &TermSize::new(40, 2), VoidListener);
        let mut parser: Processor = Processor::new();
        let mut frame = FrameCache::default();
        let mut cache = ink::Cache::default();
        let mut metrics = Metrics {
            palette: crate::colors::Scheme::SolarizedLight.palette(true),
            ..Metrics::default()
        };
        for (input, palette) in [
            (
                &b"\x1b[?25l\x1b[31mR\x1b[32mG\x1b[38;5;11mY\x1b[0;7;41mI"[..],
                metrics.palette,
            ),
            (&b"\x1b]4;1;#eeeeee\x07"[..], metrics.palette),
            (&b"\x1b]11;#000022\x07"[..], metrics.palette),
            (&b"\x1b]104;1\x07\x1b]111\x07"[..], metrics.palette),
            (&b""[..], &crate::colors::DARK),
        ] {
            metrics.palette = palette;
            parser.advance(&mut term, input);
            let spans = capture_first_row(&mut frame, &mut term, &metrics);
            assert!(frame.ansi.is_none());
            let ansi = frame
                .ansi
                .insert(ink::Ansi::new(frame.view.as_ref().unwrap()));
            assert_eq!(spans.len(), 4);
            assert_eq!(spans[0].ink, ink::Ink::Ansi(1));
            assert_eq!(spans[1].ink, ink::Ink::Ansi(2));
            for span in &spans {
                let role = if span.text == "G" {
                    Role::Text
                } else {
                    Role::Alert
                };
                assert_eq!(
                    cache.paint_style(span, ansi).fg,
                    readable(span.style.fg, span.style.bg, role)
                );
            }
        }
    }

    #[test]
    fn contrast_is_applied_after_ansi_resolution_only_to_visible_text() {
        let mut term = Term::new(Config::default(), &TermSize::new(40, 2), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(
            &mut term,
            concat!(
                "\x1b[38;2;255;204;0;48;2;253;246;227mWarn中─█\u{e0b0}",
                "\x1b[7mI\x1b[0;2;38;2;96;96;96mDim\x1b[8mSecret\x1b[0mC\x1b[D"
            )
            .as_bytes(),
        );
        let mut cache = ink::Cache::default();
        let mut frame = FrameCache::default();
        let metrics = Metrics::default();
        let runs = capture_first_row(&mut frame, &mut term, &metrics);
        let ansi = ink::Ansi::new(frame.view.as_ref().unwrap());
        let mut paint = |span: &Span| cache.paint_style(span, &ansi);
        let run = |label: &str| runs.iter().find(|s| s.text == label).unwrap();
        for label in ["Warn", "中", "Dim", "I"] {
            let span = run(label);
            let style = paint(span);
            assert_eq!(style.bg, span.style.bg);
            assert_ne!(style.fg, span.style.fg);
            let role = if label == "Dim" {
                Role::Dim
            } else {
                Role::Text
            };
            assert_eq!(style.fg, readable(span.style.fg, span.style.bg, role));
        }
        assert_eq!(run("I").style.bg, 0xffcc00);
        assert_eq!(run("Warn").style.fg, 0xffcc00);
        assert!(runs.iter().all(|s| !s.text.contains("Secret")));
        assert_eq!(run("C").ink, ink::Ink::Original);
        for label in ["─", "█", "\u{e0b0}", "C"] {
            assert_eq!(paint(run(label)).fg, run(label).style.fg);
        }
        let mut span = run("Warn").clone();
        span.style.bg = 0;
        assert_eq!(paint(&span).fg, 0xffcc00);
        assert_ne!(paint(run("Warn")).fg, 0xffcc00);
    }

    #[test]
    fn sparse_rows_keep_cursor_selection_and_colored_blanks() {
        use alacritty_terminal::index::Side;
        use alacritty_terminal::selection::{Selection, SelectionType};
        let mut term = Term::new(Config::default(), &TermSize::new(128, 40), VoidListener);
        let metrics = Metrics::default();
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"A\x1b[41m \x1b[0m\x1b[1;100H");
        let mut frame = FrameCache::default();
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(frame.cells.iter().map(Vec::len).sum::<usize>(), 2);
        assert!(frame.cells[1..].iter().all(|row| row.capacity() == 0));
        assert_eq!(frame.painted_char(0, 99), Some(' '));
        let runs = first_row(&mut term, &metrics);
        assert_eq!(runs.last().unwrap().column, 99);
        assert_ne!(runs[1].style.bg, BACKGROUND);

        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(Line(0), Column(40)),
            Side::Left,
        );
        selection.update(Point::new(Line(0), Column(80)), Side::Right);
        term.selection = Some(selection);
        let runs = first_row(&mut term, &metrics);
        assert!(runs.iter().any(|run| run.column == 40
            && run.ink == ink::Ink::Original
            && run.width == 41
            && run.style.bg == metrics.palette.selection.1));
        term.selection = None;
        parser.advance(&mut term, b"\r\x1b[2K");
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert!(frame.cells[0].is_empty());
        assert_eq!(frame.painted_char(0, 0), Some(' '));
    }

    #[test]
    fn repeated_rows_reuse_only_identical_cells_without_cursor_or_selection() {
        use alacritty_terminal::index::Side;
        use alacritty_terminal::selection::{Selection, SelectionType};
        let mut term = Term::new(Config::default(), &TermSize::new(48, 8), VoidListener);
        let metrics = Metrics::default();
        let mut parser: Processor = Processor::new();
        parser.advance(
            &mut term,
            "中a\r\nX\r\n中a\r\n中a\u{301}\r\n\x1b[31m中a\u{301}\r\n中a\u{301}\r\n中a\u{301}\x1b[6;20H".as_bytes(),
        );
        let mut frame = FrameCache::default();
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        let matches = |frame: &FrameCache| {
            let mut recent = [usize::MAX; 16];
            let view = frame.view.as_ref().unwrap();
            (0..8)
                .map(|row| matching_row(&mut recent, row, &frame.cells, view))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            matches(&frame),
            [None, None, Some(0), None, None, None, Some(4), None]
        );
        let mut selection = Selection::new(
            SelectionType::Simple,
            Point::new(Line(0), Column(0)),
            Side::Left,
        );
        selection.update(Point::new(Line(0), Column(2)), Side::Right);
        term.selection = Some(selection);
        frame.capture(&mut term, &metrics, metrics.palette, 1., true, false);
        assert_eq!(matches(&frame), [None; 8]);
    }

    #[test]
    fn row_capacity_survives_normal_resize_but_releases_extreme_width() {
        let mut row = Vec::with_capacity(512);
        row.push('中');
        trim_row(&mut row, 160);
        assert_eq!(row.capacity(), 512);
        trim_row(&mut row, 36);
        assert!((36..512).contains(&row.capacity()));
        assert_eq!(row, ['中']);
    }

    #[test]
    fn ime_caret_stays_inside_right_edge() {
        let bounds = Bounds::new(point(px(15.), px(0.)), size(px(100.), px(25.)));
        assert_eq!(ime_caret_x(bounds, px(115.)), px(114.));
        assert_eq!(ime_caret_x(bounds, px(52.)), px(52.));
    }

    #[test]
    fn plain_text_keeps_layout_and_rich_text_keeps_decorations() {
        let style = Style {
            fg: FOREGROUND,
            bg: BACKGROUND,
            flags: Flags::BOLD,
            underline: None,
        };
        let line = ShapedLine::default();
        let original = Arc::clone(&line);
        let PaintLine::Plain(layout, ..) = PaintLine::new(style, (line, None)) else {
            panic!("unexpected decorated line");
        };
        assert!(Arc::ptr_eq(&original, &layout));
        for flags in [Flags::UNDERLINE, Flags::UNDERCURL, Flags::STRIKEOUT] {
            assert!(matches!(
                PaintLine::new(Style { flags, ..style }, (ShapedLine::default(), None)),
                PaintLine::Rich(..)
            ));
        }
        assert!(std::mem::size_of::<PaintLine>() < std::mem::size_of::<ShapedLine>());
    }

    #[test]
    fn layout_reuse_respects_appearance_and_stays_bounded() {
        let style = Style {
            fg: FOREGROUND,
            bg: BACKGROUND,
            flags: Flags::empty(),
            underline: None,
        };
        let mut cache = ShapeCache::default();
        let shape = |_: SharedString| (ShapedLine::default(), None);
        cache.line(style, true, "A".into(), 1., shape);
        cache.line(style, true, "A".into(), 1., |_| {
            panic!("expected cache hit")
        });
        cache.line(style, false, "A".into(), 1., shape);
        cache.line(Style { fg: 0, ..style }, true, "A".into(), 1., shape);
        assert_eq!(cache.lines.len(), 3);
        cache.line(style, true, "A".into(), 1.5, shape);
        assert_eq!(cache.lines.len(), 1);
        for n in 1..ShapeCache::LIMIT {
            cache.line(style, true, n.to_string().into(), 1.5, shape);
        }
        assert_eq!(cache.lines.len(), ShapeCache::LIMIT);
        cache.line(style, true, "A".into(), 1.5, |_| panic!("evicted on hit"));
        // Filling the cache keeps text still in use, and drops the rest one cache later.
        for n in 0..ShapeCache::LIMIT * 3 {
            cache.line(style, true, format!("new {n}").into(), 1.5, shape);
            cache.line(style, true, "A".into(), 1.5, |_| panic!("evicted in use"));
            assert!(cache.lines.len() <= ShapeCache::LIMIT);
        }
        let mut dropped = false;
        cache.line(style, true, "1".into(), 1.5, |text| {
            dropped = true;
            shape(text)
        });
        assert!(dropped);
    }

    #[test]
    fn skips_padding_without_erasing_backgrounds_or_decorating_gaps() {
        let mut term = Term::new(Config::default(), &TermSize::new(24, 2), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(
            &mut term,
            b"\x1b[?25lA  B\x1b[41m \x1b[0;4mC\x1b[0m  \x1b[4mD\x1b[0m",
        );
        let runs = first_row(&mut term, &Metrics::default());
        let layout: Vec<_> = runs
            .iter()
            .map(|s| (s.column, s.width, s.text.as_str()))
            .collect();
        assert_eq!(
            layout,
            [(0, 4, "A  B"), (4, 1, " "), (5, 1, "C"), (8, 1, "D")]
        );
        assert_ne!(runs[1].style.bg, BACKGROUND);
    }

    #[test]
    fn proportional_characters_keep_individual_columns() {
        let mut term = Term::new(Config::default(), &TermSize::new(8, 2), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, b"\x1b[?25lii W");
        let metrics = Metrics {
            monospace: false,
            ..Metrics::default()
        };
        let runs = first_row(&mut term, &metrics);
        assert_eq!(runs.iter().map(|s| s.column).collect::<Vec<_>>(), [0, 1, 3]);
    }

    #[test]
    fn ascii_runs_keep_grid_positions_around_wide_and_combining_text() {
        let mut term = Term::new(Config::default(), &TermSize::new(8, 2), VoidListener);
        let mut parser: Processor = Processor::new();
        parser.advance(&mut term, "\x1b[?25lABC中e\u{301}XY".as_bytes());
        let runs = first_row(&mut term, &Metrics::default());
        let layout: Vec<_> = runs
            .iter()
            .map(|s| (s.column, s.width, s.text.as_str()))
            .collect();
        assert_eq!(
            layout,
            [
                (0, 3, "ABC"),
                (3, 2, "中"),
                (5, 1, "e\u{301}"),
                (6, 2, "XY")
            ]
        );
    }
}
