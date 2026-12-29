use super::*;
use crate::workspace::preview_content::Content;
use gpui::{AsyncApp, Point, WindowHandle};

pub(super) async fn exercise(
    handle: WindowHandle<Workspace>,
    click: &impl Fn(f32, f32, &mut AsyncApp),
    gesture: &impl Fn(Point<Pixels>, Point<Pixels>, &mut AsyncApp),
    cx: &mut AsyncApp,
) {
    let window: AnyWindowHandle = handle.into();
    let t = Desktop { handle, window };
    let width = |cx: &mut AsyncApp| {
        handle
            .update(cx, |app, win, _| app.pane_area(win).left)
            .unwrap()
    };
    let workspace_width = width(cx);
    t.open_explorer(cx);
    let edge = width(cx);
    assert_eq!(edge, workspace_width);
    for index in [0, 1] {
        if index == 1 {
            click(72., 85., cx);
        }
        let start = Instant::now();
        while handle
            .update(cx, |app, win, _| {
                assert!(app.focus.is_focused(win));
                let rows = &app.sidebar.tree.as_ref().unwrap().model.rows;
                assert_eq!(rows[0].path, PROJECTS.as_str());
                assert!(rows[index].expanded && rows[index].error.is_none());
                rows[index].loading
            })
            .unwrap()
        {
            assert!(start.elapsed().as_secs() < 10);
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
    }
    // The branch button targets the child directory without changing the active workspace.
    click(edge - 24., 85., cx);
    handle
        .update(cx, |app, _, _| {
            let rows = &app.sidebar.tree.as_ref().unwrap().model.rows;
            assert_eq!(
                app.overlays.launcher.as_ref().unwrap().0,
                crate::workspace::LaunchTarget::Workspace(rows[1].path.clone())
            );
            assert!(rows[1].expanded);
            assert_eq!(app.tabs.len(), 2);
        })
        .unwrap();
    t.click(700., 400., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.launcher.is_none());
            assert_eq!(app.active(), Some(2));
            assert_eq!(app.project_root(), Some(PROJECTS.as_str()));
        })
        .unwrap();
    // The settings panel must not replace or reload the expanded tree model.
    for via_rail in [false, true] {
        settings_round_trip(
            t,
            |cx| {
                if via_rail {
                    t.open_explorer(cx);
                } else {
                    click(94., 18., cx);
                }
            },
            cx,
        );
        handle
            .update(cx, |app, _, _| {
                assert!(app.sidebar.tree.as_ref().unwrap().model.rows[1].expanded);
            })
            .unwrap();
    }
    click(edge - 16., 55., cx);
    handle
        .update(cx, |app, _, _| {
            let rows = &app.sidebar.tree.as_ref().unwrap().model.rows;
            assert!(rows.len() > 1 && rows[1..].iter().all(|row| !row.expanded));
        })
        .unwrap();
    gesture(
        point(px(edge - 1.), px(300.)),
        point(px(340.), px(300.)),
        cx,
    );
    assert_eq!(width(cx), 341.);
    t.open_workspace_panel(cx);
    assert_eq!(width(cx), 341.);

    t.open_settings(cx);
    gesture(point(px(341.), px(300.)), point(px(275.), px(300.)), cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.preferences.is_some());
            assert_eq!(app.sidebar.width, Some(275.));
        })
        .unwrap();
    t.open_settings(cx);
    assert_eq!(width(cx), 275.);
    t.open_explorer(cx);
    assert_eq!(width(cx), 275.);
    preview_and_send(Desktop { handle, window }, cx).await;
    t.open_workspace_panel(cx);
    handle
        .update(cx, |app, win, cx| {
            assert!(app.sidebar.tree.is_none() && !app.sidebar.hidden);
            assert_eq!(app.active(), Some(2));
            assert!(app.focus.is_focused(win));
            // Subsequent viewport tests exercise the automatic width.
            app.sidebar.width = None;
            cx.notify();
        })
        .unwrap();
}

