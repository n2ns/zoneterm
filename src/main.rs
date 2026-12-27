#![cfg_attr(windows, windows_subsystem = "windows")]

#[macro_use]
extern crate zoneterm_engine;

mod desktop;
mod directory_overrides;
mod glyph;
mod history;
mod inbox;
mod keys;
mod notifications;
mod placement;
mod root;
mod screen;
mod scroll;
mod settings;
mod shortcuts;
mod tabs;
mod theme;
mod ui;
mod workspace;
use workspace::Workspace;
use zoneterm_engine::host::Host;

use gpui::Pixels;
use gpui::{App, QuitMode, TitlebarOptions, WindowOptions, prelude::*};
#[cfg(any(test, feature = "window-test"))]
use gpui::{Bounds, WindowBounds};
use session::Session;
use tabs::Tab;
use zoneterm_engine::{Agent, SessionId, Status, cli, colors, dirs, i18n, order, panes, session};

const WINDOW_TITLE: &str = "ZoneTerm";
const APP_ID: &str = "zoneterm";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CloseTarget {
    /// The preview with changes that are not saved.
    Unsaved,
    /// The preview, whose file was changed outside of ZoneTerm since it was read.
    Changed,
    Tab(usize),
    Others(usize),
    Project(usize),
    Window,
}

// The window-test build runs the window test instead of the application.
#[cfg_attr(feature = "window-test", allow(unreachable_code))]
fn main() {
    #[cfg(feature = "window-test")]
    return workspace::window_test::run();
    #[cfg(target_os = "linux")]
    zoneterm_engine::platform::descriptors::keep_private();
    let storage = std::rc::Rc::new(settings::Storage::default());
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            #[cfg(target_os = "macos")]
            ui::app_menu::register(cx);
            #[cfg(target_os = "linux")]
            {
                cx.set_app_identity(APP_ID, WINDOW_TITLE);
                desktop::serve_clipboard(cx);
            }
            // The process can end without closing the window or returning from `run`: when the
            // system ends the session, and always on macOS.
            let quit_storage = storage.clone();
            cx.on_app_quit(move |cx| {
                for window in cx.windows() {
                    if let Some(workspace) = window.downcast::<Workspace>() {
                        workspace
                            .update(cx, |this, win, cx| this.save_window_state(win, cx))
                            .ok();
                    }
                }
                quit_storage.flush();
                async {}
            })
            .detach();
            let (bounds, display_id) = placement::restore(cx);
            #[cfg(windows)]
            let initial = placement::initial_bounds(bounds);
            #[cfg(not(windows))]
            let initial = bounds;
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some(WINDOW_TITLE.into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                window_bounds: Some(initial),
                display_id,
                window_min_size: Some(placement::min_size()),
                // Only Linux reads these two. The desktop entry has the same name as the ID.
                app_id: Some(APP_ID.into()),
                window_decorations: Some(gpui::WindowDecorations::Client),
                // Only X11 uses it. Wayland takes the icon from the desktop entry.
                #[cfg(target_os = "linux")]
                icon: image::load_from_memory(include_bytes!("../assets/zoneterm.png"))
                    .ok()
                    .map(|icon| std::sync::Arc::new(icon.into_rgba8())),
                ..Default::default()
            };
            cx.open_window(options, move |window, cx| {
                #[cfg(windows)]
                if display_id.is_some() {
                    let normal = bounds.get_bounds();
                    if matches!(bounds, gpui::WindowBounds::Maximized(_)) {
                        // GPUI maximizes asynchronously. Once the window reaches the target display,
                        // adjust only the restore bounds to avoid an extra swap chain allocation.
                        window.on_next_frame(move |window, _| placement::apply(window, normal));
                    } else {
                        placement::apply(window, normal);
                    }
                }
                cx.activate(true);
                let mut args = std::env::args().skip(1);
                let host = args.next().map(|name| Host::from_name(&name));
                let directory = args.next();
                cx.new(|cx| Workspace::new(host, directory, storage, window, cx))
            })
            .detach_and_log_err(cx);
        });
}
