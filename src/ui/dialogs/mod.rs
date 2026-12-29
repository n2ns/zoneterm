//! Visual surfaces shared by modal dialogs. Actions live in the workspace.
//!
//! There are two sizes. Dialogs with something to browse take `Workspace::dialog_size` and have a
//! `dialog_grip`. Those that only ask or tell something are a `small_dialog`.

mod about;
mod approval;
mod close;
mod handoff;
mod ssh;

use super::*;

pub(super) type Cancel = fn(&mut Workspace, &mut Window, &mut Context<Workspace>);

/// Show `panel` over the window. A click beside it does what its Cancel button and Escape do.
pub(super) fn dialog(panel: Div, cancel: Cancel, cx: &Context<Workspace>) -> Div {
    div()
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .p(px(22.))
        .bg(gpui::rgba(style::DIALOG_BACKDROP))
        .child(
            div()
                .id("dialog-backdrop")
                .absolute()
                .inset_0()
                .on_click(cx.listener(move |app, _, win, cx| cancel(app, win, cx))),
        )
        .child(panel.relative().occlude())
        .child(press_guard(cx))
}

/// The last child of something that opens with a click. It takes the second click of the double
/// click that opened it. On top, because a panel hides the mouse from everything below it.
pub(super) fn press_guard(cx: &Context<Workspace>) -> Div {
    div()
        .absolute()
        .inset_0()
        .capture_any_mouse_down(cx.listener(|app, event: &gpui::MouseDownEvent, _, cx| {
            app.press_dialog(event.click_count, cx);
        }))
}

fn panel(ink: Ink, border: Color) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(style::corner::DIALOG))
        .shadow_lg()
        .border_1()
        .border_color(ink.rgb(border))
        .bg(ink.rgb(PANEL))
}

/// The mark in the corner of a large dialog, below its `dialog_grip`.
fn resize_glyph(ink: Ink) -> Div {
    div()
        .absolute()
        .right(px(4.))
        .bottom(px(4.))
        .child(ink.glyph("resize-grip", 14., MUTED))
}

impl Workspace {
    /// The width that all small dialogs share. A key fingerprint fits on a line. The height
    /// follows the content up to that of the window, so the content needs a part that scrolls.
    fn small_dialog(&self, border: Color) -> Div {
        panel(self.ink(), border)
            .w(self.settings().ui_extent(480.))
            .max_w_full()
            .max_h_full()
    }

    pub(super) fn large_dialog(&self, border: Color, window: &Window) -> Div {
        let size = self.dialog_size(window);
        panel(self.ink(), border)
            .w(size.width)
            .h(size.height)
            .child(resize_glyph(self.ink()))
    }

    /// The button in the corner of every dialog.
    pub(super) fn dialog_close(&self, cancel: Cancel, cx: &Context<Self>) -> Stateful<Div> {
        self.ink()
            .tool(0, "close", tr!("关闭", "Close"))
            .on_click(cx.listener(move |app, _, win, cx| cancel(app, win, cx)))
    }

    /// The title of a small dialog or of the list of hosts, with the button that closes it.
    fn dialog_title(&self, title: impl IntoElement, cancel: Cancel, cx: &Context<Self>) -> Div {
        row()
            .flex_none()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(self.settings().ui_px(style::text::DIALOG))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(self.ink().rgb(TEXT))
                    .child(title),
            )
            .child(self.dialog_close(cancel, cx))
    }

    /// Resizes the large dialogs. It lies above the dialog, and above the window during a drag.
    pub(super) fn dialog_grip(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let current = self.dialog_size(window);
        let viewport = window.viewport_size();
        let resizing = self.overlays().resize.is_some();
        let finish =
            |this: &mut Self, e: &gpui::MouseUpEvent, win: &mut Window, cx: &mut Context<Self>| {
                this.resize_dialog(e.position, win, true, cx);
            };
        div()
            .id("dialog-grip")
            .absolute()
            .occlude()
            .cursor(gpui::CursorStyle::ResizeUpLeftDownRight)
            .when(!resizing, |s| {
                s.right((viewport.width - current.width) / 2.)
                    .bottom((viewport.height - current.height) / 2.)
                    .size(px(21.))
            })
            .when(resizing, |s| s.inset_0())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.start_dialog_resize(e.position, current);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &gpui::MouseMoveEvent, win, cx| {
                this.resize_dialog(e.position, win, !e.dragging(), cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(finish))
            .on_mouse_up_out(MouseButton::Left, cx.listener(finish))
    }
}
