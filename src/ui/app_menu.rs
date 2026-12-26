//! What the commands of the macOS menu bar do. The menu bar offers the title-bar menu commands,
//! which the window does not draw on macOS, under the application, File, Edit, View and Window
//! menus.
use super::*;
use crate::desktop::menu::{
    About, Hide, HideOthers, Minimize, Quit, ShowAll, Zoom, command, menu_commands,
};
use crate::shortcuts::Action;
use gpui::App;

macro_rules! handlers {
    ($($name:ident),+ $(,)?) => {
        impl Workspace {
            /// Handle the menu bar commands that apply now.
            pub(super) fn menu_bar_actions(&self, root: Div, cx: &mut Context<Self>) -> Div {
                let mut root = root;
                // A dialog covers the title bar menus on Windows, and disables these here.
                // The settings page hides what most of them act on.
                let settings = self.overlays().preferences.is_some();
                let modal = self.overlays().blocks_chrome();
                $(
                    let shown = !settings || matches!(Action::$name, Action::Paste | Action::Fullscreen);
                    if shown && !modal && self.menu_enabled(Action::$name) {
                        root = root.on_action(cx.listener(|this, _: &command::$name, win, cx| {
                            this.run_menu_command(Action::$name, win, cx)
                        }));
                    }
                )+
                if !settings {
                    root = root.on_action(
                        cx.listener(|this, _: &About, win, cx| this.set_about(true, win, cx)),
                    );
                }
                root.on_action(|_: &Minimize, win, _| win.minimize_window())
                    .on_action(|_: &Zoom, win, _| win.zoom_window())
            }
        }
    };
}

menu_commands!(handlers);

/// Handle the commands that act on the whole application. Call once at startup.
pub(crate) fn register(cx: &mut App) {
    crate::desktop::set_defaults();
    // Quit also works while the window is minimized and has no focus. A focused window
    // dispatches the action during its own update, so the windows are updated afterwards.
    cx.on_action(|_: &Quit, cx| {
        cx.defer(|cx| {
            for window in cx.windows() {
                if let Some(workspace) = window.downcast::<Workspace>()
                    && may_close(workspace, cx)
                {
                    workspace.update(cx, |_, win, _| win.remove_window()).ok();
                }
            }
        })
    });
    // Quit in the Dock menu and logging out do not run the action.
    let app = cx.to_async();
    crate::desktop::on_should_quit(move || {
        app.update(|cx| {
            let windows = cx.windows();
            let mut workspaces = windows.iter().filter_map(|w| w.downcast::<Workspace>());
            workspaces.all(|workspace| may_close(workspace, cx))
        })
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
}

/// Whether the window can close now. One that asks to confirm comes to the front.
fn may_close(workspace: gpui::WindowHandle<Workspace>, cx: &mut App) -> bool {
    workspace
        .update(cx, |this, win, cx| {
            let close = this.request_window_close(win, cx);
            if !close {
                win.activate_window();
            }
            close
        })
        .unwrap_or(true)
}
