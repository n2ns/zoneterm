//! macOS implementations.
pub(crate) mod notifications;

use std::cell::RefCell;
use std::ffi::{c_char, c_void};

type Id = *mut c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanFalse: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFStringCreateWithCString(alloc: *const c_void, text: *const c_char, encoding: u32) -> Id;
    fn CFDictionaryCreate(
        alloc: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> Id;
    fn CFRelease(object: *const c_void);
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Id;
    fn class_addMethod(class: Id, name: Id, method: *const c_void, types: *const c_char) -> bool;
    fn objc_msgSend();
}

thread_local! {
    static SHOULD_QUIT: RefCell<Option<Box<dyn Fn() -> bool>>> = const { RefCell::new(None) };
}

/// Ask `check` before AppKit ends the application, which GPUI does not offer. Returning false
/// cancels the quit or the logout.
pub(crate) fn on_should_quit(check: impl Fn() -> bool + 'static) {
    extern "C-unwind" fn should_terminate(_: Id, _: Id, _: Id) -> usize {
        // NSTerminateCancel is 0 and NSTerminateNow is 1.
        SHOULD_QUIT.with_borrow(|check| check.as_ref().is_none_or(|check| check()).into())
    }
    SHOULD_QUIT.set(Some(Box::new(check)));
    // SAFETY: GPUI registered its delegate class at load. The method matches its type encoding:
    // an unsigned long result, the receiver, the selector and the application.
    unsafe {
        class_addMethod(
            objc_getClass(c"GPUIApplicationDelegate".as_ptr()),
            sel_registerName(c"applicationShouldTerminate:".as_ptr()),
            should_terminate as *const c_void,
            c"Q@:@".as_ptr(),
        );
    }
}

/// Press the window's close button, as the window test does on Windows with WM_CLOSE.
#[cfg(any(test, feature = "window-test"))]
pub(crate) fn perform_close(window: &gpui::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let RawWindowHandle::AppKit(handle) = HasWindowHandle::window_handle(window).unwrap().as_raw()
    else {
        unreachable!()
    };
    // GPUI leases the window while a test step runs, so a close request sent now would find no
    // window to ask. Queue it for the run loop, as WM_CLOSE is posted on Windows.
    // SAFETY: GPUI's NSView belongs to a live NSWindow, and each message matches its
    // Objective-C signature.
    unsafe {
        let send: unsafe extern "C" fn(Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let ns_window = send(
            handle.ns_view.as_ptr(),
            sel_registerName(c"window".as_ptr()),
        );
        let queue: unsafe extern "C" fn(Id, Id, Id, Id, bool) =
            std::mem::transmute(objc_msgSend as *const ());
        queue(
            ns_window,
            sel_registerName(c"performSelectorOnMainThread:withObject:waitUntilDone:".as_ptr()),
            sel_registerName(c"performClose:".as_ptr()),
            std::ptr::null_mut(),
            false,
        );
    }
}

/// End the composition in the input method, which otherwise goes on in the next text target.
pub(crate) fn discard_composition() {
    // SAFETY: GPUI calls this on the main thread, and each message matches its Objective-C
    // signature. A message to nil does nothing.
    unsafe {
        let send: unsafe extern "C" fn(Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let context = send(
            objc_getClass(c"NSTextInputContext".as_ptr()),
            sel_registerName(c"currentInputContext".as_ptr()),
        );
        // The input method can answer through GPUI, which is busy with the current update.
        let queue: unsafe extern "C" fn(Id, Id, Id, Id, bool) =
            std::mem::transmute(objc_msgSend as *const ());
        queue(
            context,
            sel_registerName(c"performSelectorOnMainThread:withObject:waitUntilDone:".as_ptr()),
            sel_registerName(c"discardMarkedText".as_ptr()),
            std::ptr::null_mut(),
            false,
        );
    }
}

/// Turn off two functions of AppKit. It adds its own Enter Full Screen item, but only to a menu
/// named "View", while the View menu has a full-screen command in every language. And it offers
/// accents for a held letter key, which repeats in a terminal. The defaults live in memory for
/// this run and are not saved.
pub(crate) fn set_defaults() {
    // SAFETY: Each message matches its Objective-C signature. The CF dictionary is toll-free
    // bridged to NSDictionary, which registerDefaults: copies, so it is released afterwards.
    unsafe {
        let keys = [
            c"NSFullScreenMenuItemEverywhere",
            c"ApplePressAndHoldEnabled",
        ]
        .map(|key| {
            CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), 0x0800_0100).cast_const()
        });
        let values = [kCFBooleanFalse; 2];
        let defaults = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            2,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        let send: unsafe extern "C" fn(Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let standard = send(
            objc_getClass(c"NSUserDefaults".as_ptr()),
            sel_registerName(c"standardUserDefaults".as_ptr()),
        );
        let register: unsafe extern "C" fn(Id, Id, Id) =
            std::mem::transmute(objc_msgSend as *const ());
        register(
            standard,
            sel_registerName(c"registerDefaults:".as_ptr()),
            defaults,
        );
        CFRelease(defaults);
        for key in keys {
            CFRelease(key);
        }
    }
}
