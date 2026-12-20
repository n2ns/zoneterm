use super::*;
use crate::*;
use gpui::{
    AnyWindowHandle, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, point,
};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

// The test runs WSL shells on Windows and local shells on macOS.
#[cfg(windows)]
const HOST: &str = "Ubuntu_26";
#[cfg(target_os = "macos")]
const HOST: &str = n2n_terminal::host::LOCAL;
static HOME: LazyLock<String> = LazyLock::new(|| {
    if cfg!(windows) {
        "/home/user".into()
    } else {
        std::env::var("HOME").unwrap()
    }
});
static PROJECTS: LazyLock<String> = LazyLock::new(|| format!("{}/_projects", *HOME));
// macOS links /tmp and /var to /private, and a shell's cwd is the real directory.
const TMP: &str = if cfg!(windows) {
    "/tmp"
} else {
    "/private/tmp"
};
const VAR_TMP: &str = if cfg!(windows) {
    "/var/tmp"
} else {
    "/private/var/tmp"
};
/// How far the title bar tools move right on macOS, which draws no caption buttons there.
const CAPTION: f32 = if cfg!(windows) { 0. } else { 159. };
/// The end of the default prompt: Bash in WSL, zsh on macOS.
const PROMPT: &str = if cfg!(windows) { "$" } else { "%" };
/// An application shortcut, which uses Cmd on macOS. Terminal keys keep Ctrl.
macro_rules! shortcut {
    ($key:literal) => {
        if cfg!(target_os = "macos") {
            concat!("cmd-", $key)
        } else {
            concat!("ctrl-", $key)
        }
    };
}
mod activity;
mod appearance;
mod dragging;
mod explorer;
mod files;
mod fullscreen;
mod grid;
mod harness;
mod live;
mod mouse;
mod navigation;
mod picker;
mod recent;
// Notification clicks are simulated through the Windows tray.
mod session_alerts;
mod settings_page;
mod splits;
mod tab_actions;
mod workspaces;

fn restart_mode() -> Option<(live::restart::Phase, live::Clients)> {
    use live::{FOUR_CLIENTS, OPENCODE_PAIR, restart::Phase};
    match std::env::var("N2N_TEST_LIVE").as_deref() {
        Ok("restart-save") => Some((Phase::Save, &FOUR_CLIENTS)),
        Ok("restart-load") => Some((Phase::Load, &FOUR_CLIENTS)),
        Ok("opencode-save") => Some((Phase::Save, &OPENCODE_PAIR)),
        Ok("opencode-load") => Some((Phase::Load, &OPENCODE_PAIR)),
        _ => None,
    }
}

pub(crate) fn live_enabled() -> bool {
    matches!(
        std::env::var("N2N_TEST_LIVE").as_deref(),
        Ok("1" | "resume-tab" | "file-draft" | "four" | "ime" | "ime-stream")
    ) || restart_mode().is_some()
}

pub(crate) fn isolate_extensions() -> bool {
    live_enabled() && restart_mode().is_none()
}

pub(crate) fn test_config_dir() -> Option<std::path::PathBuf> {
    if let Some((phase, _)) = restart_mode() {
        return Some(phase.directory());
    }
    live_enabled().then(|| std::env::temp_dir().join(format!("n2n-check-{}", std::process::id())))
}

// Windows adjusts nonclient borders across displays.
// Compensate for the measured difference in client size.
async fn fit_viewport(window: AnyWindowHandle, width: f32, height: f32, cx: &mut gpui::AsyncApp) {
    let target = size(px(width), px(height));
    let mut request = target;
    for _ in 0..2 {
        window.update(cx, |_, win, _| win.resize(request)).unwrap();
        cx.background_executor()
            .timer(Duration::from_millis(200))
            .await;
        let actual = window.update(cx, |_, win, _| win.viewport_size()).unwrap();
        if actual == target {
            return;
        }
        request = request + (target - actual);
    }
    panic!("未能将测试客户区调整到 {target:?}");
}

fn assert_split_themes(app: &Workspace, win: &gpui::Window) {
    use crate::theme::{Ink, STRIP, Theme};
    let image = win.render_to_image().unwrap();
    let scale = image.width() as f32 / f32::from(win.viewport_size().width);
    // Sample below the label and tool glyphs, clear of the focus line.
    let y = ((ui::TITLE + ui::HEAD - 4.) * scale) as u32;
    for (id, theme) in [
        (5, Theme::SolarizedLight),
        (3, Theme::SolarizedDark),
        (4, Theme::SolarizedDark),
    ] {
        let bounds = app.tabs.get(id).unwrap().view.bounds;
        let ink = Ink::new(theme, win.appearance());
        let header = if app.tabs.active == Some(id) {
            colors::BACKGROUND
        } else {
            STRIP
        };
        let expected = ink.color(header).to_be_bytes();
        for edge in [bounds.left() + px(32.), bounds.right() - px(8.)] {
            let x = (f32::from(edge) * scale) as u32;
            assert_eq!(
                image.get_pixel(x, y).0[..3],
                expected[1..],
                "tab {id} at {x},{y} with focus on {:?}",
                app.tabs.active
            );
        }
    }
}

#[derive(Clone, Copy)]
struct Desktop {
    handle: gpui::WindowHandle<Workspace>,
    window: AnyWindowHandle,
}

#[test]
#[ignore = "requires a desktop, GPU and Ubuntu_26 on Windows"]
fn wsl_window_switch_and_render() {
    run();
}