/// The top and bottom of the scrollbar beside a preview, if there is one.
fn thumb(t: Desktop, cx: &mut AsyncApp) -> Option<(f32, f32)> {
    t.window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let image = win.render_to_image().unwrap();
            let scale = win.scale_factor();
            let edge = image.width() - 1;
            let x = edge - (6. * scale) as u32;
            let top = ((crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD + 2.)
                * scale) as u32;
            let bottom = image.height() - ((crate::workspace::geometry::FOOT + 2.) * scale) as u32;
            let mut rows =
                (top..bottom).filter(|&y| image.get_pixel(x, y) != image.get_pixel(edge, y));
            let first = rows.next()?;
            let last = rows.next_back()?;
            Some((first as f32 / scale, last as f32 / scale))
        })
        .unwrap()
}

/// The terminal and the lists scroll with the same bar, and a long message shows all of its lines.
pub(super) async fn other_scrollbars(t: Desktop, cx: &mut AsyncApp) {
    use alacritty_terminal::grid::Dimensions;
    let offset = |cx: &mut AsyncApp| {
        t.handle
            .update(cx, |app, _, _| {
                let term = app.current().unwrap().session.grid_lock();
                (term.grid().history_size(), term.grid().display_offset())
            })
            .unwrap()
    };
    // Without lines above the screen, a press there is one on the terminal.
    let (width, height) = t.viewport(cx);
    let x = width - 6.;
    t.handle
        .update(cx, |app, _, _| {
            let text = b"\x15seq 100\r".to_vec();
            app.current().unwrap().session.input(text);
        })
        .unwrap();
    live::until(t.handle, cx, "lines above the screen", |app| {
        let term = app.current().unwrap().session.grid_lock();
        term.grid().history_size() > 50
    })
    .await;
    t.window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
    let state = t
        .handle
        .update(cx, |app, _, _| {
            let tab = app.current().unwrap();
            tab.session.grid_lock().grid_mut().clear_history();
            app.focus.clone()
        })
        .unwrap();
    t.window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            win.blur(cx);
        })
        .unwrap();
    t.click(x, height / 2., cx);
    t.window
        .update(cx, |_, win, _| assert!(state.is_focused(win)))
        .unwrap();
    // A dialog that fits does not scroll.
    t.handle
        .update(cx, |app, win, cx| app.set_about(true, win, cx))
        .unwrap();
    t.window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let before = win.render_to_image().unwrap();
            let wheel = gpui::ScrollEvent {
                position: point(px(width / 2.), px(height / 2.)),
                delta: gpui::ScrollDelta::Lines(point(0., -50.)),
                ..Default::default()
            };
            win.dispatch_event(PlatformInput::Scroll(wheel), cx);
            win.draw(cx).clear(cx);
            assert!(before == win.render_to_image().unwrap());
        })
        .unwrap();
    t.press("escape", cx);
    t.handle
        .update(cx, |app, _, _| {
            let text = b"clear; seq 1000\r".to_vec();
            app.current().unwrap().session.input(text);
        })
        .unwrap();
    live::until(t.handle, cx, "a long output", |app| {
        let term = app.current().unwrap().session.grid_lock();
        term.grid().history_size() > 900
    })
    .await;
    let (top, bottom) = (
        crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD,
        height - crate::workspace::geometry::FOOT,
    );
    let (start, end) = thumb(t, cx).expect("a bar beside the terminal");
    assert!(end > bottom - 6., "{start}..{end}");
    let drag = |from: f32, to: f32, cx: &mut AsyncApp| {
        t.gesture(point(px(x), px(from)), point(px(x), px(to)), cx);
    };
    drag((start + end) / 2., top - 40., cx);
    let (history, shown) = offset(cx);
    assert_eq!(history, shown);
    let half = (top + bottom) / 2.;
    drag(half, half, cx);
    let (history, shown) = offset(cx);
    assert!(shown.abs_diff(history / 2) < 30, "{shown} of {history}");
    t.handle
        .update(cx, |app, _, _| {
            let tab = app.current().unwrap();
            assert!(tab.view.grip.get().is_none());
            assert!(tab.session.selection_text().is_none());
        })
        .unwrap();
    drag(half, bottom + 40., cx);
    assert_eq!(offset(cx).1, 0);

    // The message floats over the panes and grows with its text.
    let message = |error: Option<String>, cx: &mut AsyncApp| {
        t.handle
            .update(cx, |app, _, cx| {
                app.error = error;
                cx.notify();
            })
            .unwrap();
        t.window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
        t.handle
            .update(cx, |app, win, _| {
                let id = app.active().unwrap();
                let grid = app.tabs.get(id).unwrap().view.bounds;
                let area = app.pane_area(win).top;
                // Pixels do not match the sizes at every scale.
                let gap = f32::from(grid.top()) - (area + crate::workspace::geometry::HEAD + 12.);
                assert!(gap.abs() < 1., "{gap}");
                assert_eq!(area, crate::workspace::geometry::TITLE);
                app.error_size(app.pane_area(win).width, win).height
            })
            .unwrap()
    };
    let height_of_line = t
        .handle
        .update(cx, |app, _, _| f32::from(app.settings.ui_px(20.)))
        .unwrap();
    assert_eq!(message(None, cx), 0.);
    let line = message(Some("short".into()), cx);
    assert_eq!(line, 16. + height_of_line);
    let two = message(Some("one\ntwo".into()), cx);
    assert!((two - line - height_of_line).abs() < 0.01, "{two}");
    let wrapped = message(Some("long ".repeat(60)), cx);
    assert!(wrapped >= two - 0.01, "{wrapped}");
    let most = message(Some("long ".repeat(9000)), cx);
    assert_eq!(most, height / 2.);
    message(None, cx);
    // Its button closes it.
    message(Some("short".into()), cx);
    let (x, y) = t
        .handle
        .update(cx, |app, win, _| {
            let area = app.pane_area(win);
            let width = app.error_size(area.width, win).width;
            // Below the bar of the client that exited.
            assert!(app.current().unwrap().restart_offer().is_some());
            let top = area.top + crate::workspace::geometry::HEAD + 52.;
            (area.left + (area.width + width) / 2. - 23., top + 18.)
        })
        .unwrap();
    t.click(x, y, cx);
    t.handle
        .update(cx, |app, _, _| assert_eq!(app.error, None))
        .unwrap();
}

