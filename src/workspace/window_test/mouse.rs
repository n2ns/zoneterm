use super::*;
use alacritty_terminal::{
    grid::{Dimensions, Scroll},
    index::{Column, Line},
    term::TermMode,
};
use gpui::WindowHandle;

fn screen(app: &Workspace) -> String {
    screen_of(app, app.active().unwrap())
}

/// The screen with soft-wrapped output joined, for counting reports.
fn flat(app: &Workspace) -> String {
    screen(app).lines().map(str::trim_end).collect()
}

fn screen_of(app: &Workspace, id: usize) -> String {
    let term = app.tabs.get(id).unwrap().session.grid_lock();
    let grid = term.grid();
    let mut text = String::new();
    for line in 0..grid.screen_lines() as i32 {
        for column in 0..grid.columns() {
            text.push(grid[Line(line)][Column(column)].c);
        }
        text.push('\n');
    }
    text
}

/// This process owns the reporting PTY until its window closes.
pub(super) async fn pointer_and_focus(handle: WindowHandle<Workspace>, cx: &mut gpui::AsyncApp) {
    let window: AnyWindowHandle = handle.into();
    handle
        .update(cx, |app, _, cx| app.open(TMP.into(), cx))
        .unwrap();
    let wait = async |cx: &mut gpui::AsyncApp, what: &str, done: &dyn Fn(&Workspace) -> bool| {
        let start = Instant::now();
        // Draw each round: rendering drives focus reports.
        while {
            window
                .update(cx, |_, win, cx| win.draw(cx).clear(cx))
                .unwrap();
            !handle.update(cx, |app, _, _| done(app)).unwrap()
        } {
            assert!(start.elapsed().as_secs() < 15, "timed out: {what}");
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
    };
    wait(cx, "shell prompt", &|app| screen(app).contains(*PROMPT)).await;
    let (area, cell_w, cell_h) = handle
        .update(cx, |app, _, _| {
            let tab = app.current().unwrap();
            (tab.view.bounds, app.metrics.cell_w, app.metrics.cell_h)
        })
        .unwrap();
    let at = |column: f32, row: f32| {
        area.origin + point(px(cell_w * (column + 0.5)), px(cell_h * (row + 0.5)))
    };
    let event = |input: PlatformInput, cx: &mut gpui::AsyncApp| {
        window
            .update(cx, |_, win, cx| {
                win.dispatch_event(input, cx);
                win.draw(cx).clear(cx);
            })
            .unwrap();
    };
    // A selection keeps following the pointer above the pane.
    event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: at(6., 3.),
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    for position in [at(12., 3.), point(area.left() + px(cell_w * 4.), px(6.))] {
        event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            cx,
        );
    }
    handle
        .update(cx, |app, _, _| {
            let term = app.current().unwrap().session.grid_lock();
            let range = term.selection.as_ref().unwrap().to_range(&*term).unwrap();
            assert_eq!(
                range.start.line,
                Line(0),
                "selection stopped at the pane edge"
            );
        })
        .unwrap();
    event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: point(area.left() + px(cell_w * 4.), px(6.)),
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    // Motion inside one cell is reported once.
    handle
        .update(cx, |app, _, _| {
            app.active_session()
                .unwrap()
                .input(b" clear; printf '\\e[?1003h\\e[?1006h'; cat -v\r".to_vec())
        })
        .unwrap();
    wait(cx, "motion reporting", &|app| {
        let term = app.current().unwrap().session.grid_lock();
        term.mode().contains(TermMode::MOUSE_MOTION)
    })
    .await;
    let center = at(8., 10.);
    for position in [center, center + point(px(1.), px(1.)), center] {
        event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
            cx,
        );
    }
    wait(cx, "first report", &|app| screen(app).contains("[<35;")).await;
    cx.background_executor()
        .timer(Duration::from_millis(500))
        .await;
    handle
        .update(cx, |app, _, _| {
            let reports = flat(app).matches("[<35;").count();
            assert_eq!(reports, 1, "{}", screen(app));
        })
        .unwrap();
    // Moving to another cell reports again.
    event(
        PlatformInput::MouseMove(MouseMoveEvent {
            position: at(9., 10.),
            ..Default::default()
        }),
        cx,
    );
    wait(cx, "report in the next cell", &|app| {
        flat(app).matches("[<35;").count() == 2
    })
    .await;
    let restart = async |cx: &mut gpui::AsyncApp, command: &'static [u8]| {
        handle
            .update(cx, |app, _, _| {
                app.active_session().unwrap().input(b"\x03".to_vec())
            })
            .unwrap();
        wait(cx, "prompt after ^C", &|app| {
            let text = screen(app);
            text.contains("^C") && text.trim_end().ends_with(*PROMPT)
        })
        .await;
        handle
            .update(cx, |app, _, _| {
                app.active_session().unwrap().input(command.to_vec())
            })
            .unwrap();
    };
    // A button drag (1002) reports motion only when the cell changes, counting
    // from the pressed cell.
    restart(cx, b" clear; printf '\\e[?1003l\\e[?1002h'; cat -v\r").await;
    wait(cx, "drag reporting", &|app| {
        let term = app.current().unwrap().session.grid_lock();
        term.mode().contains(TermMode::MOUSE_DRAG) && !term.mode().contains(TermMode::MOUSE_MOTION)
    })
    .await;
    event(
        PlatformInput::MouseDown(MouseDownEvent {
            button: MouseButton::Left,
            position: center,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    for position in [center + point(px(1.), px(1.)), at(9., 10.)] {
        event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            }),
            cx,
        );
    }
    event(
        PlatformInput::MouseUp(MouseUpEvent {
            button: MouseButton::Left,
            position: at(9., 10.),
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    wait(cx, "release report", &|app| {
        flat(app).contains("[<0;10;11m")
    })
    .await;
    handle
        .update(cx, |app, _, _| {
            let reports = flat(app).matches("[<32;").count();
            assert_eq!(reports, 1, "{}", screen(app));
        })
        .unwrap();
    restart(cx, b" clear; printf '\\e[?1002l\\e[?1004h'; cat -v\r").await;
    // AppKit makes the window key asynchronously and does not activate its application.
    window
        .update(cx, |_, win, _cx| {
            #[cfg(target_os = "macos")]
            _cx.activate(true);
            win.activate_window();
        })
        .unwrap();
    wait(cx, "native window activation", &|app| {
        app.terminal_focus.active
            && app.active().is_some()
            && app.terminal_focus.reported == app.active()
    })
    .await;
    wait(cx, "focus reporting", &|app| {
        let term = app.current().unwrap().session.grid_lock();
        term.mode().contains(TermMode::FOCUS_IN_OUT) && !term.mode().contains(TermMode::MOUSE_DRAG)
    })
    .await;
    let first = handle
        .update(cx, |app, _, cx| {
            let first = app.active().unwrap();
            app.launch_at(TMP.into(), None, None, cx);
            first
        })
        .unwrap();
    wait(cx, "focus out", &|app| {
        screen_of(app, first).contains("^[[O")
    })
    .await;
    handle
        .update(cx, |app, _, cx| app.activate(first, cx))
        .unwrap();
    wait(cx, "focus in", &|app| {
        screen_of(app, first).contains("^[[O^[[I")
    })
    .await;
    handle
        .update(cx, |app, win, cx| {
            use gpui::EntityInputHandler;
            let other = app.tabs.iter().find(|tab| tab.id != first).unwrap().id;
            app.activate(other, cx);
            app.replace_and_mark_text_in_range(None, "pin", None, win, cx);
            app.activate(first, cx);
            app.replace_text_in_range(None, "STALE_IME", win, cx);
            app.begin_edit(cx);
            app.replace_and_mark_text_in_range(None, "ming", None, win, cx);
            app.submit(cx);
            assert!(app.text.edit.is_some());
            app.replace_text_in_range(None, "名字", win, cx);
            app.submit(cx);
            assert_eq!(app.current().unwrap().name.as_deref(), Some("名字"));
            app.replace_text_in_range(None, "FRESH_IME", win, cx);
        })
        .unwrap();
    wait(cx, "fresh input after a delayed IME result", &|app| {
        screen(app).contains("FRESH_IME")
    })
    .await;
    handle
        .update(cx, |app, _, _| {
            assert!(!screen(app).contains("STALE_IME"));
            assert!(!screen(app).contains("名字"));
        })
        .unwrap();
}

/// Right-click always pastes. Copy on select belongs to ZoneTerm only while no program reports the mouse.
pub(super) async fn copy_and_paste(handle: WindowHandle<Workspace>, cx: &mut gpui::AsyncApp) {
    use gpui::Modifiers;
    let window: AnyWindowHandle = handle.into();
    let wait = async |cx: &mut gpui::AsyncApp, what: &str, done: &dyn Fn(&Workspace) -> bool| {
        let start = Instant::now();
        while {
            window
                .update(cx, |_, win, cx| win.draw(cx).clear(cx))
                .unwrap();
            !handle.update(cx, |app, _, _| done(app)).unwrap()
        } {
            if start.elapsed().as_secs() >= 15 {
                let text = handle.update(cx, |app, _, _| screen(app)).unwrap();
                panic!("timed out: {what}\n{text}");
            }
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
    };
    let input = |text: &str, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                app.active_session()
                    .unwrap()
                    .input(text.as_bytes().to_vec())
            })
            .unwrap();
    };
    let set = |text: &str, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |_, _, cx| clipboard::write(cx, text.into()))
            .unwrap();
    };
    let clipboard =
        |cx: &mut gpui::AsyncApp| handle.update(cx, |_, _, cx| clipboard::read(cx)).unwrap();
    let event = |input: PlatformInput, cx: &mut gpui::AsyncApp| {
        window
            .update(cx, |_, win, cx| {
                win.dispatch_event(input, cx);
                win.draw(cx).clear(cx);
            })
            .unwrap();
    };
    let at = |cx: &mut gpui::AsyncApp, word: &str| {
        handle
            .update(cx, |app, _, _| {
                let tab = app.current().unwrap();
                let (row, column) = screen(app)
                    .lines()
                    .enumerate()
                    .find_map(|(row, line)| {
                        line.find(word).map(|i| (row, line[..i].chars().count()))
                    })
                    .unwrap();
                // A selection starts on the left half of the first cell and ends on the right
                // half of the last.
                let cell = |c: f32| {
                    tab.view.bounds.origin
                        + point(
                            px(app.metrics.cell_w * c),
                            px(app.metrics.cell_h * (row as f32 + 0.5)),
                        )
                };
                let end = column + word.chars().count();
                (cell(column as f32 + 0.25), cell(end as f32 - 0.25))
            })
            .unwrap()
    };
    let drag = |from, to, button, modifiers, cx: &mut gpui::AsyncApp| {
        event(
            PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: from,
                modifiers,
                click_count: 1,
                ..Default::default()
            }),
            cx,
        );
        if from != to {
            event(
                PlatformInput::MouseMove(MouseMoveEvent {
                    position: to,
                    pressed_button: Some(button),
                    modifiers,
                }),
                cx,
            );
        }
        event(
            PlatformInput::MouseUp(MouseUpEvent {
                button,
                position: to,
                modifiers,
                click_count: 1,
            }),
            cx,
        );
    };
    let none = Modifiers::default();
    wait(cx, "shell prompt", &|app| screen(app).contains(*PROMPT)).await;
    input(
        " printf '\\e[?1004l\\e[?1003l\\e[?1006l'; clear; echo COPYME_N2N tail\r",
        cx,
    );
    wait(cx, "text to copy", &|app| {
        screen(app).lines().any(|l| l.starts_with("COPYME_N2N"))
    })
    .await;
    let (first, last) = at(cx, "COPYME_N2N");
    set("sentinel", cx);
    drag(first, first, MouseButton::Left, none, cx);
    assert_eq!(clipboard(cx).as_deref(), Some("sentinel"), "a click copied");
    drag(first, last, MouseButton::Left, none, cx);
    assert_eq!(
        clipboard(cx).as_deref(),
        Some("COPYME_N2N"),
        "selection copy"
    );

    // Right-click pastes at the prompt.
    set("PASTED_N2N", cx);
    let (_, prompt) = at(cx, *PROMPT);
    drag(prompt, prompt, MouseButton::Right, none, cx);
    wait(cx, "right-click paste", &|app| {
        screen(app).contains("PASTED_N2N")
    })
    .await;
    // The paste is bracketed when the program asks for it.
    input(
        "\x15 clear; echo BRACKET_N2N; printf '\\e[?2004h'; cat -v\r",
        cx,
    );
    // Readline asks for bracketed paste at the prompt and drops it before running a command,
    // so once the output shows, the mode is the one printf set.
    wait(cx, "bracketed paste mode", &|app| {
        screen(app).lines().any(|l| l.starts_with("BRACKET_N2N"))
            && app
                .current()
                .unwrap()
                .session
                .grid_lock()
                .mode()
                .contains(TermMode::BRACKETED_PASTE)
    })
    .await;
    let (_, inside) = at(cx, "BRACKET_N2N");
    drag(inside, inside, MouseButton::Right, none, cx);
    wait(cx, "bracketed right-click paste", &|app| {
        flat(app).contains("^[[200~PASTED_N2N^[[201~")
    })
    .await;
    input("\x03", cx);
    wait(cx, "prompt after cat", &|app| {
        screen(app)
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .is_some_and(|l| l.trim_end().ends_with(*PROMPT))
    })
    .await;

    // A program that reports the mouse copies itself, but ZoneTerm still pastes on right-click.
    input(
        "\x15 clear; echo COPYME_N2N tail; printf '\\e[?1000h\\e[?1006h'; cat -v\r",
        cx,
    );
    wait(cx, "mouse reporting", &|app| {
        app.current()
            .unwrap()
            .session
            .grid_lock()
            .mode()
            .contains(TermMode::MOUSE_REPORT_CLICK)
    })
    .await;
    let (first, last) = at(cx, "COPYME_N2N");
    set("sentinel", cx);
    for modifiers in [none, Modifiers::shift()] {
        drag(first, last, MouseButton::Left, modifiers, cx);
        drag(last, last, MouseButton::Right, modifiers, cx);
    }
    // Later input arrives after any paste, so the marker shows every earlier echo.
    input("MARK_N2N", cx);
    wait(cx, "input after the presses", &|app| {
        flat(app).contains("MARK_N2N")
    })
    .await;
    handle
        .update(cx, |app, _, _| {
            let presses = flat(app)
                .split("^[[<2;")
                .skip(1)
                .filter(|report| report.split('^').next().is_some_and(|r| r.ends_with('M')))
                .count();
            assert_eq!(presses, 0, "{}", screen(app));
            assert_eq!(flat(app).matches("sentinel").count(), 2, "{}", screen(app));
        })
        .unwrap();
    assert_eq!(
        clipboard(cx).as_deref(),
        Some("sentinel"),
        "mouse mode copy"
    );
    input("\x03", cx);
    wait(cx, "prompt after cat", &|app| {
        screen(app)
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .is_some_and(|l| l.trim_end().ends_with(*PROMPT))
    })
    .await;
    input(" printf '\\e[?1000l\\e[?1006l'; clear\r", cx);
    wait(cx, "mouse reporting off", &|app| {
        !app.current()
            .unwrap()
            .session
            .grid_lock()
            .mode()
            .intersects(TermMode::MOUSE_MODE)
    })
    .await;

    // Programs copy with OSC 52. They read the clipboard only if the user allows it.
    set("sentinel", cx);
    input(
        " printf '\\e]52;c;%s\\a' $(printf OSC52_N2N | base64)\r",
        cx,
    );
    let start = Instant::now();
    while clipboard(cx).as_deref() != Some("OSC52_N2N") {
        assert!(
            start.elapsed().as_secs() < 15,
            "OSC 52 copy: {:?}",
            clipboard(cx)
        );
        window
            .update(cx, |_, win, cx| win.draw(cx).clear(cx))
            .unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    set("READ_N2N", cx);
    // The reply ends with BEL. Print it without the leading ESC.
    let read = " clear; printf '\\e]52;c;?\\a'; read -rs -t 2 -d $'\\a' r; echo \"R=${r:1}\"\r";
    input(read, cx);
    wait(cx, "no OSC 52 read", &|app| {
        screen(app).lines().any(|line| line.trim_end() == "R=")
    })
    .await;
    handle
        .update(cx, |app, _, cx| {
            app.toggle_clipboard_read(cx);
            assert!(!app.current().unwrap().launch_policy.clipboard_read);
            let root = app.project_root().unwrap().to_owned();
            app.launch_in_project(root, TMP.into(), None, None, cx);
            assert!(app.current().unwrap().launch_policy.clipboard_read);
        })
        .unwrap();
    wait(cx, "prompt of the new terminal", &|app| {
        screen(app).contains(*PROMPT)
    })
    .await;
    input(read, cx);
    // base64 of READ_N2N.
    wait(cx, "OSC 52 read", &|app| {
        screen(app).contains("R=]52;c;UkVBRF9OMk4=")
    })
    .await;

    input(" clear\r", cx);
}

