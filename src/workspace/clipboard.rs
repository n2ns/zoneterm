//! Text transfers at the UI boundary. Window tests keep a private clipboard so
//! an abort cannot overwrite a user's clipboard or restore stale contents.
use gpui::{App, ClipboardItem};

#[cfg(any(test, feature = "window-test"))]
static PRIVATE: std::sync::OnceLock<std::sync::Mutex<Option<String>>> = std::sync::OnceLock::new();

#[cfg(any(test, feature = "window-test"))]
pub(super) fn isolate() {
    PRIVATE.get_or_init(Default::default);
    crate::session::Session::set_clipboard_reader(|| {
        PRIVATE
            .get()
            .unwrap()
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_default()
    });
}

pub(super) fn read(cx: &App) -> Option<String> {
    #[cfg(any(test, feature = "window-test"))]
    if let Some(private) = PRIVATE.get() {
        return private.lock().unwrap().clone();
    }
    cx.read_from_clipboard().and_then(|item| item.text())
}

pub(super) fn write(cx: &mut App, text: String) {
    #[cfg(any(test, feature = "window-test"))]
    if let Some(private) = PRIVATE.get() {
        *private.lock().unwrap() = Some(text);
        return;
    }
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}
