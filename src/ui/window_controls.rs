use super::*;
use gpui::{WindowControlArea, svg};

const BUTTON_WIDTH: f32 = 46.;
// macOS draws its own window buttons at the top left.
pub(super) const WIDTH: f32 = if cfg!(target_os = "macos") {
    0.
} else {
    3. * BUTTON_WIDTH
};

pub(super) fn drag_region() -> Div {
    div()
        .flex_1()
        .h(px(TITLE))
        .window_control_area(WindowControlArea::Drag)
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

    if cfg!(target_os = "macos") {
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
            WindowControlArea::Close => rgb(0xffffff),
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
                    .text_color(ink.rgb(0xc6c7ce))
                    .group_hover("caption-button", move |s| s.text_color(highlight)),
            );
        // Windows skips native caption hit testing in full screen.
        if window.is_fullscreen() {
            control
                .id(("fullscreen-control", area as usize))
                .on_click(cx.listener(move |app, _, win, cx| match area {
                    WindowControlArea::Min => win.minimize_window(),
                    WindowControlArea::Max => app.toggle_fullscreen(win, cx),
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
        .child(button(WindowControlArea::Min, icon!("M1 6.5h10"), 0x323337))
        .child(button(WindowControlArea::Max, maximize, 0x323337))
        .child(button(
            WindowControlArea::Close,
            icon!("M1 1l10 10M11 1L1 11"),
            0xc42b1c,
        ))
        .into_any_element()
}
