//! Editing a file in place of its preview, with real key dispatch.
use super::*;
use crate::{CloseTarget, workspace::preview_content::Content};
use gpui::AsyncApp;

pub(super) async fn exercise(t: Desktop, cx: &mut AsyncApp) {
    save_and_undo(t, cx).await;
    changed_elsewhere(t, cx).await;
    leave_unsaved(t, cx).await;
    edit_during_a_save(t, cx).await;
    markdown(t, cx).await;
}

fn file(name: &str, text: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("n2n-edit-{}-{name}", std::process::id()));
    remove_at_exit(&path);
    std::fs::write(&path, text).unwrap();
    path
}

fn text(app: &Workspace, cx: &gpui::App) -> String {
    let preview = app.overlays.preview.as_ref().unwrap();
    let state = &preview.editor.as_ref().unwrap().state;
    state.read(cx).text().to_string()
}

fn edited(app: &Workspace) -> Option<&crate::workspace::editor::Editor> {
    app.overlays.preview.as_ref()?.editor.as_ref()
}

async fn open(t: Desktop, path: &std::path::Path, cx: &mut AsyncApp) {
    let path = files::wsl_path(path);
    t.handle
        .update(cx, |app, win, cx| app.preview_file(path, win, cx))
        .unwrap();
    files::wait_for_preview(t.handle, cx, |_| {}).await;
    edit(t, cx).await;
}

async fn edit(t: Desktop, cx: &mut AsyncApp) {
    t.handle
        .update(cx, |app, win, cx| app.edit_file(win, cx))
        .unwrap();
    wait_for_editor(t, cx).await;
}

async fn wait_for_editor(t: Desktop, cx: &mut AsyncApp) {
    live::until(t.handle, cx, "the editor", |app| {
        edited(app).is_some_and(|editor| editor.visible)
    })
    .await;
}

async fn wait_for_save(t: Desktop, cx: &mut AsyncApp) {
    live::until(t.handle, cx, "the saved file", |app| {
        assert_eq!(app.error, None);
        edited(app).is_none_or(|editor| !editor.unsaved)
    })
    .await;
}

async fn wait_for_question(t: Desktop, target: CloseTarget, cx: &mut AsyncApp) {
    live::until(t.handle, cx, "the question", |app| {
        app.overlays.pending_close == Some(target)
    })
    .await;
}

fn unsaved(t: Desktop, cx: &mut AsyncApp) -> bool {
    t.handle
        .update(cx, |app, _, _| app.overlays.unsaved())
        .unwrap()
}

async fn save_and_undo(t: Desktop, cx: &mut AsyncApp) {
    let path = file("a.rs", "\u{feff}fn a() {}\r\n// 中文\r\n");
    open(t, &path, cx).await;
    t.press("x", cx);
    t.handle
        .update(cx, |app, win, cx| {
            assert_eq!(text(app, cx), "xfn a() {}\n// 中文\n");
            // The terminal behind it does not have the keyboard.
            assert!(!app.focus.is_focused(win));
        })
        .unwrap();
    assert!(unsaved(t, cx));
    t.press(shortcut!("z"), cx);
    assert!(!unsaved(t, cx));
    t.press("x", cx);
    // A command of the window still works, and typing continues after it.
    t.handle
        .update(cx, |app, win, cx| app.set_about(true, win, cx))
        .unwrap();
    t.press("escape", cx);
    t.press("y", cx);
    t.press("enter", cx);
    t.press(shortcut!("s"), cx);
    wait_for_save(t, cx).await;
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "\u{feff}xy\r\nfn a() {}\r\n// 中文\r\n"
    );
    // The colors arrive from the background.
    let start = Instant::now();
    while !colored(t, cx) {
        assert!(start.elapsed().as_secs() < 8, "the editor has no colors");
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    t.press("escape", cx);
    t.handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.preview.is_none() && app.focus.is_focused(win));
        })
        .unwrap();
}

