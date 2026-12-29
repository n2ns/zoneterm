use super::*;

const SELECTOR: &str = "N2N_WINDOW_CASE";
const COMPLETE: &str = "N2N_WINDOW_CASE_COMPLETE";

pub(super) fn check_mode() {
    assert!(
        std::env::var_os(SELECTOR).is_none()
            || std::env::var_os("N2N_TEST_LIVE").is_none_or(|value| value.is_empty()),
        "Do not combine N2N_WINDOW_CASE with N2N_TEST_LIVE"
    );
}

pub(super) fn completed() {
    use std::io::Write;
    println!("{COMPLETE}");
    std::io::stdout().flush().unwrap();
}

#[derive(Clone, Copy)]
pub(super) enum Case {
    Launch,
    Dialogs,
    Navigation,
    Settings,
    Drag,
    Alerts,
    Projects,
    Grid,
    Focus,
    Clipboard,
    Glyphs,
    Activity,
    Pointer,
    Editing,
    Exit,
}

use Case::*;

const CASES: &[(&str, Case)] = &[
    ("launch", Launch),
    ("dialogs", Dialogs),
    ("navigation", Navigation),
    ("settings", Settings),
    ("drag", Drag),
    ("alerts", Alerts),
    ("projects", Projects),
    ("grid", Grid),
    ("focus", Focus),
    ("clipboard", Clipboard),
    ("glyphs", Glyphs),
    ("activity", Activity),
    ("pointer", Pointer),
    ("editing", Editing),
    ("exit", Exit),
];

/// Each process owns one GPUI event loop. A panic in a window callback can abort
/// that process, so the parent collects exit statuses rather than catching panics.
pub(super) fn select() -> Option<Case> {
    if let Some(name) = std::env::var_os(SELECTOR) {
        let case = CASES
            .iter()
            .find(|(id, _)| name == *id)
            .unwrap_or_else(|| panic!("Unknown {SELECTOR}: {name:?}"));
        return Some(case.1);
    }
    let exe = std::env::current_exe().unwrap();
    let mut failed = Vec::new();
    for &(name, _) in CASES {
        let mut command = std::process::Command::new(&exe);
        #[cfg(test)]
        command.args([
            "--exact",
            "workspace::window_test::wsl_window_switch_and_render",
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ]);
        eprintln!("Window case: {name}");
        let output = command
            .env(SELECTOR, name)
            .stderr(std::process::Stdio::inherit())
            .output()
            .unwrap();
        // A stale libtest filter can return success after running zero tests.
        let ran = String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.ends_with(COMPLETE));
        eprintln!("Window case {name}: {} (completed={ran})", output.status);
        if !ran || !output.status.success() {
            failed.push(name);
        }
    }
    assert!(failed.is_empty(), "Failed window cases: {failed:?}");
    None
}

impl Case {
    pub(super) async fn exercise(self, desktop: Desktop, cx: &mut gpui::AsyncApp) {
        let handle = desktop.handle;
        match self {
            Launch => {
                launch::exercise(desktop, cx).await;
                launch::ssh_hosts(desktop, cx).await;
                launch::lost_ssh_host(desktop, cx).await;
                launch::unchecked_session(desktop, cx).await;
                launch::missing_own_host(desktop, cx);
            }
            Dialogs => {
                dialogs::exercise(desktop, cx).await;
                explorer::scrollbar(desktop, cx).await;
                explorer::other_scrollbars(desktop, cx).await;
            }
            Editing => editing::exercise(desktop, cx).await,
            Navigation => {
                files::drop_image(handle, cx).await;
                two_tabs(desktop, cx);
                session_alerts::search_and_navigation(desktop, cx).await;
                navigation::exercise(desktop, cx).await;
            }
            Settings => {
                two_tabs(desktop, cx);
                settings_page::exercise(desktop, cx).await;
            }
            Drag => {
                two_tabs(desktop, cx);
                dragging::exercise(desktop, cx).await;
                renaming::exercise(desktop, cx);
            }
            Alerts => {
                let single = two_tabs(desktop, cx);
                desktop.drag(
                    point(px(80.), px(152.)),
                    point(px(1020.), px(276.)),
                    Some(2),
                    cx,
                );
                session_alerts::exercise(desktop, cx).await;
                // The close-confirmation checks use the two foreground clients above.
                splits::exercise(desktop, &single, cx).await;
            }
            Projects => {
                two_tabs(desktop, cx);
                handle.update(cx, |app, _, cx| app.close(1, cx)).unwrap();
                compact(desktop, cx).await;
                picker::exercise(desktop, cx).await;
                workspaces::exercise(desktop, cx);
                tab_actions::exercise(desktop, cx).await;
                recent::exercise(desktop, cx).await;
                #[cfg(windows)]
                recent::windows_location(desktop, cx).await;
            }
            Grid => {
                compact(desktop, cx).await;
                grid::exercise(desktop, cx).await;
            }
            Focus => mouse::pointer_and_focus(handle, cx).await,
            Clipboard => mouse::copy_and_paste(handle, cx).await,
            Glyphs => {
                mouse::glyphs(handle, cx).await;
                mouse::decorations(handle, cx).await;
            }
            Activity => activity::exercise(desktop, cx).await,
            Pointer => {
                handle
                    .update(cx, |app, win, cx| app.toggle_sidebar(win, cx))
                    .unwrap();
                mouse::scrolled_back(desktop, cx).await;
                mouse::unreported_presses(desktop, cx).await;
            }
            Exit => exit(desktop, cx).await,
        }
    }
}