/// A file that is longer than the window has a scrollbar that the mouse can use.
pub(super) async fn scrollbar(t: Desktop, cx: &mut AsyncApp) {
    let (width, height) = t.viewport(cx);
    let (top, bottom) = (
        crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD,
        height - crate::workspace::geometry::FOOT,
    );
    let x = width - 6.;
    for (name, line) in [
        ("txt", "line\n"),
        ("rs", "let x = 1;\n"),
        ("md", "text\n\n"),
        // Higher than its estimate.
        ("tall.md", "a  \nb  \nc  \nd  \ne\n\n"),
    ] {
        for count in [3, 3000] {
            let file = std::env::temp_dir()
                .join(format!("n2n-long-{}-{count}.{name}", std::process::id()));
            remove_at_exit(&file);
            std::fs::write(&file, line.repeat(count)).unwrap();
            let path = files::wsl_path(&file);
            t.handle
                .update(cx, |app, win, cx| app.preview_file(path, win, cx))
                .unwrap();
            files::wait_for_preview(t.handle, cx, |_| {}).await;
            // The second frame knows the layout of the first one.
            thumb(t, cx);
            let shown = thumb(t, cx);
            if count == 3 {
                assert_eq!(shown, None, "{name}");
                t.press("escape", cx);
                continue;
            }
            let (start, end) = shown.expect(name);
            assert!(start < top + 4. && end < top + 60., "{name} {start}..{end}");
            let middle = (start + end) / 2.;
            let drag = |from: f32, to: f32, cx: &mut AsyncApp| {
                t.gesture(point(px(x), px(from)), point(px(x), px(to)), cx);
                thumb(t, cx).expect(name)
            };
            let (_, end) = drag(middle, bottom + 40., cx);
            assert!(end > bottom - 6., "{name} {end}");
            // That is the end of the file, so the wheel finds nothing further down.
            t.window
                .update(cx, |_, win, cx| {
                    let before = win.render_to_image().unwrap();
                    let wheel = gpui::ScrollEvent {
                        position: point(px(600.), px(300.)),
                        delta: gpui::ScrollDelta::Lines(point(0., -50.)),
                        ..Default::default()
                    };
                    win.dispatch_event(PlatformInput::Scroll(wheel), cx);
                    win.draw(cx).clear(cx);
                    assert!(before == win.render_to_image().unwrap(), "{name}");
                })
                .unwrap();
            // A press on the track brings the thumb there.
            let half = (top + bottom) / 2.;
            let (start, end) = drag(half, half, cx);
            assert!(
                ((start + end) / 2. - half).abs() < 8.,
                "{name} {start}..{end}"
            );
            // After the drag the mouse moves freely.
            t.handle
                .update(cx, |app, _, _| {
                    assert!(app.overlays.preview.as_ref().unwrap().grip.get().is_none());
                })
                .unwrap();
            let (start, _) = drag(half, top - 40., cx);
            assert!(start < top + 4., "{name} {start}");
            t.press("escape", cx);
        }
    }
}

