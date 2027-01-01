//! Keep the computer from going to sleep on its own.
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{
        Power::{PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest},
        SystemServices::POWER_REQUEST_CONTEXT_VERSION,
        Threading::{POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0},
    },
};

/// Holds off idle sleep until it is dropped. The display may still turn off. Closing the handle
/// ends the request, also when the process dies.
pub struct KeepAwake(#[allow(dead_code)] OwnedHandle);

impl KeepAwake {
    /// `powercfg /requests` shows `reason`.
    pub fn start(reason: &str) -> io::Result<Self> {
        let mut text: Vec<u16> = reason.encode_utf16().chain([0]).collect();
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: text.as_mut_ptr(),
            },
        };
        // SAFETY: The context and its NUL-terminated text outlive the call, which copies them.
        // A valid handle is owned only here.
        let request = unsafe {
            let handle = PowerCreateRequest(&context);
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            OwnedHandle::from_raw_handle(handle)
        };
        // SAFETY: The handle is a live power request.
        if unsafe { PowerSetRequest(request.as_raw_handle(), PowerRequestSystemRequired) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(request))
    }
}

#[test]
fn the_system_accepts_the_request() {
    drop(KeepAwake::start(concat!(crate::app_name!(), " test")).unwrap());
}