/// Runs the window test. macOS opens windows only on the main thread, where libtest never
/// runs a test, so the `window-test` build calls this from `main`.
pub(crate) fn run() {
    // Closing the last window ends the run early with success, so the last step marks the end.
    // macOS exits inside the quit itself, so the check runs in the quit callback.
    static FINISHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx| {
            cx.on_app_quit(|_| {
                assert!(
                    restart_mode().is_some()
                        || live_enabled()
                        || FINISHED.load(std::sync::atomic::Ordering::Relaxed),
                    "the window closed before the test finished"
                );
                async {}
            })
            .detach();
            let display_id = crate::placement::test_display(cx);
            let bounds = Bounds::centered(display_id, size(px(1160.), px(740.)), cx);
            let opening = cx.open_window(
                WindowOptions {
                    focus: matches!(
                        std::env::var("N2N_TEST_LIVE").as_deref(),
                        Ok("ime" | "ime-stream")
                    ),
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    display_id,
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(WINDOW_TITLE.into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |window, cx| {
                    cx.new(|cx| {
                        let app = Workspace::new(
                            Some(HOST.into()),
                            match std::env::var("N2N_TEST_LIVE").as_deref() {
                                Ok("restart-load" | "opencode-load") => None,
                                Ok("1" | "resume-tab" | "file-draft") => Some(HOME.as_str().into()),
                                _ => Some(PROJECTS.as_str().into()),
                            },
                            Default::default(),
                            window,
                            cx,
                        );
                        assert!(app.host.name.is_empty() && app.tabs.is_empty());
                        app
                    })
                },
            );
            cx.spawn(async move |cx| {
                let handle = opening.await.unwrap();
                let window: AnyWindowHandle = handle.into();
                window
                    .update(cx, |_, win, cx| {
                        assert_eq!(
                            win.display(cx).map(|d| d.id()),
                            display_id.or_else(|| cx.primary_display().map(|d| d.id()))
                        );
                    })
                    .unwrap();
                fit_viewport(window, 1160., 740., cx).await;
                if let Some((phase, clients)) = restart_mode() {
                    phase.run(handle, cx, clients).await;
                    return;
                }
                let desktop = Desktop { handle, window };
                let start = Instant::now();
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(50))
                        .await;
                    let ready = handle
                        .update(cx, |app, _, _| {
                            let Some(tab) = app.current() else {
                                return false;
                            };
                            if tab.view.bounds.size.width <= px(300.) {
                                return false;
                            }
                            assert!(!tab.exited);
                            let term = tab.session.grid_lock();
                            term.grid().display_iter().any(|c| !c.c.is_whitespace())
                        })
                        .unwrap();
                    if ready {
                        break;
                    }
                    assert!(start.elapsed().as_secs() < 20, "WSL shell didn't render");
                }
                handle
                    .update(cx, |app, win, cx| {
                        assert_eq!(app.tabs[0].agent, None);
                        assert!(app.sidebar.hidden);
                        assert_eq!(app.pane_area(win).left, 48.);
                        app.toggle_sidebar(win, cx);
                    })
                    .unwrap();
                window
                    .update(cx, |_, win, cx| win.draw(cx).clear(cx))
                    .unwrap();
                desktop.assert_logos(false, false, cx);
                if live_enabled() {
                    live::run(handle, cx).await;
                    return;
                }
                files::drop_image(handle, cx).await;
                // Opening a terminal in the same directory should change
                // only the count on the right of the status bar.
                let single = desktop.footer_count(cx);
                desktop.press(shortcut!("n"), cx);
                assert!(single != desktop.footer_count(cx), "终端总数未刷新");
                handle
                    .update(cx, |app, _, cx| {
                        assert_eq!(app.tabs.len(), 2);
                        assert_eq!(app.tabs.active, Some(2));
                        assert_eq!(app.tabs[1].agent, None);
                        app.begin_edit(cx);
                        app.commit("第二个会话", cx);
                        app.submit(cx);
                        assert_eq!(app.current().unwrap().label(), "第二个会话");
                    })
                    .unwrap();
                session_alerts::search_and_navigation(desktop, cx).await;
                navigation::exercise(desktop, cx).await;
                settings_page::exercise(desktop, cx).await;
                dragging::exercise(desktop, cx).await;
                session_alerts::exercise(desktop, cx).await;
                splits::exercise(desktop, &single, cx).await;
                picker::exercise(desktop, cx).await;
                workspaces::exercise(desktop, cx);
                tab_actions::exercise(desktop, cx).await;
                recent::exercise(desktop, cx);
                grid::exercise(desktop, cx).await;
                activity::exercise(desktop, cx).await;
                mouse::unreported_presses(desktop, cx).await;
                let (previous, shell) = handle
                    .update(cx, |app, _, cx| {
                        let previous = app.tabs.active.unwrap();
                        app.open_at(app.current().unwrap().cwd.clone(), None, cx);
                        (previous, app.tabs.active.unwrap())
                    })
                    .unwrap();
                assert_ne!(shell, previous);
                live::until(handle, cx, "shell ready for EOF", |app| {
                    live::screen(app.current().unwrap()).contains(PROMPT)
                })
                .await;
                desktop.press("ctrl-d", cx);
                live::until(handle, cx, "EOF removes only its shell", |app| {
                    !app.tabs.contains(shell) && app.tabs.live(previous).is_some()
                })
                .await;
                FINISHED.store(true, std::sync::atomic::Ordering::Relaxed);
                handle.update(cx, |_, win, _| win.remove_window()).unwrap();
            })
            .detach();
        });
}