async fn preview_and_send(t: Desktop, cx: &mut AsyncApp) {
    let path = files::wsl_path(&std::env::current_dir().unwrap().join("README.md"));
    t.handle
        .update(cx, |app, win, cx| {
            app.preview_file(path, win, cx);
            app.commit("PREVIEWKEY", cx);
        })
        .unwrap();
    files::wait_for_preview(t.handle, cx, |c| assert!(matches!(c, Content::Markdown(_)))).await;
    // Wait for the rendered Markdown body below the header.
    let start = Instant::now();
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(100))
            .await;
        if t.window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let (w, h) = image.dimensions();
                let background = image.get_pixel(w - 40, h / 2).0[0];
                image
                    .enumerate_pixels()
                    .filter(|(x, y, p)| {
                        *x > w / 3 && *y > h / 8 && *y < h / 2 && p.0[0].abs_diff(background) > 64
                    })
                    .nth(200)
                    .is_some()
            })
            .unwrap()
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "Markdown did not render"
        );
    }
    check_markdown_reflow(t, cx).await;
    t.press("escape", cx);
    check_code_colors(t, cx).await;
    check_line_numbers(t, cx).await;
    send_draft(t, false, cx).await;
}

async fn check_line_numbers(t: Desktop, cx: &mut AsyncApp) {
    let path = files::wsl_path(&std::env::current_dir().unwrap().join("src/main.rs"));
    t.handle
        .update(cx, |app, win, cx| app.preview_file(path, win, cx))
        .unwrap();
    files::wait_for_preview(t.handle, cx, |c| assert!(matches!(c, Content::Styled(_)))).await;
    let (width, _) = t.viewport(cx);
    let content = t
        .handle
        .update(cx, |app, _, _| {
            app.overlays.preview.as_ref().unwrap().content.clone()
        })
        .unwrap();
    for visible in [false, true] {
        t.click(
            width - 59.,
            crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD / 2.,
            cx,
        );
        t.handle
            .update(cx, |app, win, _| {
                assert_eq!(app.settings.preview_line_numbers, visible);
                assert_eq!(app.overlays.preview.as_ref().unwrap().content, content);
                assert!(app.focus.is_focused(win));
            })
            .unwrap();
    }
    t.press("escape", cx);
}

