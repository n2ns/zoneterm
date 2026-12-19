//! macOS implementations.
pub(crate) mod notifications;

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
    fn objc_msgSend();
}

/// Stop AppKit from adding its own Enter Full Screen item, which it places only in a menu named
/// "View". The View menu has a full-screen command in every language. The default lives in
/// memory for this run and is not saved.
pub(crate) fn hide_system_full_screen_item() {
    // SAFETY: Each message matches its Objective-C signature. The CF dictionary is toll-free
    // bridged to NSDictionary, which registerDefaults: copies, so it is released afterwards.
    unsafe {
        let key = CFStringCreateWithCString(
            std::ptr::null(),
            c"NSFullScreenMenuItemEverywhere".as_ptr(),
            0x0800_0100,
        );
        let keys = [key.cast_const()];
        let values = [kCFBooleanFalse];
        let defaults = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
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
        CFRelease(key);
    }
}
