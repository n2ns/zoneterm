//! Keep the computer from going to sleep on its own.
use std::ffi::{CString, c_char, c_void};
use std::io;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFStringCreateWithCString(
        alloc: *const c_void,
        text: *const c_char,
        encoding: u32,
    ) -> *const c_void;
    fn CFRelease(object: *const c_void);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOPMAssertionCreateWithName(
        kind: *const c_void,
        level: u32,
        name: *const c_void,
        id: *mut u32,
    ) -> i32;
    fn IOPMAssertionRelease(id: u32) -> i32;
}

const UTF8: u32 = 0x0800_0100;
// From <IOKit/pwr_mgt/IOPMLib.h>.
const LEVEL_ON: u32 = 255;

/// Holds off idle sleep until it is dropped. The display may still turn off. The system also
/// releases the assertion when the process ends.
pub struct KeepAwake(u32);

impl KeepAwake {
    /// `pmset -g assertions` shows `reason`.
    pub fn start(reason: &str) -> io::Result<Self> {
        let reason = CString::new(reason)?;
        let mut id = 0;
        // SAFETY: Both strings are NUL-terminated UTF-8. The CFStrings are owned here and
        // released once, after the call that copies them.
        let result = unsafe {
            let string =
                |text: *const c_char| CFStringCreateWithCString(std::ptr::null(), text, UTF8);
            let kind = string(c"PreventUserIdleSystemSleep".as_ptr());
            let name = string(reason.as_ptr());
            let result = if kind.is_null() || name.is_null() {
                None
            } else {
                Some(IOPMAssertionCreateWithName(kind, LEVEL_ON, name, &mut id))
            };
            for string in [kind, name] {
                if !string.is_null() {
                    CFRelease(string);
                }
            }
            result
        };
        match result {
            Some(0) => Ok(Self(id)),
            Some(code) => Err(io::Error::other(format!("IOKit error {code:#x}"))),
            None => Err(io::ErrorKind::OutOfMemory.into()),
        }
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        // SAFETY: The assertion is owned here and released once.
        unsafe { IOPMAssertionRelease(self.0) };
    }
}

#[test]
fn the_assertion_lasts_until_it_is_dropped() {
    let name = format!(concat!(crate::app_name!(), " test {}"), std::process::id());
    let listed = || {
        let output = std::process::Command::new("/usr/bin/pmset")
            .args(["-g", "assertions"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&output.stdout)
            .lines()
            .any(|line| line.contains("PreventUserIdleSystemSleep") && line.contains(&name))
    };
    let awake = KeepAwake::start(&name).unwrap();
    assert!(listed());
    drop(awake);
    assert!(!listed());
}