/// Whether a text pixel below the header has a color.
fn colored(t: Desktop, cx: &mut AsyncApp) -> bool {
    let left = t
        .handle
        .update(cx, |app, win, _| app.pane_area(win).left)
        .unwrap();
    t.window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let image = win.render_to_image().unwrap();
            let scale = image.width() as f32 / f32::from(win.viewport_size().width);
            let top = crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD + 8.;
            let left = ((left + 60.) * scale) as u32;
            ((top * scale) as u32..image.height() / 2).any(|y| {
                (left..image.width() / 2).any(|x| {
                    let [r, g, b, _] = image.get_pixel(x, y).0;
                    r.max(g).max(b) - r.min(g).min(b) > 60
                })
            })
        })
        .unwrap()
}

async fn changed_elsewhere(t: Desktop, cx: &mut AsyncApp) {
    let path = file("b.txt", "one\n");
    open(t, &path, cx).await;
    std::fs::write(&path, "agent\n").unwrap();
    t.press("x", cx);
    t.press(shortcut!("s"), cx);
    wait_for_question(t, CloseTarget::Changed, cx).await;
    // The editor gets no keys behind the question.
    t.press("y", cx);
    t.press("escape", cx);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "agent\n");
    t.handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.overlays.pending_close, None);
            assert_eq!(text(app, cx), "xone\n");
        })
        .unwrap();
    t.press(shortcut!("s"), cx);
    wait_for_question(t, CloseTarget::Changed, cx).await;
    t.handle
        .update(cx, |app, win, cx| {
            app.close_alternative(CloseTarget::Changed, win, cx);
        })
        .unwrap();
    wait_for_editor(t, cx).await;
    t.handle
        .update(cx, |app, _, cx| assert_eq!(text(app, cx), "agent\n"))
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    t.press("z", cx);
    t.press(shortcut!("s"), cx);
    wait_for_question(t, CloseTarget::Changed, cx).await;
    t.handle
        .update(cx, |app, win, cx| {
            app.confirm_close(CloseTarget::Changed, win, cx);
        })
        .unwrap();
    wait_for_save(t, cx).await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "zagent\n");
    t.press("escape", cx);
}

async fn leave_unsaved(t: Desktop, cx: &mut AsyncApp) {
    let path = file("c.txt", "one\n");
    let other = file("d.txt", "other\n");
    open(t, &path, cx).await;
    t.press("x", cx);
    // The same file keeps its editor. Another one, a terminal or the end of the window ask first.
    let same = files::wsl_path(&path);
    let next = files::wsl_path(&other);
    t.handle
        .update(cx, |app, win, cx| {
            app.preview_file(same, win, cx);
            assert_eq!(app.overlays.pending_close, None);
            let id = app.active().unwrap();
            app.activate(id, cx);
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Unsaved));
            app.cancel_close(win, cx);
            assert!(!app.request_window_close(win, cx));
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Unsaved));
            app.cancel_close(win, cx);
            app.preview_file(next.clone(), win, cx);
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Unsaved));
            assert_eq!(text(app, cx), "xone\n");
            app.close_alternative(CloseTarget::Unsaved, win, cx);
        })
        .unwrap();
    live::until(t.handle, cx, "the next file", |app| {
        let preview = app.overlays.preview.as_ref().unwrap();
        preview.path == next && preview.editable
    })
    .await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "xone\n");
    edit(t, cx).await;
    t.press("x", cx);
    t.press("escape", cx);
    t.handle
        .update(cx, |app, win, cx| {
            app.confirm_close(CloseTarget::Unsaved, win, cx);
            assert!(app.overlays.preview.is_none());
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "other\n");
}

/// Start to save the file and return while its text is still on the way.
fn start_save(t: Desktop, cx: &mut AsyncApp) {
    t.handle
        .update(cx, |app, win, cx| {
            app.save_file(win, cx);
            assert!(edited(app).unwrap().saving());
        })
        .unwrap();
}

