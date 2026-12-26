use super::*;
use crate::theme::{TITLE_BG, Theme};

// The two-pixel edge can start on either adjacent row at fractional DPI.
pub(super) fn focus_edge(image: &image::RgbaImage, x: u32, y: f32) -> bool {
    (y.floor() as u32..=y.ceil() as u32).any(|row| {
        [row, row + 1].into_iter().all(|y| {
            let p = image.get_pixel(x, y);
            p[0] < 150 && p[1] > 160 && p[2] > 140
        })
    })
}

pub(super) fn split_preview_edges(image: &image::RgbaImage, scale: f32) -> Option<(f32, f32)> {
    let is_border = |x, y| {
        let p = image.get_pixel(x, y);
        p[0].abs_diff(0x78) < 5 && p[1].abs_diff(0xe1) < 5 && p[2].abs_diff(0xc1) < 5
    };
    let top = ((crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD) * scale)
        .round() as u32;
    let bottom = (image.height() as f32 - (crate::workspace::geometry::FOOT + ui::TAB_TOP) * scale)
        .round() as u32;
    // The cursor can match the border color. Require continuous vertical strokes
    // at both ends, clear of the rounded corners and the floating drag label.
    let inset = (8. * scale).ceil() as u32;
    let band = (48. * scale).ceil() as u32;
    let mut sides = (0..image.width()).filter(|&x| {
        (top + inset..top + band)
            .chain(bottom - band..bottom - inset)
            .all(|y| is_border(x, y))
    });
    let left = sides.next()?;
    let right = sides.next_back().expect("missing right edge") + 1;
    assert!(right - left > 2 * inset, "missing preview side");
    let horizontal_edge = |y| (left + inset..right - inset).all(|x| is_border(x, y));
    assert!(
        horizontal_edge(top) && !horizontal_edge(top - 1),
        "preview top"
    );
    assert!(
        horizontal_edge(bottom - 1) && !horizontal_edge(bottom),
        "preview bottom"
    );
    Some((left as f32 / scale, right as f32 / scale))
}

#[test]
fn split_preview_ignores_cursor_but_reports_a_shifted_frame() {
    // In the collapsed 880 x 540 window, the cursor at column zero crossed y=464.
    let mint = image::Rgba([0x78, 0xe1, 0xc1, 255]);
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let pixel = |v: f32| (v * scale).round() as u32;
        let mut frame = image::RgbaImage::new(pixel(880.), pixel(540.));
        for y in pixel(459.)..pixel(484.) {
            for x in pixel(64.)..pixel(74.) {
                frame.put_pixel(x, y, mint);
            }
        }
        assert_eq!(split_preview_edges(&frame, scale), None);
        for left in [469., 465.] {
            let mut frame = frame.clone();
            let (x1, x2) = (pixel(left), pixel(876.));
            let y1 = pixel(crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD);
            let y2 = pixel(540. - crate::workspace::geometry::FOOT - ui::TAB_TOP);
            for y in y1..y2 {
                frame.put_pixel(x1, y, mint);
                frame.put_pixel(x2 - 1, y, mint);
            }
            for x in x1..x2 {
                frame.put_pixel(x, y1, mint);
                frame.put_pixel(x, y2 - 1, mint);
            }
            assert_eq!(
                split_preview_edges(&frame, scale),
                Some((x1 as f32 / scale, x2 as f32 / scale))
            );
        }
    }
}

pub(super) fn check_title_hover(t: Desktop, title: gpui::Point<Pixels>, cx: &mut gpui::AsyncApp) {
    let left = t
        .handle
        .update(cx, |app, _, _| {
            assert_eq!(app.active(), Some(1));
            f32::from(app.tabs.get(2).unwrap().view.bounds.left()) - 16.
        })
        .unwrap();
    t.window
        .update(cx, |_, win, cx| {
            let right = f32::from(win.viewport_size().width);
            let plus = right - 4. - 4.5 * 28.;
            let mut sample = |position| {
                win.dispatch_event(
                    PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        ..Default::default()
                    }),
                    cx,
                );
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / right;
                let center =
                    crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD / 2.;
                let y = ((center - 9.) * scale) as u32;
                let glyph = |x: f32| {
                    let pixels = |v: f32| (v * scale).round() as u32;
                    let bg = image.get_pixel(pixels(x), y);
                    (pixels(x - 8.)..pixels(x + 8.)).any(|col| {
                        (pixels(center - 8.)..pixels(center + 8.)).any(|row| {
                            let pixel = image.get_pixel(col, row);
                            pixel[1].abs_diff(bg[1]) > 40
                        })
                    })
                };
                let tools = [0., 1., 2., 3., 4.].map(|step| glyph(plus + step * 28.));
                let active_plus = glyph(left - 1. - 4. - 4.5 * 28.);
                // Sample both gutters, the title and two buttons away from their glyphs.
                let header = [
                    left + 2.,
                    f32::from(title.x),
                    plus - 9.,
                    plus + 19.,
                    right - 2.,
                ]
                .map(|x| image.get_pixel((x * scale) as u32, y).0);
                assert!(active_plus, "missing active pane tools");
                (header, tools)
            };
            let outside = point(title.x, px(180.));
            let (idle, quiet) = sample(outside);
            assert_eq!(quiet, [false, false, false, false, true]);
            assert_eq!(idle, [idle[1]; 5], "uneven idle pane header");
            let (row, tools) = sample(title);
            assert_eq!(tools, [true; 5], "missing tools on title hover");
            assert_ne!(row[1], idle[1]);
            assert_eq!(row, [row[1]; 5]);
            let (button, _) = sample(point(px(plus), title.y));
            assert_ne!(button[2], row[2]);
            let mut expected = row;
            expected[2] = button[2];
            assert_eq!(button, expected);
            assert_eq!(sample(outside), (idle, quiet));
        })
        .unwrap();
}

pub(super) fn check_grid(handle: gpui::WindowHandle<Workspace>, cx: &mut gpui::AsyncApp) {
    let original = handle.update(cx, |app, _, _| app.settings.theme).unwrap();
    let window: AnyWindowHandle = handle.into();
    for theme in [Theme::ZedOneDark, Theme::ZedOneLight, original] {
        handle
            .update(cx, |app, win, cx| {
                app.settings.theme = theme;
                app.apply_theme(win, cx);
            })
            .unwrap();
        window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
        handle
            .update(cx, |app, win, _| {
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                let chrome = app.ink().color(TITLE_BG).to_be_bytes();
                for y in [3, image.height() - 4] {
                    assert_eq!(
                        image.get_pixel(image.width() * 2 / 3, y).0[..3],
                        chrome[1..],
                        "{theme:?}"
                    );
                }
                for &id in app.panes().visible() {
                    let bounds = app.tabs.get(id).unwrap().view.bounds;
                    let x = (f32::from(bounds.right() - px(6.)) * scale) as u32;
                    let y = (f32::from(bounds.bottom() - px(6.)) * scale) as u32;
                    let expected = theme
                        .terminal_palette(win.appearance())
                        .background
                        .to_be_bytes();
                    assert_eq!(
                        image.get_pixel(x, y).0[..3],
                        expected[1..],
                        "{theme:?}, pane {id}"
                    );
                }
            })
            .unwrap();
    }
}
