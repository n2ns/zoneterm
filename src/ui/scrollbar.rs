//! A vertical scrollbar beside content that is longer than its area.
use super::*;
use alacritty_terminal::grid::Dimensions;
use gpui::{
    App, DispatchPhase, ElementId, Entity, HitboxBehavior, ListState, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, ScrollHandle, UniformList,
    UniformListScrollHandle,
};
use std::{cell::Cell, rc::Rc, sync::Arc};

pub(crate) const WIDTH: f32 = 12.;
const THUMB: f32 = 6.;
const IDLE_THUMB: f32 = 4.;
/// Borders and rounding can leave this much to scroll although everything is in view.
const ROUNDING: Pixels = px(4.);

/// Where the mouse holds the thumb while dragging it, from the top of the thumb. Kept with the
/// content, because the scrollbar itself is built again for each frame.
pub(crate) type Grip = Rc<Cell<Option<Pixels>>>;

pub(super) enum Scroller {
    Area(ScrollHandle),
    List(Blocks),
    Terminal(Entity<Workspace>, usize),
}

/// The blocks of a document, whose heights are known only after they were in view.
#[derive(Clone)]
pub(crate) struct Blocks {
    pub(super) list: ListState,
    /// The width that `estimate` was used for.
    width: Rc<Cell<Pixels>>,
    /// Stands for the height of the other blocks.
    estimate: Pixels,
}

impl Blocks {
    pub(super) fn new(count: usize, estimate: Pixels) -> Self {
        Self {
            list: ListState::new(count, gpui::ListAlignment::Top, px(250.)),
            width: Default::default(),
            estimate,
        }
    }
}

impl Scroller {
    // The layout of a list forgets the heights when its width changes.
    fn estimate(&self) {
        if let Self::List(blocks) = self {
            let width = blocks.list.viewport_bounds().size.width;
            if blocks.width.replace(width) != width {
                let _ = blocks
                    .list
                    .clone()
                    .with_uniform_item_height(blocks.estimate);
            }
        }
    }

    fn hidden(&self, cx: &App) -> Pixels {
        match self {
            Self::Terminal(view, id) => {
                let app = view.read(cx);
                let history = app.tabs().get(*id).map_or(0, |t| t.view.frame.scroll().0);
                px(history as f32 * app.metrics().cell_h)
            }
            Self::Area(area) => area.max_offset().y,
            Self::List(blocks) => blocks.list.max_offset_for_scrollbar().y,
        }
    }

    fn offset(&self, cx: &App) -> Pixels {
        match self {
            Self::Terminal(view, id) => {
                let app = view.read(cx);
                let above = app.tabs().get(*id).map_or(0, |t| {
                    let (history, offset) = t.view.frame.scroll();
                    history - offset
                });
                px(above as f32 * app.metrics().cell_h)
            }
            Self::Area(area) => -area.offset().y,
            Self::List(blocks) => -blocks.list.scroll_px_offset_for_scrollbar().y,
        }
    }

    fn scroll_to(&self, y: Pixels, cx: &App) {
        let hidden = self.hidden(cx);
        let y = y.clamp(px(0.), hidden);
        match self {
            Self::Terminal(view, id) => {
                let app = view.read(cx);
                let lines = f32::from(hidden - y) / app.metrics().cell_h;
                if let Some(tab) = app.tabs().get(*id) {
                    tab.session.scroll_to(lines.round() as usize);
                }
            }
            Self::Area(area) => area.set_offset(point(area.offset().x, -y)),
            // Blocks that come into view can be higher than their estimate.
            Self::List(blocks) if y == hidden => blocks.list.scroll_to_end(),
            Self::List(blocks) => blocks.list.set_offset_from_scrollbar(point(px(0.), -y)),
        }
    }

    // A list measures its items as they come into view. Its length must not change under the thumb.
    fn hold(&self, held: bool) {
        match self {
            Self::List(blocks) if held => blocks.list.scrollbar_drag_started(),
            Self::List(blocks) => blocks.list.scrollbar_drag_ended(),
            Self::Area(_) | Self::Terminal(..) => {}
        }
    }
}

/// Fills its parent, the track. Build it after the content, whose layout it reads.
pub(super) fn scrollbar(ink: Ink, scroller: Scroller, grip: Grip) -> impl IntoElement {
    bar(ink, scroller, grip, |bounds| bounds).size_full()
}

/// Lets `area` scroll and shows a scrollbar at its right edge. The position lasts as long as the
/// area is shown.
pub(super) fn scrolled(ink: Ink, area: Stateful<Div>) -> Scrolled {
    Scrolled {
        ink,
        area,
        handle: None,
    }
}

#[derive(IntoElement)]
pub(crate) struct Scrolled {
    ink: Ink,
    area: Stateful<Div>,
    handle: Option<ScrollHandle>,
}

impl Scrolled {
    /// Keep the position in `handle`.
    pub(super) fn track(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}

fn part(id: ElementId) -> ElementId {
    ElementId::NamedChild(Arc::new(id), "scrollbar".into())
}

impl RenderOnce for Scrolled {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.area.interactivity().element_id.clone();
        let id = part(id.expect("a scrolling area has an ID"));
        let state = window.use_keyed_state(id, cx, |_, _| (ScrollHandle::new(), Grip::default()));
        let (own, grip) = state.read(cx).clone();
        let handle = self.handle.unwrap_or(own);
        // It moves with the content, so it finds its place through the area. Without a size and
        // a position of its own, it leaves the layout and the length of the content as they are.
        let bounds = handle.clone();
        let track = move |_| {
            let area = bounds.bounds();
            Bounds::new(
                point(area.right() - px(WIDTH), area.top()),
                gpui::size(px(WIDTH), area.size.height),
            )
        };
        self.area.overflow_y_scroll().track_scroll(&handle).child(
            bar(self.ink, Scroller::Area(handle), grip, track)
                .absolute()
                .size_0(),
        )
    }
}

