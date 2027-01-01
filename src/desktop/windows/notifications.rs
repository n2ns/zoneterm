//! Tray balloon notifications. A click opens the terminal that raised it.
use crate::Status;
use engine::app_name;
use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

/// The window that owns the notification icons.
pub(crate) type Handle = HWND;

const CALLBACK: u32 = WM_APP + 173;
struct State {
    clicks: async_channel::Sender<usize>,
    icons: HashSet<usize>,
}
// System callbacks run on the GPUI window thread. Forward only the session ID
// to avoid reentering GPUI from the message callback.
thread_local! {
    static WINDOWS:RefCell<HashMap<HWND,State>>=RefCell::new(HashMap::new());
}

pub(crate) fn attach(window: &Window, clicks: async_channel::Sender<usize>) -> Option<HWND> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    let hwnd = handle.hwnd.get() as HWND;
    // SAFETY: The HWND belongs to this window. WM_NCDESTROY removes the subclass.
    // No Rust object pointers cross the callback boundary.
    if unsafe { SetWindowSubclass(hwnd, Some(callback), 1, 0) } == 0 {
        return None;
    }
    WINDOWS.with_borrow_mut(|windows| {
        windows.insert(
            hwnd,
            State {
                clicks,
                icons: HashSet::new(),
            },
        )
    });
    Some(hwnd)
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    subclass: usize,
    _: usize,
) -> LRESULT {
    if msg == CALLBACK {
        match l as u32 {
            NIN_BALLOONUSERCLICK | WM_LBUTTONUP => {
                WINDOWS.with_borrow(|windows| {
                    if let Some(state) = windows.get(&hwnd)
                        && state.icons.contains(&w)
                    {
                        let _ = state.clicks.try_send(w);
                    }
                });
                dismiss(hwnd, w);
            }
            NIN_BALLOONHIDE | NIN_BALLOONTIMEOUT => dismiss(hwnd, w),
            _ => {}
        }
        return 0;
    }
    if msg == WM_NCDESTROY {
        unsafe {
            RemoveWindowSubclass(hwnd, Some(callback), subclass);
        }
        if let Some(state) = WINDOWS.with_borrow_mut(|windows| windows.remove(&hwnd)) {
            for id in state.icons {
                remove(hwnd, id);
            }
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

fn icon(hwnd: HWND, id: usize) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: id as u32,
        ..Default::default()
    }
}
fn remove(hwnd: HWND, id: usize) {
    unsafe {
        Shell_NotifyIconW(NIM_DELETE, &icon(hwnd, id));
    }
}
pub(crate) fn dismiss(hwnd: HWND, id: usize) {
    if WINDOWS
        .with_borrow_mut(|windows| windows.get_mut(&hwnd).is_some_and(|s| s.icons.remove(&id)))
    {
        remove(hwnd, id);
    }
}
// The window-test build records notifications, as tests do.
#[cfg_attr(feature = "window-test", allow(dead_code))]
fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0; N];
    let mut index = 0;
    for c in text.chars() {
        if index + c.len_utf16() >= N {
            break;
        }
        index += c.encode_utf16(&mut out[index..]).len();
    }
    out
}

#[cfg_attr(feature = "window-test", allow(dead_code))]
pub(crate) fn show(hwnd: HWND, id: usize, status: Status, name: &str) -> bool {
    let title = match status {
        Status::Waiting => tr!(
            concat!(app_name!(), " · 等待确认"),
            concat!(app_name!(), " · Waiting for input")
        ),
        Status::Done => tr!(
            concat!(app_name!(), " · 本轮已完成"),
            concat!(app_name!(), " · Turn complete")
        ),
        Status::Failed => tr!(
            concat!(app_name!(), " · 任务失败"),
            concat!(app_name!(), " · Task failed")
        ),
        _ => return false,
    };
    let data = NOTIFYICONDATAW {
        uFlags: NIF_INFO | NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: CALLBACK,
        // SAFETY: Windows manages the shared icon with resource ID 1 from app.rc.
        hIcon: unsafe {
            LoadIconW(
                GetModuleHandleW(std::ptr::null()),
                std::ptr::without_provenance(1),
            )
        },
        szTip: wide(app_name!()),
        szInfoTitle: wide(title),
        szInfo: wide(name),
        dwInfoFlags: NIIF_INFO | NIIF_RESPECT_QUIET_TIME,
        ..icon(hwnd, id)
    };
    let added = WINDOWS
        .with_borrow_mut(|windows| windows.get_mut(&hwnd).is_some_and(|s| s.icons.insert(id)));
    let op = if added { NIM_ADD } else { NIM_MODIFY };
    // A distinct ID per session lets each notification open its original terminal.
    if unsafe { Shell_NotifyIconW(op, &data) } == 0 {
        dismiss(hwnd, id);
        return false;
    }
    true
}

#[cfg(any(test, feature = "window-test"))]
pub(crate) fn simulate_click(hwnd: HWND, id: usize) {
    WINDOWS.with_borrow_mut(|w| w.get_mut(&hwnd).unwrap().icons.insert(id));
    assert_ne!(
        unsafe { PostMessageW(hwnd, CALLBACK, id, NIN_BALLOONUSERCLICK as isize) },
        0
    );
}

#[cfg(any(test, feature = "window-test"))]
pub(crate) fn simulate_close(hwnd: HWND) {
    assert_ne!(unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) }, 0);
}

#[test]
fn notification_label_preserves_utf16_boundaries() {
    assert_eq!(wide::<3>("A😃"), [65, 0, 0]);
    assert_eq!(wide::<4>("A😃")[3], 0);
    assert!(!show(std::ptr::null_mut(), 1, Status::Idle, ""));
}