pub(super) async fn glyphs(handle: WindowHandle<Workspace>, cx: &mut gpui::AsyncApp) {
    live::until(handle, cx, "shell prompt", |app| {
        screen(app).contains(*PROMPT)
    })
    .await;
    handle
        .update(cx, |app, _, _| {
            app.active_session().unwrap().input(
                b" clear; printf 'GLYPH_N2N A\\xe2\\x8f\\xb5 \\xe0\\xb8\\x81\\xe0\\xb8\\xb5Z\\n'\r"
                    .to_vec(),
            );
        })
        .unwrap();
    let row = |app: &Workspace| {
        screen(app)
            .lines()
            .position(|line| line.starts_with("GLYPH_N2N A\u{23f5}"))
    };
    live::until(handle, cx, "fallback glyph", |app| {
        row(app).is_some_and(|row| {
            let frame = &app.current().unwrap().view.frame;
            frame.painted_char(row, 11) == Some('\u{23f5}')
                && frame.painted_char(row, 14) == Some('Z')
        })
    })
    .await;
    handle
        .update(cx, |app, win, _| {
            let frame = &app.current().unwrap().view.frame;
            let row = row(app).unwrap();
            let text = frame.painted_font_size(row, 0);
            assert_eq!(frame.painted_font_size(row, 11), text, "U+23F5");
            // The fallback advance may fit Cascadia Mono but exceed a Consolas cell.
            let cluster = "\u{0e01}\u{0e35}";
            let size = text.unwrap();
            let cell = px(app.metrics.cell_w);
            let natural = win.text_system().shape_line(
                cluster.into(),
                size,
                &[gpui::TextRun {
                    len: cluster.len(),
                    font: crate::settings::FontTarget::Terminal.font(app.settings()),
                    ..Default::default()
                }],
                None,
            );
            let (offset, thai) = frame.painted_glyphs(row, 13, app.metrics.cell_w).unwrap();
            assert_eq!(thai.len, cluster.len());
            assert_eq!(frame.painted_char(row, 14), Some('Z'));
            let expected = size * (cell / natural.width).min(1.);
            assert_eq!(thai.font_size, expected, "Thai");
            assert!(
                offset >= px(-0.01) && offset + thai.width <= cell + px(0.01),
                "Thai advance {:?} at {offset:?} outside its {cell:?} cell",
                thai.width
            );
            let (x, line) = frame.painted_glyphs(row, 11, app.metrics.cell_w).unwrap();
            let run = &line.runs[0];
            let glyph = run.glyphs.iter().next().unwrap();
            let ink = win
                .text_system()
                .typographic_bounds(run.font_id, line.font_size, '\u{23f5}')
                .unwrap();
            let left = x + glyph.position.x + ink.origin.x;
            let right = left + ink.size.width;
            assert!(
                left >= px(-0.01) && right <= cell + px(0.01),
                "U+23F5 ink {left:?}..{right:?} outside its {cell:?} cell"
            );
        })
        .unwrap();
}