// The document opens at once. Its code gets colors when the background highlighter finishes.
async fn check_code_colors(t: Desktop, cx: &mut AsyncApp) {
    let file = std::env::temp_dir().join(format!("n2n-code-{}.md", std::process::id()));
    remove_at_exit(&file);
    std::fs::write(&file, "```ts\nconst text = \"████████\";\n```\n").unwrap();
    let path = files::wsl_path(&file);
    t.handle
        .update(cx, |app, win, cx| app.preview_file(path, win, cx))
        .unwrap();
    let document = files::wait_for_preview(t.handle, cx, |content| match content {
        Content::Markdown(document) => std::sync::Arc::downgrade(document),
        _ => panic!("expected Markdown"),
    })
    .await;
    let left = t
        .handle
        .update(cx, |app, win, _| app.pane_area(win).left)
        .unwrap();
    let start = Instant::now();
    loop {
        let colored = t
            .window
            .update(cx, |_, win, cx| {
                win.draw(cx).clear(cx);
                let image = win.render_to_image().unwrap();
                let scale = image.width() as f32 / f32::from(win.viewport_size().width);
                let left = (left * scale) as u32;
                let top =
                    ((crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD + 8.)
                        * scale) as u32;
                // Subpixel antialiasing tints the edges of plain glyphs, but not a solid run.
                (top..image.height() / 2).any(|y| {
                    let mut run = 0;
                    (left..image.width()).any(|x| {
                        let [r, g, b, _] = image.get_pixel(x, y).0;
                        let tinted = r.max(g).max(b) - r.min(g).min(b) > 30;
                        run = if tinted { run + 1 } else { 0 };
                        run >= 24
                    })
                })
            })
            .unwrap();
        if colored {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "code has no colors"
        );
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    t.press("escape", cx);
    live::until(t.handle, cx, "Markdown preview released", |app| {
        app.overlays.preview.is_none() && document.upgrade().is_none()
    })
    .await;
}

async fn check_markdown_reflow(t: Desktop, cx: &mut AsyncApp) {
    // Keep one document open across resizes. Its last link marks the end
    // of the wrapped paragraph, independently of the README's contents.
    let (width, height) = t.viewport(cx);
    t.handle
        .update(cx, |app, _, cx| {
            let preview = app.overlays.preview.as_mut().unwrap();
            preview.path = "reflow.md".into();
            let source = format!(
                "{}\n\n[End](https://example.org)\n\n{}",
                "Markdown preview text. ".repeat(10),
                "Additional paragraph.\n\n".repeat(32)
            );
            preview.content.as_ref().unwrap().update(cx, |content, cx| {
                *content =
                    crate::workspace::preview_content::decode("reflow.md", source.as_bytes());
                cx.notify();
            });
            cx.notify();
        })
        .unwrap();
    let mut ends = [0.; 3];
    for (end, size) in ends.iter_mut().zip([1160., 680., 1160.]) {
        fit_viewport(t.window, size, 800., cx).await;
        let start = Instant::now();
        loop {
            let y = t
                .handle
                .update(cx, |app, win, _| {
                    let image = win.render_to_image().unwrap();
                    let scale = image.width() as f32 / size;
                    let left = (app.pane_area(win).left * scale) as u32;
                    let top = ((crate::workspace::geometry::TITLE
                        + crate::workspace::geometry::HEAD)
                        * scale) as u32;
                    // Subpixel antialiasing can tint individual body glyphs.
                    // Find the continuous colored underline at the end instead.
                    (top..image.height() * 3 / 4)
                        .rev()
                        .find(|&y| {
                            let mut run = 0;
                            (left..image.width()).any(|x| {
                                let [r, _, b, _] = image.get_pixel(x, y).0;
                                run = if b.saturating_sub(r) > 65 { run + 1 } else { 0 };
                                run >= 8
                            })
                        })
                        .map(|y| y as f32 / scale)
                })
                .unwrap();
            if let Some(y) = y {
                *end = y;
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(5),
                "missing colored Markdown link"
            );
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
    }
    assert!(
        ends[1] > ends[0] + 30. && (ends[0] - ends[2]).abs() < 3.,
        "Markdown link positions {ends:?}"
    );
    // Short Markdown documents must still scroll once they exceed the viewport.
    t.window
        .update(cx, |_, win, cx| {
            let before = win.render_to_image().unwrap();
            win.dispatch_event(
                PlatformInput::Scroll(gpui::ScrollEvent {
                    position: point(px(600.), px(215.)),
                    delta: gpui::ScrollDelta::Lines(point(0., -5.)),
                    ..Default::default()
                }),
                cx,
            );
            win.draw(cx).clear(cx);
            let after = win.render_to_image().unwrap();
            let (w, h) = before.dimensions();
            let changed =
                |y| (w / 3..w * 3 / 4).any(|x| before.get_pixel(x, y) != after.get_pixel(x, y));
            assert!(
                (h / 6..h / 2).filter(|&y| changed(y)).count() > 10,
                "Markdown did not scroll"
            );
        })
        .unwrap();
    fit_viewport(t.window, width, height, cx).await;
}

pub(super) async fn send_draft(t: Desktop, ai: bool, cx: &mut AsyncApp) {
    // Keep the real WSL file at a fixed row regardless of the user's projects.
    t.handle
        .update(cx, |app, _, cx| {
            let tree = &mut app.sidebar.tree.as_mut().unwrap().model;
            *tree = tree_model::Tree::new("/etc".into());
            tree.toggle(0);
            tree.finish(
                "/etc",
                Ok(vec![crate::dirs::Entry {
                    name: "hosts".into(),
                    is_dir: false,
                    ignored: false,
                }]),
            );
            app.commit(if ai { "FileDraft" } else { ": draft " }, cx);
        })
        .unwrap();
    t.click(100., 85., cx);
    files::wait_for_preview(t.handle, cx, |c| assert!(matches!(c, Content::Text(_)))).await;
    let file = point(px(100.), px(85.));
    for cancel in [true, false] {
        t.mouse_gesture(MouseButton::Right, file, file, cx);
        t.handle
            .update(cx, |app, _, _| assert!(app.overlays.context_menu.is_some()))
            .unwrap();
        if cancel {
            t.press("escape", cx);
        } else {
            t.click(145., 105., cx);
        }
        t.handle
            .update(cx, |app, win, _| {
                assert!(app.overlays.context_menu.is_none());
                assert_eq!(app.overlays.preview.is_some(), cancel);
                if !cancel {
                    assert!(app.focus.is_focused(win));
                }
                assert_eq!(app.active(), Some(2));
            })
            .unwrap();
    }
    // A submitted path or a duplicate paste breaks this single draft.
    t.handle
        .update(cx, |app, _, cx| app.commit("tail", cx))
        .unwrap();
    live::until(t.handle, cx, "file inserted into active draft", |app| {
        assert!(!live::screen(&app.tabs[0]).contains("/etc/hosts"));
        assert!(!live::screen(&app.tabs[1]).contains("PREVIEWKEY"));
        let draft = live::screen(&app.tabs[1]);
        if ai {
            assert_eq!(app.tabs[1].agent, Some(Agent::Pi));
            assert_ne!(app.tabs[1].status, Status::Running);
            draft.contains("FileDraft @/etc/hosts tail")
        } else {
            draft.contains(": draft '/etc/hosts' tail")
        }
    })
    .await;
    if !ai {
        t.press("ctrl-u", cx);
    }
}

pub(super) fn status_pixels(window: AnyWindowHandle, cx: &mut AsyncApp) -> Vec<u8> {
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let image = win.render_to_image().unwrap();
            let scale = image.width() as f32 / f32::from(win.viewport_size().width);
            let height = (crate::workspace::geometry::FOOT * scale) as u32;
            image::imageops::crop_imm(
                &image,
                0,
                image.height() - height,
                image.width() / 2,
                height,
            )
            .to_image()
            .into_raw()
        })
        .unwrap()
}

