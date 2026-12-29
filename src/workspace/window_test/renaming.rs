//! Renaming a terminal in its tab, in a split.
use super::*;
use crate::workspace::geometry::{HEAD, TITLE};

/// Expects terminals 1 and 2 side by side, with 2 active.
pub(super) fn exercise(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let title_y = TITLE + HEAD / 2.;
    // The icon and the start of the name in the tab of each pane.
    let name = |id: usize, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                f32::from(app.tabs.get(id).unwrap().view.bounds.left()) + 46.
            })
            .unwrap()
    };
    let (left, right) = (name(1, cx), name(2, cx));
    let grids = |cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                [1, 2].map(|id| app.tabs.get(id).unwrap().view.bounds)
            })
            .unwrap()
    };
    let label = |id: usize, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| app.tabs.get(id).unwrap().name.clone())
            .unwrap()
    };
    let editing = |cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| app.renaming().map(str::to_owned))
            .unwrap()
    };
    let enter = |text: &str, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, cx| app.commit(text, cx))
            .unwrap();
    };
    // Pixels of a pane's title, to see that only the renamed one changes.
    let title = |id: usize, cx: &mut gpui::AsyncApp| {
        let bounds = grids(cx)[id - 1];
        t.window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                image::imageops::crop_imm(
                    &image,
                    (f32::from(bounds.left() - px(8.)) * scale) as u32,
                    (TITLE * scale) as u32,
                    (f32::from(bounds.size.width) * scale) as u32,
                    (HEAD * scale) as u32,
                )
                .to_image()
                .into_raw()
            })
            .unwrap()
    };
    let before = grids(cx);
    let original = label(2, cx);
    assert!(original.is_some());

    // The first click on the name of another pane selects it, the next one renames.
    t.click(left, title_y, cx);
    assert_eq!(editing(cx), None);
    handle
        .update(cx, |app, _, _| assert_eq!(app.active(), Some(1)))
        .unwrap();
    let (idle, other) = (title(1, cx), title(2, cx));
    t.click(left, title_y, cx);
    assert!(editing(cx).is_some_and(|name| !name.is_empty()));
    assert!(title(1, cx) != idle && title(2, cx) == other);
    assert_eq!(
        grids(cx),
        before,
        "renaming must not move or resize a terminal"
    );

    // An untouched field keeps the automatic title.
    t.press("enter", cx);
    assert_eq!((editing(cx), label(1, cx)), (None, None));

    // Typing replaces the name, and a click on the other pane saves it.
    t.click(left, title_y, cx);
    enter("左", cx);
    enter("边", cx);
    assert_eq!(editing(cx).as_deref(), Some("左边"));
    assert_eq!(grids(cx), before);
    t.click(right, title_y, cx);
    assert_eq!(editing(cx), None);
    assert_eq!(label(1, cx).as_deref(), Some("左边"));
    assert_eq!(label(2, cx), original);

    // Escape cancels.
    t.click(right, title_y, cx);
    enter("x", cx);
    t.press("escape", cx);
    assert_eq!((editing(cx), label(2, cx)), (None, original.clone()));

    // The free space of the title does not rename, and a drag does not either.
    let free = f32::from(before[1].right()) - 150.;
    t.click(free, title_y, cx);
    assert_eq!(editing(cx), None);
    let start = point(px(right), px(title_y));
    t.gesture(start, start + point(px(12.), px(0.)), cx);
    assert_eq!(editing(cx), None);

    // A command saves the name first.
    t.click(right, title_y, cx);
    enter("右边", cx);
    t.press("ctrl-tab", cx);
    assert_eq!(label(2, cx).as_deref(), Some("右边"));
    handle
        .update(cx, |app, _, _| assert_eq!(app.active(), Some(1)))
        .unwrap();

    // An empty name restores the automatic title.
    t.click(left, title_y, cx);
    t.press("backspace", cx);
    t.press("enter", cx);
    assert_eq!((editing(cx), label(1, cx)), (None, None));
    assert_eq!(grids(cx), before);

    // The status of an AI client has a place of its own, so the name does not move.
    let name = |cx: &mut gpui::AsyncApp| {
        t.window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                let [x, y, w, h] =
                    [right - 4., TITLE + 4., 60., HEAD - 8.].map(|v| (v * scale) as u32);
                image::imageops::crop_imm(&image, x, y, w, h)
                    .to_image()
                    .into_raw()
            })
            .unwrap()
    };
    let shell = name(cx);
    let set = |agent, status, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, cx| {
                let tab = app.tabs.get_mut(2).unwrap();
                (tab.agent, tab.status) = (agent, status);
                cx.notify();
            })
            .unwrap();
    };
    for status in [Status::Idle, Status::Waiting, Status::Done] {
        set(Some(Agent::Claude), status, cx);
        assert!(name(cx) == shell, "{status:?}");
    }
    set(None, Status::Idle, cx);
}
