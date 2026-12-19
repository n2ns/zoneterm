//! Restore bounds and monitor placement through the native window.
use gpui::{Bounds, DisplayId, Pixels, Window, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromWindow},
    UI::WindowsAndMessaging::{
        GetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SetWindowPlacement, WINDOWPLACEMENT,
    },
};

fn placement(window: &Window) -> Option<(HWND, WINDOWPLACEMENT)> {
    let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).ok()?.as_raw()
    else {
        return None;
    };
    let hwnd = handle.hwnd.get() as HWND;
    let mut state = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: The UI thread reads its own window with a valid Win32 structure.
    (unsafe { GetWindowPlacement(hwnd, &mut state) } != 0).then_some((hwnd, state))
}

pub(crate) fn normal_bounds(window: &Window) -> Option<(DisplayId, Bounds<Pixels>, bool)> {
    let (hwnd, state) = placement(window)?;
    if state.showCmd == SW_SHOWMINIMIZED as u32 {
        return None;
    }
    // GPUI's cached display can lag a cross-monitor move. Its Windows
    // backend uses the native HMONITOR as the runtime DisplayId.
    // SAFETY: The handle belongs to the live window queried above.
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) };
    if monitor.is_null() {
        return None;
    }
    let rect = state.rcNormalPosition;
    let logical = |n: i32| px(n as f32 / window.scale_factor());
    let bounds = Bounds::new(
        gpui::point(logical(rect.left), logical(rect.top)),
        size(
            logical(rect.right - rect.left),
            logical(rect.bottom - rect.top),
        ),
    );
    Some((
        DisplayId::new(monitor as u64),
        bounds,
        state.showCmd == SW_SHOWMAXIMIZED as u32,
    ))
}

// Windows may rescale the size GPUI computed when creating an HWND across DPI boundaries.
// Correct the outer bounds on the target display. If maximized, adjust only the restore bounds.
pub(crate) fn apply(window: &Window, bounds: Bounds<Pixels>) {
    let Some((hwnd, mut state)) = placement(window) else {
        return;
    };
    let physical = |n: Pixels| (f32::from(n) * window.scale_factor()).round() as i32;
    state.rcNormalPosition = RECT {
        left: physical(bounds.left()),
        top: physical(bounds.top()),
        right: physical(bounds.right()),
        bottom: physical(bounds.bottom()),
    };
    // SAFETY: Only rcNormalPosition changes in the placement read from this valid HWND.
    unsafe { SetWindowPlacement(hwnd, &state) };
}
