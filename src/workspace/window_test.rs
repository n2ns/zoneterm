use super::*;
use crate::*;
use gpui::{
    AnyWindowHandle, Keystroke, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PlatformInput, point,
};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

// The test runs WSL shells on Windows and local shells on macOS and Linux.
#[cfg(windows)]
const HOST: &str = "Ubuntu_26";
#[cfg(not(windows))]
const HOST: &str = zoneterm_engine::host::LOCAL;
static HOME: LazyLock<String> = LazyLock::new(|| {
    if cfg!(windows) {
        zoneterm_engine::host::start_directory(&Host::from_name(HOST), None).unwrap()
    } else {
        std::env::var("HOME").unwrap()
    }
});
static PROJECTS: LazyLock<String> = LazyLock::new(|| format!("{}/_projects", *HOME));
// macOS links /tmp and /var to /private, and a shell's cwd is the real directory.
const TMP: &str = if cfg!(target_os = "macos") {
    "/private/tmp"
} else {
    "/tmp"
};
const VAR_TMP: &str = if cfg!(target_os = "macos") {
    "/private/var/tmp"
} else {
    "/var/tmp"
};
/// The end of the default prompt: zsh on macOS, Bash elsewhere, also for root in a container.
static PROMPT: LazyLock<&str> = LazyLock::new(|| {
    if cfg!(target_os = "macos") {
        "%"
    } else if cfg!(target_os = "linux") && *HOME == "/root" {
        "#"
    } else {
        "$"
    }
});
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
mod cases;
mod dialogs;
mod dragging;
mod editing;
mod explorer;
mod files;
mod fullscreen;
mod grid;
mod harness;
mod launch;
mod live;
mod mouse;
mod navigation;
#[cfg(all(test, target_os = "linux"))]
mod offscreen;
mod picker;
mod recent;
mod renaming;
// Notification clicks are simulated through the Windows tray.
pub(crate) mod session_alerts;
mod settings_page;
mod splits;
mod tab_actions;
mod workspaces;

fn restart_mode() -> Option<(live::restart::Phase, live::Clients)> {
    use live::{CODEX_PAIR, FOUR_CLIENTS, OPENCODE_PAIR, restart::Phase};
    match std::env::var("N2N_TEST_LIVE").as_deref() {
        Ok("codex-save") => Some((Phase::Save, &CODEX_PAIR)),
        Ok("codex-load") => Some((Phase::Load, &CODEX_PAIR)),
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
        Ok("launch-default" | "1" | "resume-tab" | "file-draft" | "four" | "ime" | "ime-stream")
    ) || restart_mode().is_some()
}

pub(crate) fn isolate_extensions() -> bool {
    live_enabled() && restart_mode().is_none()
}

pub(crate) fn test_config_dir() -> Option<PathBuf> {
    let dir = match restart_mode() {
        Some((phase, _)) => phase.directory(),
        None if live_enabled() => {
            std::env::temp_dir().join(format!("n2n-check-{}", std::process::id()))
        }
        None => return None,
    };
    remove_at_exit(&dir);
    Some(dir)
}

static TEMPORARY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// Remove `path` when the run ends, whether it passes or fails.
fn remove_at_exit(path: &Path) {
    let mut paths = TEMPORARY.lock().unwrap();
    if !paths.iter().any(|p| p == path) {
        paths.push(path.to_owned());
    }
}

fn remove_temporary() {
    for path in std::mem::take(&mut *TEMPORARY.lock().unwrap()) {
        if restart_mode().is_some_and(|(phase, _)| phase.keeps(&path)) {
            continue;
        }
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        if let Err(error) = removed
            && path.exists()
        {
            eprintln!("Could not remove {}: {error}", path.display());
        }
    }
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

/// A new profile asks about automatic approval and starts nothing before the answer.
async fn first_start(t: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = t.handle;
    let undecided = |app: &Workspace| app.settings.undecided_approvals().next().is_some();
    if !handle
        .update(cx, |app, _, _| {
            assert_eq!(app.overlays.approval, undecided(app));
            app.overlays.approval
        })
        .unwrap()
    {
        return;
    }
    live::until(handle, cx, "the hosts", |app| app.startup.is_some()).await;
    handle
        .update(cx, |app, _, _| {
            assert!(app.tabs.is_empty() && !app.hosts.own().loaded);
            assert!(!app.settings.launch_policy().auto_approves(Agent::Claude));
        })
        .unwrap();
    // The other cases expect the clients to be approved.
    dialogs::answer_approval(t, true, cx);
    handle
        .update(cx, |app, _, _| {
            assert!(!undecided(app) && app.startup.is_none());
            assert!(app.settings.launch_policy().auto_approves(Agent::Claude));
        })
        .unwrap();
}

fn assert_split_themes(app: &Workspace, win: &gpui::Window) {
    use crate::theme::{Ink, STRIP, Theme};
    let image = win.render_to_image().unwrap();
    let scale = image.width() as f32 / f32::from(win.viewport_size().width);
    // Sample below the label and tool glyphs, clear of the focus line.
    let y = ((crate::workspace::geometry::TITLE + crate::workspace::geometry::HEAD - 4.) * scale)
        as u32;
    for (id, theme) in [
        (5, Theme::SolarizedLight),
        (3, Theme::SolarizedDark),
        (4, Theme::SolarizedDark),
    ] {
        let bounds = app.tabs.get(id).unwrap().view.bounds;
        let ink = Ink::new(theme, win.appearance());
        let header = if app.active() == Some(id) {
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
                app.active()
            );
        }
    }
}