/// Rows of one height that fill their parent, with a scrollbar like that of `scrolled`.
pub(super) fn rows(ink: Ink, id: &'static str, list: UniformList) -> Rows {
    Rows {
        ink,
        id,
        list,
        handle: None,
    }
}

#[derive(IntoElement)]
pub(super) struct Rows {
    ink: Ink,
    id: &'static str,
    list: UniformList,
    handle: Option<UniformListScrollHandle>,
}

impl Rows {
    /// Keep the position in `handle`.
    pub(super) fn track(mut self, handle: &UniformListScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }
}

impl RenderOnce for Rows {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(part(self.id.into()), cx, |_, _| {
            (UniformListScrollHandle::new(), Grip::default())
        });
        let (own, grip) = state.read(cx).clone();
        let handle = self.handle.unwrap_or(own);
        let area = handle.0.borrow().base_handle.clone();
        div()
            .relative()
            .size_full()
            .child(self.list.track_scroll(&handle).size_full())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(px(WIDTH))
                    .child(scrollbar(self.ink, Scroller::Area(area), grip)),
            )
    }
}

/// `track` finds the bounds of the track from those of this element.
fn bar(
    ink: Ink,
    scroller: Scroller,
    grip: Grip,
    track: impl FnOnce(Bounds<Pixels>) -> Bounds<Pixels> + 'static,
) -> gpui::Canvas<(Scroller, Bounds<Pixels>, Option<gpui::Hitbox>)> {
    canvas(
        move |bounds, window, cx| {
            scroller.estimate();
            let track = track(bounds);
            // A bar that does not show leaves the clicks to the content below it.
            let shown = match &scroller {
                Scroller::Area(_) => scroller.hidden(cx) >= ROUNDING,
                Scroller::List(_) => true,
                // Its painted frame is still the last one. While output arrives, that one is
                // enough once it had lines above the screen, so painting does not wait.
                Scroller::Terminal(view, id) => {
                    let tab = view.read(cx).tabs().get(*id);
                    tab.is_some_and(|tab| match tab.session.paint_grid(false) {
                        Some(term) => term.grid().history_size() > 0,
                        None => {
                            tab.view.frame.scroll().0 > 0
                                || tab.session.grid_lock().grid().history_size() > 0
                        }
                    })
                }
            };
            let behavior = HitboxBehavior::BlockMouseExceptScroll;
            let hitbox = shown.then(|| window.insert_hitbox(track, behavior));
            (scroller, track, hitbox)
        },
        move |_, (scroller, track, hitbox), window, cx| {
            let hidden = scroller.hidden(cx);
            if hidden < ROUNDING {
                grip.set(None);
                return;
            }
            let height = track.size.height;
            let length = (height * (height / (height + hidden)))
                .max(px(24.))
                .min(height);
            let room = (height - length).max(px(1.));
            let top = track.top() + room * (scroller.offset(cx) / hidden).clamp(0., 1.);
            let view = window.current_view();
            let hitbox = hitbox.map(|h| h.id);
            let held = grip.get().is_some();
            let (width, color) = match &scroller {
                Scroller::Terminal(tab, id) if !held => {
                    let hovered = hitbox.is_some_and(|h| h.is_hovered(window));
                    window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                        if phase == DispatchPhase::Capture
                            && hovered != hitbox.is_some_and(|h| h.is_hovered(window))
                        {
                            cx.notify(view);
                        }
                    });
                    if hovered {
                        (THUMB, ink.rgb(MUTED))
                    } else {
                        let background = tab.read(cx).terminal_palette(*id).background;
                        (IDLE_THUMB, rgb(ink.idle_thumb(background)))
                    }
                }
                _ if held => (THUMB, ink.rgb(MUTED)),
                _ => (THUMB, ink.rgb(MUTED).opacity(0.6)),
            };
            window.paint_quad(
                gpui::fill(
                    Bounds::new(
                        point(track.center().x - px(width / 2.), top),
                        gpui::size(px(width), length),
                    ),
                    color,
                )
                .corner_radii(px(width / 2.)),
            );
            let scroller = Rc::new(scroller);
            let drag = {
                let scroller = scroller.clone();
                move |y: Pixels, cx: &App| {
                    scroller.scroll_to(hidden * ((y - track.top()) / room), cx)
                }
            };
            window.on_mouse_event({
                let (scroller, grip, drag) = (scroller.clone(), grip.clone(), drag.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                        || !hitbox.is_some_and(|hitbox| hitbox.is_hovered(window))
                    {
                        return;
                    }
                    // A press beside the thumb brings its middle there.
                    let y = event.position.y;
                    let on_thumb = (top..top + length).contains(&y);
                    let held = if on_thumb { y - top } else { length / 2. };
                    scroller.hold(true);
                    grip.set(Some(held));
                    drag(y - held, cx);
                    cx.stop_propagation();
                    cx.notify(view);
                }
            });
            window.on_mouse_event({
                let (scroller, grip) = (scroller.clone(), grip.clone());
                move |event: &MouseMoveEvent, phase, _, cx| {
                    let Some(held) = grip.get().filter(|_| phase == DispatchPhase::Capture) else {
                        return;
                    };
                    if event.dragging() {
                        drag(event.position.y - held, cx);
                    } else {
                        scroller.hold(false);
                        grip.set(None);
                    }
                    cx.stop_propagation();
                    cx.notify(view);
                }
            });
            window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && grip.take().is_some() {
                    scroller.hold(false);
                    cx.notify(view);
                }
            });
        },
    )
}
