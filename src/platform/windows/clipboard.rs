//! OSC 52 clipboard reads, answered on the parser thread so the reply keeps its place among the
//! terminal's other replies.

use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;

/// The clipboard text, or an empty string when there is none.
pub(crate) fn text() -> String {
    // Another program may hold the clipboard for a moment.
    let mut opened = false;
    for _ in 0..10 {
        opened = unsafe { OpenClipboard(std::ptr::null_mut()) } != 0;
        if opened {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if !opened {
        return String::new();
    }
    let text = unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT as u32);
        let data = if handle.is_null() {
            std::ptr::null()
        } else {
            GlobalLock(handle).cast::<u16>().cast_const()
        };
        if data.is_null() {
            String::new()
        } else {
            let len = (0..).take_while(|&i| *data.add(i) != 0).count();
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(data, len));
            GlobalUnlock(handle);
            text
        }
    };
    unsafe { CloseClipboard() };
    text
}