/// Replace the text while the save that `start_save` began is still running.
fn replace_text(t: Desktop, new: &'static str, cx: &mut AsyncApp) {
    let state = t
        .handle
        .update(cx, |app, _, _| edited(app).unwrap().state.clone())
        .unwrap();
    t.window
        .update(cx, |_, win, cx| {
            state.update(cx, |state, cx| state.replace_all(new, win, cx));
        })
        .unwrap();
}

/// Close the window and choose to save first.
fn save_and_close_window(t: Desktop, cx: &mut AsyncApp) {
    t.handle
        .update(cx, |app, win, cx| {
            assert!(edited(app).unwrap().saving());
            assert!(!app.request_window_close(win, cx));
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Unsaved));
            app.close_alternative(CloseTarget::Unsaved, win, cx);
        })
        .unwrap();
}

async fn edit_during_a_save(t: Desktop, cx: &mut AsyncApp) {
    // The first text is on its way to the file, so the old one is not saved.
    let path = file("f.txt", "one\n");
    open(t, &path, cx).await;
    t.press("x", cx);
    start_save(t, cx);
    replace_text(t, "one\n", cx);
    t.handle
        .update(cx, |app, win, cx| {
            assert!(edited(app).unwrap().saving() && app.overlays.unsaved());
            app.close_preview(win, cx);
            assert_eq!(app.overlays.pending_close, Some(CloseTarget::Unsaved));
            app.close_alternative(CloseTarget::Unsaved, win, cx);
        })
        .unwrap();
    // The choice to save covers the text at that time, and then closes the file.
    live::until(t.handle, cx, "the closed file", |app| {
        assert_eq!(app.error, None);
        app.overlays.preview.is_none()
    })
    .await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one\n");

    // Who goes on typing does not leave, now or with a later save.
    open(t, &path, cx).await;
    t.press("x", cx);
    start_save(t, cx);
    t.handle
        .update(cx, |app, win, cx| {
            assert!(!app.request_window_close(win, cx));
            assert_eq!(app.overlays.pending_close, None);
        })
        .unwrap();
    replace_text(t, "two\n", cx);
    wait_for_end_of_save(t, cx).await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "xone\n");
    assert!(unsaved(t, cx));
    save_and_stay(t, cx).await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "two\n");

    // A save that fails ends the wish to close the window.
    t.press("x", cx);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    start_save(t, cx);
    replace_text(t, "three\n", cx);
    save_and_close_window(t, cx);
    live::until(t.handle, cx, "the failed save", |app| app.error.is_some()).await;
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, "two\n").unwrap();
    assert!(unsaved(t, cx));
    save_and_stay(t, cx).await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "three\n");
    t.press("escape", cx);
}

async fn wait_for_end_of_save(t: Desktop, cx: &mut AsyncApp) {
    live::until(t.handle, cx, "the end of the save", |app| {
        !edited(app).unwrap().saving()
    })
    .await;
}

/// Save without closing the file or the window.
async fn save_and_stay(t: Desktop, cx: &mut AsyncApp) {
    t.press(shortcut!("s"), cx);
    wait_for_save(t, cx).await;
    t.handle
        .update(cx, |app, _, _| assert!(edited(app).is_some()))
        .unwrap();
}

async fn markdown(t: Desktop, cx: &mut AsyncApp) {
    let path = file("e.md", "title\n");
    open(t, &path, cx).await;
    for key in ["#", "space"] {
        t.press(key, cx);
    }
    t.handle
        .update(cx, |app, win, cx| app.preview_edited(win, cx))
        .unwrap();
    // The preview shows the text of the editor, which is not in the file yet.
    files::wait_for_preview(t.handle, cx, |content| {
        let Content::Markdown(document) = content else {
            panic!("expected Markdown");
        };
        use gpui_base::text::editor_host::BlockNode;
        assert!(matches!(
            document.blocks.as_slice(),
            [BlockNode::Heading { .. }]
        ));
    })
    .await;
    assert!(unsaved(t, cx));
    edit(t, cx).await;
    t.press(shortcut!("s"), cx);
    wait_for_save(t, cx).await;
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "# title\n");
    t.press("escape", cx);
}
