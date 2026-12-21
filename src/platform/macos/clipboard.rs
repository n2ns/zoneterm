//! OSC 52 clipboard reads on the session's reply worker.
use std::ffi::{CStr, c_char, c_void};

type Id = *mut c_void;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSPasteboardTypeString: Id;
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Id;
    fn objc_msgSend();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}

/// The clipboard text, or an empty string when there is none.
pub(crate) fn text() -> String {
    // All PTYs share AppKit's general pasteboard and its mutable type cache.
    // Serialize native reads only. No grid or session lock is held here.
    static READ: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = READ.lock().unwrap_or_else(|err| err.into_inner());
    // SAFETY: Each message matches its Objective-C signature. Copy the
    // autoreleased string before popping this worker's pool.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let send: unsafe extern "C" fn(Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let send_with: unsafe extern "C" fn(Id, Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const ());
        let pasteboard = send(
            objc_getClass(c"NSPasteboard".as_ptr()),
            sel_registerName(c"generalPasteboard".as_ptr()),
        );
        let string = send_with(
            pasteboard,
            sel_registerName(c"stringForType:".as_ptr()),
            NSPasteboardTypeString,
        );
        let utf8 = if string.is_null() {
            std::ptr::null()
        } else {
            send(string, sel_registerName(c"UTF8String".as_ptr()))
                .cast::<c_char>()
                .cast_const()
        };
        let text = if utf8.is_null() {
            String::new()
        } else {
            CStr::from_ptr(utf8).to_string_lossy().into_owned()
        };
        objc_autoreleasePoolPop(pool);
        text
    }
}

#[test]
#[ignore = "reads the macOS general pasteboard without modifying it"]
fn concurrent_native_reads() {
    const WORKERS: usize = 8;
    let barrier = std::sync::Barrier::new(WORKERS);
    std::thread::scope(|scope| {
        for _ in 0..WORKERS {
            scope.spawn(|| {
                barrier.wait();
                for _ in 0..32 {
                    drop(text());
                }
            });
        }
    });
}