impl Workspace {
    fn renaming(&self) -> Option<&str> {
        self.text.edit.as_ref().map(|edit| edit.text.as_str())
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
    // A panic can abort the process, so nothing after it would clean up.
    let report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        report(info);
        remove_temporary();
        // A panic cannot unwind through AppKit. Preserve diagnostics and report a
        // failed child to the suite without opening the macOS crash reporter.
        #[cfg(all(target_os = "macos", feature = "window-test"))]
        std::process::exit(101);
    }));
    cases::check_mode();
    let case = if live_enabled() {
        None
    } else {
        let Some(case) = cases::select() else { return };
        clipboard::isolate();
        Some(case)
    };
    // Closing the last window ends the run early with success, so the last step marks the end.
    // macOS exits inside the quit itself, so the check runs in the quit callback.
    static FINISHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    #[cfg(all(test, target_os = "linux"))]
    let application = offscreen::application();
    #[cfg(not(all(test, target_os = "linux")))]
    let application = gpui_platform::application();
    application
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            cx.on_app_quit(|_| {
                assert!(
                    restart_mode().is_some()
                        || live_enabled()
                        || FINISHED.load(std::sync::atomic::Ordering::Relaxed),
                    "the window closed before the test finished"
                );
                remove_temporary();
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
                            Some(Host::from_name(HOST)),
                            match std::env::var("N2N_TEST_LIVE").as_deref() {
                                Ok("restart-load" | "opencode-load" | "codex-load") => None,
                                Ok("launch-default" | "1" | "resume-tab" | "file-draft") => {
                                    Some(HOME.as_str().into())
                                }
                                _ => Some(PROJECTS.as_str().into()),
                            },
                            Default::default(),
                            window,
                            cx,
                        );
                        assert!(app.hosts.current().id.is_unknown() && app.tabs.is_empty());
                        app
                    })
                },
            );
            cx.spawn(async move |cx| {
                let handle = opening.await.unwrap();
                let window: AnyWindowHandle = handle.into();
                let start = Instant::now();
                loop {
                    let (expected, shown) = window
                        .update(cx, |_, win, cx| {
                            (
                                display_id.or_else(|| cx.primary_display().map(|d| d.id())),
                                win.display(cx).map(|d| d.id()),
                            )
                        })
                        .unwrap();
                    // Wayland names no primary display. With several, it tells which one shows
                    // the window only after the first frame.
                    if shown.is_some() && (expected.is_none() || shown == expected) {
                        break;
                    }
                    assert!(
                        shown.is_none() && start.elapsed().as_secs() < 5,
                        "expected display {expected:?}, got {shown:?}"
                    );
                    cx.background_executor()
                        .timer(Duration::from_millis(20))
                        .await;
                }
                fit_viewport(window, 1160., 740., cx).await;
                first_start(Desktop { handle, window }, cx).await;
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
                if std::env::var("N2N_TEST_LIVE").as_deref() == Ok("launch-default") {
                    launch::live_agent(desktop, cx).await;
                } else if live_enabled() {
                    live::run(handle, cx).await;
                    return;
                } else {
                    case.unwrap().exercise(desktop, cx).await;
                }
                cases::completed();
                FINISHED.store(true, std::sync::atomic::Ordering::Relaxed);
                handle.update(cx, |_, win, _| win.remove_window()).unwrap();
            })
            .detach();
        });
}
