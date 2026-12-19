//! Keep the native composition scoped to one GPUI text target.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, WPARAM},
    UI::{
        Input::{Ime::*, KeyboardAndMouse::*},
        Shell::*,
        WindowsAndMessaging::*,
    },
};

pub(crate) struct Composition(std::num::NonZeroIsize);

impl Composition {
    pub(crate) fn begin(window: &gpui::Window) -> Option<Self> {
        let RawWindowHandle::Win32(raw) = HasWindowHandle::window_handle(window).ok()?.as_raw()
        else {
            return None;
        };
        // SAFETY: The callback belongs only to this HWND and stores one flag, no pointers.
        unsafe {
            SetWindowSubclass(raw.hwnd.get() as HWND, Some(tab_modifier), 1, 0);
        }
        Some(Self(raw.hwnd))
    }

    pub(crate) fn ctrl_tab(&self) -> bool {
        let mut flag = 0;
        // SAFETY: GetWindowSubclass writes the current window's flag to a local value.
        unsafe {
            GetWindowSubclass(self.0.get() as HWND, Some(tab_modifier), 1, &mut flag) != 0
                && flag != 0
        }
    }

    pub(crate) fn cancel(&self) {
        // SAFETY: Only touch the composing window while it still has keyboard focus.
        // Borrow and release the input context on its UI thread.
        unsafe {
            let hwnd = GetFocus();
            if hwnd as isize != self.0.get() {
                return;
            }
            let context = ImmGetContext(hwnd);
            if !context.is_null() {
                ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
                ImmReleaseContext(hwnd, context);
            }
        }
    }
}

impl Drop for Composition {
    fn drop(&mut self) {
        // SAFETY: Detach only our own callback at the end of preedit.
        unsafe {
            RemoveWindowSubclass(self.0.get() as HWND, Some(tab_modifier), 1);
        }
    }
}

// Pinyin replaces both Ctrl and Tab with VK_PROCESSKEY. Remember Ctrl at Tab
// press because the user can release Ctrl first. Never consume the IME message.
unsafe extern "system" fn tab_modifier(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    unsafe {
        if msg == WM_KEYDOWN
            && w == VK_PROCESSKEY as usize
            && MapVirtualKeyW(((l >> 16) & 255) as u32, MAPVK_VSC_TO_VK) == VK_TAB as u32
        {
            let ctrl_only = GetKeyState(VK_CONTROL.into()) < 0
                && [VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
                    .into_iter()
                    .all(|key| GetKeyState(key.into()) >= 0);
            SetWindowSubclass(hwnd, Some(tab_modifier), id, usize::from(ctrl_only));
        } else if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(tab_modifier), id);
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}