/// Underlines and strikethroughs span their cells, not the narrower glyph advances.
pub(super) async fn decorations(handle: WindowHandle<Workspace>, cx: &mut gpui::AsyncApp) {
    // One red row for each case, with its width in cells.
    let rows = [
        ("4", "decorated-by-forty-columns-of-plain-text", 40.),
        ("9", "decorated-by-forty-columns-of-plain-text", 40.),
        ("4", "\u{4e2d}", 2.),
        ("9", "\u{4e2d}", 2.),
    ];
    let mut command = String::from(" clear; printf '");
    for (code, text, _) in rows {
        command += &format!("\\e[31;{code}m{text}\\e[0m\\n");
    }
    command += "DECORATED_N2N\\n'\r";
    handle
        .update(cx, |app, _, _| {
            app.active_session().unwrap().input(command.into_bytes());
        })
        .unwrap();
    live::until(handle, cx, "decorated text", |app| {
        let frame = &app.current().unwrap().view.frame;
        screen(app)
            .lines()
            .nth(4)
            .is_some_and(|line| line.starts_with("DECORATED_N2N"))
            && frame.painted_char(4, 0) == Some('D')
    })
    .await;
    handle
        .update(cx, |app, win, _| {
            let image = win.render_to_image().unwrap();
            let scale = image.width() as f32 / f32::from(win.viewport_size().width);
            let area = app.current().unwrap().view.bounds;
            let left = f32::from(area.left()) * scale;
            for (row, (code, text, cells)) in rows.into_iter().enumerate() {
                let top = f32::from(area.top()) + app.metrics.cell_h * row as f32;
                let bottom = top + app.metrics.cell_h;
                // The decoration is the longest unbroken line, and it starts at the first cell.
                let drawn = ((top * scale) as u32..(bottom * scale) as u32)
                    .map(|y| {
                        (left.round() as u32..image.width())
                            .take_while(|&x| {
                                let [r, g, _, _] = image.get_pixel(x, y).0;
                                r.saturating_sub(g) > 60
                            })
                            .count()
                    })
                    .max()
                    .unwrap() as f32
                    / scale;
                let expected = cells * app.metrics.cell_w;
                assert!(
                    (drawn - expected).abs() < 1.1,
                    "SGR {code} under {text}: {drawn} of {expected}"
                );
            }
        })
        .unwrap();
}

