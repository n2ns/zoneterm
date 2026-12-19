#[cfg(any(windows, target_os = "macos"))]
use crate::desktop::notifications as native;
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

    /// Always record inbox events, even when system banners are disabled.
    pub fn status_changed(
        &mut self,
        tab: &crate::Tab,
        background: bool,
        host: &str,
        settings: &crate::settings::Settings,
    ) {
        if self
            .inbox
            .record(tab, background, host, &settings.muted_dirs)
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
    hwnd: Option<native::Handle>,
    #[cfg(target_os = "macos")]
    center: Option<native::Handle>,
    #[cfg(any(test, feature = "window-test"))]
    pub sent: Vec<(usize, Status)>,
}

impl Notifications {
    pub fn attach(window: &Window, cx: &Context<Workspace>) -> Self {
        let (sender, receiver) = async_channel::unbounded();
        #[cfg(windows)]
        let hwnd = native::attach(window, sender);
        #[cfg(target_os = "macos")]
        let center = Some(native::attach(window, sender, cx));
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
            #[cfg(target_os = "macos")]
            center,
            #[cfg(any(test, feature = "window-test"))]
            sent: Vec::new(),
        }
    }
    pub fn show(&mut self, id: usize, status: Status, name: &str) {
        #[cfg(any(test, feature = "window-test"))]
        {
            self.sent.push((id, status));
            let _ = name;
        }
        #[cfg(all(windows, not(any(test, feature = "window-test"))))]
        if let Some(hwnd) = self.hwnd {
            native::show(hwnd, id, status, name);
        }
        #[cfg(all(target_os = "macos", not(any(test, feature = "window-test"))))]
        if let Some(center) = &self.center {
            native::show(center, id, status, name);
        }
    }
    pub fn dismiss(&self, id: usize) {
        #[cfg(windows)]
        if let Some(hwnd) = self.hwnd {
            native::dismiss(hwnd, id);
        }
        #[cfg(target_os = "macos")]
        if let Some(center) = &self.center {
            native::dismiss(center, id);
        }
    }
    #[cfg(all(windows, any(test, feature = "window-test")))]
    pub fn simulate_click(&self, id: usize) {
        native::simulate_click(self.hwnd.unwrap(), id);
    }
    #[cfg(all(target_os = "macos", any(test, feature = "window-test")))]
    pub fn simulate_click(&self, id: usize) {
        native::simulate_click(self.center.as_ref().unwrap(), id);
    }
    #[cfg(all(windows, any(test, feature = "window-test")))]
    pub fn simulate_close(&self) {
        native::simulate_close(self.hwnd.unwrap());
    }
}
