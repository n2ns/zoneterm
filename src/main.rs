#![cfg_attr(windows, windows_subsystem = "windows")]

#[macro_use]
extern crate n2n_terminal;

mod desktop;
mod glyph;
mod history;
mod inbox;
mod keys;
mod notifications;
mod placement;
mod screen;
mod settings;
mod shortcuts;
mod tabs;
mod theme;
mod ui;
mod workspace;
use workspace::Workspace;

use gpui::Pixels;
use gpui::{App, QuitMode, TitlebarOptions, WindowOptions, prelude::*};
#[cfg(any(test, feature = "window-test"))]
use gpui::{Bounds, WindowBounds};
use n2n_terminal::{Agent, SessionId, Status, cli, colors, dirs, i18n, order, panes, session};
use session::Session;
use tabs::Tab;

const WINDOW_TITLE: &str = "N2N Terminal";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CloseTarget {
    Tab(usize),
    Others(usize),
    Project(usize),
    Window,
}

// The window-test build runs the window test instead of the application.
#[cfg_attr(feature = "window-test", allow(unreachable_code))]
fn main() {
    // Launch shells run helper commands through N2N, as n2n-server does in WSL.
    #[cfg(target_os = "macos")]
    if let [_, flag, command] = &std::env::args().collect::<Vec<_>>()[..]
        && flag == "--n2n-helper"
    {
        std::process::exit(n2n_server::helper(command));
    }
    #[cfg(feature = "window-test")]
    return workspace::window_test::run();
    // Drain the storage queue after GPUI stops dispatching window events.
    let storage = std::rc::Rc::new(settings::Storage::default());
    let window_storage = storage.clone();
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            #[cfg(target_os = "macos")]
            ui::app_menu::register(cx);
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
                let host = args.next();
                let directory = args.next();
                cx.new(|cx| Workspace::new(host, directory, window_storage, window, cx))
            })
            .detach_and_log_err(cx);
        });
    drop(storage);
}