async fn compact(t: Desktop, cx: &mut gpui::AsyncApp) {
    fit_viewport(t.window, 880., 540., cx).await;
    t.handle
        .update(cx, |app, win, cx| {
            app.resize_sidebar(px(212.), win);
            cx.notify();
        })
        .unwrap();
    t.window
        .update(cx, |_, win, cx| win.draw(cx).clear(cx))
        .unwrap();
}

fn two_tabs(desktop: Desktop, cx: &mut gpui::AsyncApp) -> Vec<u8> {
    let handle = desktop.handle;
    // Opening a terminal in the same directory should change
    // only the count on the right of the status bar.
    let single = desktop.footer_count(cx);
    desktop.new_shell(cx);
    assert!(single != desktop.footer_count(cx), "终端总数未刷新");
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(app.active(), Some(2));
            assert_eq!(app.tabs[1].agent, None);
            app.begin_edit(cx);
            app.commit("第二个会话", cx);
            app.submit(cx);
            assert_eq!(app.current().unwrap().label(), "第二个会话");
        })
        .unwrap();
    single
}

async fn exit(desktop: Desktop, cx: &mut gpui::AsyncApp) {
    let handle = desktop.handle;
    let (previous, shell) = handle
        .update(cx, |app, _, cx| {
            let previous = app.active().unwrap();
            app.launch_at(app.current().unwrap().cwd.clone(), None, None, cx);
            (previous, app.active().unwrap())
        })
        .unwrap();
    assert_ne!(shell, previous);
    live::until(handle, cx, "shell ready for EOF", |app| {
        live::screen(app.current().unwrap()).contains(*PROMPT)
    })
    .await;
    desktop.press("ctrl-d", cx);
    live::until(handle, cx, "EOF removes only its shell", |app| {
        !app.tabs.contains(shell) && app.tabs.live(previous).is_some()
    })
    .await;
    // The files of a closed workspace go with it.
    handle
        .update(cx, |app, _, cx| {
            assert_eq!(app.directory(), PROJECTS.as_str());
            app.new_in_project("/usr", cx);
            app.open_project_tree(cx);
            assert_eq!(app.directory(), "/usr");
            // The shell went to another folder.
            app.projects.set_directory("/usr/share");
        })
        .unwrap();
    handle
        .update(cx, |app, win, cx| {
            while let Some(index) = app.current_project_index() {
                app.preview_file("/etc/hosts".into(), win, cx);
                assert!(app.overlays.preview.is_some());
                // So does the find bar of its terminal.
                if app.project_roots().count() == 1 {
                    app.close_preview(win, cx);
                    app.activate(app.tabs[0].id, cx);
                    app.run_shortcut(Action::Find, win, cx);
                    assert!(app.overlays.find.is_some());
                }
                app.close_project(index, cx);
                assert!(app.overlays.preview.is_none());
            }
            assert!(app.project_root().is_none());
            assert!(app.overlays.find.is_none());
            assert_eq!(app.directory(), "/usr");
            assert_eq!(app.status_path(), None);
            let tree = app.sidebar.tree.as_ref().unwrap();
            assert_eq!(tree.model.rows.len(), 1);
            assert!(tree.model.rows[0].path.is_empty() && !tree.model.rows[0].loading);
        })
        .unwrap();
    // A new terminal needs a folder.
    desktop.press(shortcut!("n"), cx);
    live::until(handle, cx, "the last opened folder", |app| {
        let picker = app.overlays.picker.as_ref().unwrap();
        assert_eq!(picker.path, "/usr");
        assert!(app.tabs.is_empty() && app.overlays.launcher.is_none());
        app.picker_ready()
    })
    .await;
    desktop.press("escape", cx);
    handle
        .update(cx, |app, _, _| {
            assert!(app.overlays.picker.is_none() && app.tabs.is_empty())
        })
        .unwrap();
}
