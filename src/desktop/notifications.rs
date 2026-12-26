//! Notification Center alerts on macOS and desktop notifications on Linux. A click opens the
//! terminal that raised it.
//!
//! On macOS they work only inside an app bundle. GPUI posts nothing when the binary runs on its
//! own. On Linux GPUI cannot withdraw a notification, so a dismissed one stays until the
//! notification server drops it.
use crate::{Status, Workspace};
use gpui::{App, Context, SystemNotification, Window};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

// The response callback is shared by every window. Each tag names its run, window and session:
// a notification left by a run that ended abnormally must not open a terminal of this one.
// Shown notifications go away with their window or on quit, as tray balloons do on Windows.
thread_local! {
    static CLICKS: RefCell<HashMap<u64, async_channel::Sender<usize>>> = RefCell::new(HashMap::new());
    static POSTED: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
    static QUIT_HOOK: Cell<bool> = const { Cell::new(false) };
}

static RUN: LazyLock<String> = LazyLock::new(|| {
    let start = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    format!("{:x}", start.unwrap_or_default().as_nanos())
});

enum Command {
    Show(SystemNotification),
    Dismiss(String),
}

/// Posts this window's notifications. The callers hold no GPUI context, so a task forwards
/// the requests.
pub(crate) struct Handle {
    window: u64,
    commands: async_channel::Sender<Command>,
}

pub(crate) fn attach(
    window: &Window,
    clicks: async_channel::Sender<usize>,
    cx: &Context<Workspace>,
) -> Handle {
    let id = window.window_handle().window_id().as_u64();
    CLICKS.with_borrow_mut(|windows| windows.insert(id, clicks));
    cx.on_system_notification_response(|response, _| clicked(&response.tag));
    // Quit closes the windows first, so the hook belongs to the application.
    if !QUIT_HOOK.replace(true) {
        let app: &App = cx;
        app.on_app_quit(|cx| {
            let tasks: Vec<_> = POSTED
                .take()
                .iter()
                .map(|tag| cx.dismiss_system_notification(tag))
                .collect();
            async move {
                for task in tasks {
                    task.await;
                }
            }
        })
        .detach();
    }
    let (commands, requests) = async_channel::unbounded();
    cx.spawn(async move |_, cx| {
        while let Ok(command) = requests.recv().await {
            cx.update(|cx: &mut App| match command {
                Command::Show(notification) => {
                    POSTED.with_borrow_mut(|posted| posted.insert(notification.tag.to_string()));
                    cx.show_system_notification(notification)
                }
                Command::Dismiss(tag) => {
                    POSTED.with_borrow_mut(|posted| posted.remove(&tag));
                    cx.dismiss_system_notification(&tag).detach()
                }
            });
        }
        // The window closed.
        CLICKS.with_borrow_mut(|windows| windows.remove(&id));
        let prefix = format!("{}:{id}:", *RUN);
        let tags: Vec<_> = POSTED.with_borrow_mut(|posted| {
            let tags: Vec<_> = posted
                .iter()
                .filter(|tag| tag.starts_with(&prefix))
                .cloned()
                .collect();
            posted.retain(|tag| !tag.starts_with(&prefix));
            tags
        });
        cx.update(|cx: &mut App| {
            for tag in tags {
                cx.dismiss_system_notification(&tag).detach();
            }
        });
    })
    .detach();
    Handle {
        window: id,
        commands,
    }
}

fn clicked(tag: &str) {
    let Some((window, session)) = parse(tag) else {
        return;
    };
    CLICKS.with_borrow_mut(|windows| {
        if windows
            .get(&window)
            .is_some_and(|clicks| clicks.try_send(session).is_err())
        {
            windows.remove(&window);
        }
    });
}

/// Click a notification through the same dispatch as Notification Center.
#[cfg(any(test, feature = "window-test"))]
pub(crate) fn simulate_click(handle: &Handle, id: usize) {
    clicked(&tag(handle.window, id));
}

fn tag(window: u64, session: usize) -> String {
    format!("{}:{window}:{session}", *RUN)
}

fn parse(tag: &str) -> Option<(u64, usize)> {
    let (window, session) = tag
        .strip_prefix(RUN.as_str())?
        .strip_prefix(':')?
        .split_once(':')?;
    Some((window.parse().ok()?, session.parse().ok()?))
}

// Tests record notifications instead of posting them.
#[cfg_attr(any(test, feature = "window-test"), allow(dead_code))]
pub(crate) fn show(handle: &Handle, id: usize, status: Status, name: &str) {
    // The system shows the application name with the title.
    let title = match status {
        Status::Waiting => tr!("等待确认", "Waiting for input"),
        Status::Done => tr!("本轮已完成", "Turn complete"),
        Status::Failed => tr!("任务失败", "Task failed"),
        _ => return,
    };
    let _ = handle.commands.try_send(Command::Show(SystemNotification {
        tag: tag(handle.window, id).into(),
        title: title.into(),
        body: name.to_owned().into(),
        actions: Vec::new(),
    }));
}

pub(crate) fn dismiss(handle: &Handle, id: usize) {
    let _ = handle
        .commands
        .try_send(Command::Dismiss(tag(handle.window, id)));
}

#[test]
fn tags_name_the_window_and_the_session() {
    assert_eq!(parse(&tag(7, 42)), Some((7, 42)));
    // An earlier run used the same numbers.
    assert_eq!(parse("7:42"), None);
    assert_eq!(parse("1a2b:7:42"), None);
    assert_eq!(parse(&format!("{}:7", *RUN)), None);
}
