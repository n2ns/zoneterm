use crate::{Status, Workspace};
use gpui::{Context, Window};

/// AI status alerts: the notification center's list and Windows notifications.
pub(crate) struct Alerts {
    pub notifications: Notifications,
    pub inbox: crate::inbox::Inbox,
}

impl Alerts {
    pub fn attach(window: &Window, cx: &Context<Workspace>) -> Self {
        Self {
            notifications: Notifications::attach(window, cx),
            inbox: Default::default(),
        }
    }

    /// Always record inbox events, even when Windows banners are disabled.
    pub fn status_changed(
        &mut self,
        tab: &crate::Tab,
        background: bool,
        distro: &str,
        settings: &crate::settings::Settings,
    ) {
        if self
            .inbox
            .record(tab, background, distro, &settings.muted_dirs)
            && settings.system_notifications
        {
            self.notifications
                .show(tab.id, tab.status, &tab.display_name());
        }
    }
}

#[test]
fn system_notifications_are_opt_in_and_preserve_the_inbox() {
    let mut alerts = Alerts {
        notifications: Default::default(),
        inbox: Default::default(),
    };
    let mut settings = crate::settings::Settings::default();
    let mut tab = crate::Tab::new(
        1,
        1,
        "/work".into(),
        crate::Session::dormant(),
        Default::default(),
    );
    tab.agent = Some(crate::Agent::Pi);
    for status in [Status::Waiting, Status::Done, Status::Failed] {
        tab.status = status;
        alerts.status_changed(&tab, true, "Ubuntu", &settings);
    }
    assert!(alerts.notifications.sent.is_empty());
    assert_eq!(alerts.inbox.unread(), 3);

    settings.system_notifications = true;
    tab.status = Status::Done;
    alerts.status_changed(&tab, true, "Ubuntu", &settings);
    assert_eq!(alerts.notifications.sent, [(1, Status::Done)]);
    assert_eq!(alerts.inbox.unread(), 4);
}

#[derive(Default)]
pub(crate) struct Notifications {
    #[cfg(windows)]
    hwnd: Option<windows_sys::Win32::Foundation::HWND>,
    #[cfg(test)]
    pub sent: Vec<(usize, Status)>,
}

impl Notifications {
    pub fn attach(window: &Window, cx: &Context<Workspace>) -> Self {
        let (sender, receiver) = async_channel::unbounded();
        #[cfg(windows)]
        let hwnd = native::attach(window, sender);
        cx.spawn_in(window, async move |view, cx| {
            while let Ok(id) = receiver.recv().await {
                if view
                    .update_in(cx, |this, win, cx| this.open_from_notification(id, win, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            #[cfg(windows)]
            hwnd,
            #[cfg(test)]
            sent: Vec::new(),
        }
    }
    pub fn show(&mut self, id: usize, status: Status, name: &str) {
        #[cfg(test)]
        {
            self.sent.push((id, status));
            let _ = name;
        }
        #[cfg(all(windows, not(test)))]
        if let Some(hwnd) = self.hwnd {
            native::show(hwnd, id, status, name);
        }
    }
    pub fn dismiss(&self, id: usize) {
        #[cfg(windows)]
        if let Some(hwnd) = self.hwnd {
            native::dismiss(hwnd, id);
        }
    }
    #[cfg(all(windows, test))]
    pub fn simulate_click(&self, id: usize) {
        native::simulate_click(self.hwnd.unwrap(), id);
    }
    #[cfg(all(windows, test))]
    pub fn simulate_close(&self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        assert_ne!(
            unsafe { PostMessageW(self.hwnd.unwrap(), WM_CLOSE, 0, 0) },
            0
        );
    }
}

#[cfg(windows)]
mod native {
    use super::*;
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

    pub(super) fn attach(window: &Window, clicks: async_channel::Sender<usize>) -> Option<HWND> {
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
    pub(super) fn dismiss(hwnd: HWND, id: usize) {
        if WINDOWS
            .with_borrow_mut(|windows| windows.get_mut(&hwnd).is_some_and(|s| s.icons.remove(&id)))
        {
            remove(hwnd, id);
        }
    }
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

    pub(super) fn show(hwnd: HWND, id: usize, status: Status, name: &str) -> bool {
        let title = match status {
            Status::Waiting => tr!(
                "N2N Terminal · 等待确认",
                "N2N Terminal · Waiting for input"
            ),
            Status::Done => tr!("N2N Terminal · 本轮已完成", "N2N Terminal · Turn complete"),
            Status::Failed => tr!("N2N Terminal · 任务失败", "N2N Terminal · Task failed"),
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
            szTip: wide("N2N Terminal"),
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

    #[cfg(test)]
    pub(super) fn simulate_click(hwnd: HWND, id: usize) {
        WINDOWS.with_borrow_mut(|w| w.get_mut(&hwnd).unwrap().icons.insert(id));
        assert_ne!(
            unsafe { PostMessageW(hwnd, CALLBACK, id, NIN_BALLOONUSERCLICK as isize) },
            0
        );
    }

    #[test]
    fn notification_label_preserves_utf16_boundaries() {
        assert_eq!(wide::<3>("A😃"), [65, 0, 0]);
        assert_eq!(wide::<4>("A😃")[3], 0);
        assert!(!show(std::ptr::null_mut(), 1, Status::Idle, ""));
    }
}