pub(super) fn search_pixels(window: AnyWindowHandle, cx: &mut AsyncApp) -> Vec<u8> {
    window
        .update(cx, |_, win, cx| {
            win.draw(cx).clear(cx);
            let image = win.render_to_image().unwrap();
            let scale = image.width() as f32 / f32::from(win.viewport_size().width);
            // Exclude the adjacent arrow's hover background at 880 px. Without menus in the
            // title bar, macOS has a wider box, and a short name lies left of the center.
            let half = if cfg!(target_os = "macos") { 190. } else { 60. };
            let half = (half * scale) as u32;
            image::imageops::crop_imm(
                &image,
                image.width() / 2 - half,
                (9. * scale) as u32,
                2 * half,
                (20. * scale) as u32,
            )
            .to_image()
            .into_raw()
        })
        .unwrap()
}

pub(super) fn settings_round_trip(t: Desktop, exit: impl FnOnce(&mut AsyncApp), cx: &mut AsyncApp) {
    let handle = t.handle;
    let state = |app: &Workspace, win: &Window| {
        (
            app.sidebar.tree.is_some(),
            app.sidebar.hidden,
            app.pane_area(win).left,
            app.active(),
        )
    };
    let before = handle.update(cx, |app, win, _| state(app, win)).unwrap();
    t.open_settings(cx);
    t.click(90., 182., cx);
    handle
        .update(cx, |app, _, _| {
            assert!(
                app.overlays.preferences.as_ref().unwrap().section
                    == crate::workspace::preferences::page::Section::Fonts
            );
        })
        .unwrap();
    exit(cx);
    handle
        .update(cx, |app, win, _| {
            assert!(app.overlays.preferences.is_none() && app.focus.is_focused(win));
            assert_eq!(state(app, win), before);
        })
        .unwrap();
}