/// Composing in the IME returns to the prompt, and paging still works after the shell exits.
pub(super) async fn scrolled_back(t: Desktop, cx: &mut gpui::AsyncApp) {
    use gpui::EntityInputHandler;
    let handle = t.handle;
    let offset = |app: &Workspace| {
        let term = app.current().unwrap().session.grid_lock();
        term.grid().display_offset()
    };
    handle
        .update(cx, |app, _, _| {
            app.active_session()
                .unwrap()
                .input(b" clear; seq 300; echo SCROLLED_N2N\r".to_vec());
        })
        .unwrap();
    live::until(handle, cx, "scrollback", |app| {
        screen(app).contains("\nSCROLLED_N2N") && screen(app).contains(*PROMPT)
    })
    .await;
    t.press("shift-pageup", cx);
    handle
        .update(cx, |app, win, cx| {
            assert_ne!(offset(app), 0);
            app.replace_and_mark_text_in_range(None, "pin", None, win, cx);
            assert_eq!(offset(app), 0, "composing left the prompt out of view");
            app.unmark_text(win, cx);
            app.current_mut().unwrap().exited = true;
        })
        .unwrap();
    t.press("shift-pageup", cx);
    handle
        .update(cx, |app, _, _| {
            assert_ne!(offset(app), 0, "paging after the shell exited");
            let tab = app.current_mut().unwrap();
            tab.exited = false;
            tab.session.scroll_display(Scroll::Bottom);
            // The program draws below the output above.
            let program = " printf '\\e[?1000h\\e[?1006h'; cat -v\r";
            tab.session.input(program.as_bytes().to_vec());
        })
        .unwrap();
    live::until(handle, cx, "mouse reporting", |app| {
        let term = app.current().unwrap().session.grid_lock();
        term.mode().contains(TermMode::MOUSE_REPORT_CLICK)
    })
    .await;
    // The program gets the row on its own screen, and nothing about the history above it.
    let row = |row: f32, cx: &mut gpui::AsyncApp| {
        handle
            .update(cx, |app, _, _| {
                let bounds = app.current().unwrap().view.bounds;
                let cell = point(px(app.metrics.cell_w * 2.5), px(app.metrics.cell_h * row));
                bounds.origin + cell
            })
            .unwrap()
    };
    let wheel = |position, lines, shift, cx: &mut gpui::AsyncApp| {
        let wheel = gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Lines(point(0., lines)),
            modifiers: gpui::Modifiers {
                shift,
                ..Default::default()
            },
            ..Default::default()
        };
        t.window
            .update(cx, |_, win, cx| {
                win.dispatch_event(PlatformInput::Scroll(wheel), cx);
                win.draw(cx).clear(cx);
            })
            .unwrap();
    };
    let position = row(1.5, cx);
    wheel(position, 5., true, cx);
    t.gesture(position, position, cx);
    wheel(position, 1., false, cx);
    handle
        .update(cx, |app, _, _| assert_eq!(offset(app), 6))
        .unwrap();
    let position = row(10.5, cx);
    t.gesture(position, position, cx);
    live::until(handle, cx, "the reports", |app| flat(app).contains("m")).await;
    handle
        .update(cx, |app, _, _| {
            let text = flat(app);
            let reports = &text[text.rfind("cat -v").unwrap() + 6..];
            assert_eq!(reports.trim(), "^[[<0;3;5M^[[<0;3;5m");
            let tab = app.current().unwrap();
            tab.session.input(b"\x03".to_vec());
        })
        .unwrap();
    live::until(handle, cx, "the prompt", |app| {
        flat(app).trim_end().ends_with(*PROMPT)
    })
    .await;
    handle
        .update(cx, |app, _, _| {
            let end = b" printf '\\e[?1000l\\e[?1006l'; clear\r";
            app.current().unwrap().session.input(end.to_vec());
        })
        .unwrap();
    live::until(handle, cx, "the end of the reports", |app| {
        let term = app.current().unwrap().session.grid_lock();
        !term.mode().contains(TermMode::MOUSE_REPORT_CLICK)
    })
    .await;
}

