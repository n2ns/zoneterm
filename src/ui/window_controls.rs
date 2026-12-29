use super::*;
use gpui::{WindowControlArea, svg};

const BUTTON_WIDTH: f32 = 46.;
pub(super) const WIDTH: f32 = 3. * BUTTON_WIDTH;

/// Whether ZoneTerm draws the window buttons. macOS draws its own at the top left, and on Linux a
/// window manager can keep its title bar.
pub(crate) fn shown(window: &Window) -> bool {
    if cfg!(target_os = "linux") {
        window.window_decorations() != gpui::Decorations::Server
    } else {
        cfg!(windows)
    }
}

pub(super) fn drag_region() -> Div {
    draggable(div().flex_1().h(px(TITLE)))
}

/// Make `area` move the window. Windows and macOS do it on their own.
#[cfg(not(target_os = "linux"))]
pub(super) fn draggable(area: Div) -> Div {
    area.window_control_area(WindowControlArea::Drag)
}

/// Make `area` act as a title bar: drag to move the window, double-click to maximize it and
/// right-click for the window menu. GPUI ignores window control areas on Linux.
#[cfg(target_os = "linux")]
pub(super) fn draggable(area: Div) -> Div {
    use gpui::MouseButton;
    use std::cell::Cell;
    // The window manager takes over the pointer once the move starts, so start it with the
    // first motion. Otherwise a double-click would never arrive.
    thread_local! {
        static PRESSED: Cell<bool> = const { Cell::new(false) };
    }
    area.on_mouse_down(MouseButton::Left, |event, win, _| {
        PRESSED.set(event.click_count == 1 && !win.is_fullscreen());
        if event.click_count == 2 && !win.is_fullscreen() {
            win.zoom_window();
        }
    })
    .on_mouse_up(MouseButton::Left, |_, _, _| PRESSED.set(false))
    .on_mouse_up_out(MouseButton::Left, |_, _, _| PRESSED.set(false))
    .on_mouse_move(|event, win, _| {
        if event.pressed_button == Some(MouseButton::Left) && PRESSED.replace(false) {
            win.start_window_move();
        }
    })
    .on_mouse_down(MouseButton::Right, |event, win, _| {
        win.show_window_menu(event.position)
    })
}

/// Borders that resize the window where the window manager draws none.
#[cfg(target_os = "linux")]
pub(super) fn resize_borders(window: &Window) -> Option<impl IntoElement + use<>> {
    use gpui::{CursorStyle, ResizeEdge::*};
    const EDGE: f32 = 4.;
    const CORNER: f32 = 10.;
    let gpui::Decorations::Client { tiling } = window.window_decorations() else {
        return None;
    };
    let borders = [
        (Top, !tiling.top, CursorStyle::ResizeUpDown),
        (Bottom, !tiling.bottom, CursorStyle::ResizeUpDown),
        (Left, !tiling.left, CursorStyle::ResizeLeftRight),
        (Right, !tiling.right, CursorStyle::ResizeLeftRight),
        (
            TopLeft,
            !tiling.top && !tiling.left,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            BottomRight,
            !tiling.bottom && !tiling.right,
            CursorStyle::ResizeUpLeftDownRight,
        ),
        (
            TopRight,
            !tiling.top && !tiling.right,
            CursorStyle::ResizeUpRightDownLeft,
        ),
        (
            BottomLeft,
            !tiling.bottom && !tiling.left,
            CursorStyle::ResizeUpRightDownLeft,
        ),
    ];
    let borders = borders.into_iter().filter(|(_, free, _)| *free);
    let borders = borders.map(|(edge, _, cursor)| {
        let area = div().absolute();
        let area = match edge {
            Top => area.top_0().left_0().w_full().h(px(EDGE)),
            Bottom => area.bottom_0().left_0().w_full().h(px(EDGE)),
            Left => area.top_0().left_0().h_full().w(px(EDGE)),
            Right => area.top_0().right_0().h_full().w(px(EDGE)),
            TopLeft => area.top_0().left_0().size(px(CORNER)),
            TopRight => area.top_0().right_0().size(px(CORNER)),
            BottomLeft => area.bottom_0().left_0().size(px(CORNER)),
            BottomRight => area.bottom_0().right_0().size(px(CORNER)),
        };
        area.occlude()
            .cursor(cursor)
            .on_mouse_down(gpui::MouseButton::Left, move |_, win, cx| {
                cx.stop_propagation();
                win.start_window_resize(edge);
            })
    });
    // Above everything else in the window, but without a part in its layout.
    let layer = div().absolute().top_0().left_0().size_full();
    Some(gpui::deferred(layer.children(borders)).with_priority(usize::MAX))
}

pub(super) fn controls(
    window: &Window,
    ink: Ink,
    cx: &Context<Workspace>,
) -> impl IntoElement + use<> {
    macro_rules! icon {
        ($path:literal) => {
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path fill="none" stroke="black" d=""#,
                $path,
                r#""/></svg>"#
            )
            .as_bytes()
        };
    }

    if !shown(window) {
        return row().into_any_element();
    }
    let maximize = if window.is_fullscreen() {
        icon!("M1 4h3V1M8 1v3h3M11 8H8v3M4 11V8H1")
    } else if window.is_maximized() {
        icon!("M1.5 3.5h7v7h-7ZM3.5 3.5v-2h7v7h-2")
    } else {
        icon!("M1.5 1.5h9v9h-9Z")
    };
    let button = |area: WindowControlArea, data: &'static [u8], hover| {
        let highlight = match area {
            WindowControlArea::Close => ink.rgb(WHITE),
            _ => ink.rgb(TEXT),
        };
        let control = row()
            .group("caption-button")
            .w(px(BUTTON_WIDTH))
            .h(px(TITLE))
            .flex_none()
            .justify_center()
            .hover(move |style| style.bg(ink.rgb(hover)))
            .child(
                svg()
                    .data(data)
                    .size(px(12.))
                    .text_color(ink.rgb(SUBTLE))
                    .group_hover("caption-button", move |s| s.text_color(highlight)),
            );
        // Windows skips native caption hit testing in full screen, and Linux has none.
        if cfg!(target_os = "linux") || window.is_fullscreen() {
            control
                .id(("window-control", area as usize))
                .on_click(cx.listener(move |app, _, win, cx| match area {
                    WindowControlArea::Min => win.minimize_window(),
                    WindowControlArea::Max if win.is_fullscreen() => app.toggle_fullscreen(win, cx),
                    WindowControlArea::Max => win.zoom_window(),
                    WindowControlArea::Close => {
                        if app.request_window_close(win, cx) {
                            win.remove_window();
                        }
                    }
                    WindowControlArea::Drag => unreachable!(),
                }))
                .into_any_element()
        } else {
            control.window_control_area(area).into_any_element()
        }
    };
    row()
        .flex_none()
        .child(button(
            WindowControlArea::Min,
            icon!("M1 6.5h10"),
            CAPTION_HOVER,
        ))
        .child(button(WindowControlArea::Max, maximize, CAPTION_HOVER))
        .child(button(
            WindowControlArea::Close,
            icon!("M1 1l10 10M11 1L1 11"),
            CAPTION_CLOSE,
        ))
        .into_any_element()
}
