use super::*;
use crate::panes::Divider;
pub(super) use crate::panes::{Area, Arrangement};

impl Workspace {
    pub(super) fn pane_divider(
        &self,
        divider: Divider,
        area: Area,
        highlight: u32,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let Divider {
            id,
            horizontal,
            edge,
            bounds,
            ..
        } = divider;
        let dragging = match self.panes().layout().resizing() {
            Some((active, _)) if active != id => return None,
            active => active.is_some(),
        };
        // The pointer is window-relative, while the divider edge is local to its parent.
        let coord = move |p: gpui::Point<gpui::Pixels>| {
            if horizontal {
                f32::from(p.y) - area.top - bounds.top
            } else {
                f32::from(p.x) - area.left - bounds.left
            }
        };
        let resize = move |this: &mut Self, p, offset: f32| {
            this.drag_divider(divider, coord(p) - offset);
        };
        let finish = move |this: &mut Self,
                           e: &gpui::MouseUpEvent,
                           _: &mut Window,
                           cx: &mut Context<Self>| {
            if let Some((active, offset)) = this.panes().layout().resizing()
                && active == id
            {
                resize(this, e.position, offset);
                this.end_divider_drag();
                cx.stop_propagation();
                cx.notify();
            }
        };
        // During a drag only the hitbox grows to cover the terminal area.
        let (left, top, width, height) = if horizontal {
            (bounds.left, bounds.top + edge - 4., bounds.width, 8.)
        } else {
            (bounds.left + edge - 4., bounds.top, 8., bounds.height)
        };
        let (x, y) = if dragging { (left, top) } else { (0., 0.) };
        Some(
            div()
                .id(id.key())
                .group("pane-divider")
                .absolute()
                .occlude()
                .when(horizontal, |s| s.cursor_row_resize())
                .when(!horizontal, |s| s.cursor_col_resize())
                .when(!dragging, |s| {
                    s.left(px(left)).top(px(top)).w(px(width)).h(px(height))
                })
                .when(dragging, |s| s.inset_0())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                        this.start_divider_drag(id, coord(e.position) - edge);
                        cx.stop_propagation();
                        cx.notify();
                    }),
                )
                .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                    if let Some((active, offset)) = this.panes().layout().resizing()
                        && active == id
                    {
                        if e.dragging() {
                            resize(this, e.position, offset);
                        } else {
                            this.end_divider_drag();
                        }
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(finish))
                .on_mouse_up_out(MouseButton::Left, cx.listener(finish))
                .child(
                    div()
                        .absolute()
                        .when(horizontal, |s| {
                            s.left(px(x)).top(px(y + 3.)).w(px(width)).h(px(2.))
                        })
                        .when(!horizontal, |s| {
                            s.left(px(x + 3.)).top(px(y)).w(px(2.)).h(px(height))
                        })
                        // At rest the pane's own one-pixel border marks the split.
                        .bg(rgb(highlight))
                        .when(!dragging, |s| {
                            s.opacity(0.).group_hover("pane-divider", |s| s.opacity(1.))
                        }),
                ),
        )
    }
}