/// Presses that a program reporting the mouse never sees: one beyond X10's columns, which still
/// selects and focuses its pane, and Ctrl+click on a link. Neither sends a release.
pub(super) async fn unreported_presses(t: Desktop, cx: &mut gpui::AsyncApp) {
    use gpui::Modifiers;
    let (handle, window) = (t.handle, t.window);
    let font = handle
        .update(cx, |app, _, cx| {
            let font = app.settings.terminal_size;
            app.zoom_terminal(-40, cx);
            let upper = app.active().unwrap();
            app.split_with(upper, true, None, cx);
            font
        })
        .unwrap();
    super::fit_viewport(window, 1500., 740., cx).await;
    let (upper, lower) = handle
        .update(cx, |app, _, _| (app.panes()[0], app.active().unwrap()))
        .unwrap();
    assert_ne!(upper, lower);
    live::until(handle, cx, "two shells", |app| {
        [upper, lower]
            .iter()
            .all(|&id| live::screen(app.tabs.get(id).unwrap()).contains(*PROMPT))
    })
    .await;
    // X10 encodes columns up to 223. The default encoding is X10 without SGR or UTF-8.
    let link = "https://example.com/N2N";
    handle
        .update(cx, |app, _, _| {
            let tab = app.tabs.get(upper).unwrap();
            assert!(tab.session.grid_lock().columns() > 224, "pane too narrow");
            tab.session
                .input(format!(" clear; echo {link}; printf '\\e[?1000h'; cat -v\r").into_bytes());
        })
        .unwrap();
    live::until(handle, cx, "X10 mouse reporting", |app| {
        app.tabs
            .get(upper)
            .unwrap()
            .session
            .grid_lock()
            .mode()
            .contains(TermMode::MOUSE_REPORT_CLICK)
    })
    .await;
    let click = |position, modifiers, cx: &mut gpui::AsyncApp| {
        for input in [
            PlatformInput::MouseDown(MouseDownEvent {
                button: MouseButton::Left,
                position,
                modifiers,
                click_count: 1,
                ..Default::default()
            }),
            // The link opens only on a Ctrl release.
            PlatformInput::MouseUp(MouseUpEvent {
                button: MouseButton::Left,
                position,
                modifiers: Modifiers::default(),
                click_count: 1,
            }),
        ] {
            window
                .update(cx, |_, win, cx| {
                    win.dispatch_event(input, cx);
                    win.draw(cx).clear(cx);
                })
                .unwrap();
        }
    };
    let (far, on_link, near) = handle
        .update(cx, |app, _, _| {
            let bounds = app.tabs.get(upper).unwrap().view.bounds;
            let row = |row: f32| px(app.metrics.cell_h * (row + 0.5));
            (
                bounds.origin + point(bounds.size.width - px(app.metrics.cell_w), row(3.)),
                bounds.origin + point(px(app.metrics.cell_w * 3.5), row(0.)),
                bounds.origin + point(px(app.metrics.cell_w * 2.5), row(3.)),
            )
        })
        .unwrap();
    click(far, Modifiers::default(), cx);
    handle
        .update(cx, |app, win, _| {
            assert_eq!(app.active(), Some(upper));
            assert!(app.focus.is_focused(win));
        })
        .unwrap();
    let link_key = handle
        .update(cx, |_, _, cx| Modifiers::secondary_key(cx))
        .unwrap();
    click(on_link, link_key, cx);
    // A press in range is reported with its release. Input reaches the program in order,
    // so these are the only reports.
    click(near, Modifiers::default(), cx);
    live::until(handle, cx, "reported press and release", |app| {
        flat(app).matches("^[[M").count() >= 2
    })
    .await;
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(flat(app).matches("^[[M").count(), 2, "{}", screen(app));
            let tab = app.tabs.get(upper).unwrap();
            tab.session
                .input(b"\x03 printf '\\e[?1000l'; clear\r".to_vec());
            app.close(lower, cx);
        })
        .unwrap();
    live::until(handle, cx, "lower shell closed", |app| {
        !app.tabs.contains(lower)
    })
    .await;
    handle
        .update(cx, |app, _, cx| {
            let delta = font as i32 - app.settings.terminal_size as i32;
            app.zoom_terminal(delta, cx);
        })
        .unwrap();
    super::fit_viewport(window, 1160., 740., cx).await;
}
