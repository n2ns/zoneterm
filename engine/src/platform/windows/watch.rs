//! Wake on file replacements without polling the disk or blocking the UI thread.
use crate::app_name;
use std::{
    fs, io,
    os::windows::{
        ffi::OsStrExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::PathBuf,
    sync::Arc,
    thread,
};
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    Storage::FileSystem::*,
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
};

pub struct Stop(Arc<OwnedHandle>);

impl Drop for Stop {
    fn drop(&mut self) {
        // SAFETY: Both the listener and this guard own the stop event.
        unsafe { SetEvent(self.0.as_raw_handle()) };
    }
}

pub fn start(dir: PathBuf) -> io::Result<(Stop, async_channel::Receiver<()>)> {
    let (tx, rx) = async_channel::bounded(1);
    // SAFETY: Create an unnamed event with default security, owned until the wait ends.
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
    if event.is_null() {
        return Err(io::Error::last_os_error());
    }
    let stop = Arc::new(unsafe { OwnedHandle::from_raw_handle(event) });
    let worker = stop.clone();
    thread::Builder::new()
        .name(concat!(app_name!(), " shared files").into())
        .spawn(move || {
            if let Err(e) = fs::create_dir_all(&dir) {
                eprintln!("Cannot watch shared files: {e}");
                return;
            }
            let path: Vec<_> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
            // SAFETY: The path is NUL-terminated. This thread exclusively owns the
            // change handle, which has its own close function, unlike a normal HANDLE.
            unsafe {
                let change = FindFirstChangeNotificationW(
                    path.as_ptr(),
                    0,
                    FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE,
                );
                if change == INVALID_HANDLE_VALUE {
                    eprintln!("Cannot watch shared files: {}", io::Error::last_os_error());
                    return;
                }
                let handles = [worker.as_raw_handle(), change];
                // Catch updates between the initial startup reads and watch registration.
                let _ = tx.try_send(());
                while WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) == WAIT_OBJECT_0 + 1
                {
                    if FindNextChangeNotification(change) == 0 || tx.is_closed() {
                        break;
                    }
                    let _ = tx.try_send(());
                }
                FindCloseChangeNotification(change);
            }
        })?;
    Ok((Stop(stop), rx))
}
