// N2N: own the child handle and keep callback state alive until unregistration.
use std::ffi::c_void;
use std::io::Error;
use std::num::NonZeroU32;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::os::windows::process::ExitStatusExt;
use std::process::ExitStatus;
use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use polling::os::iocp::{CompletionPacket, PollerIocpExt};
use polling::{Event, Poller};

use windows_sys::Win32::Foundation::{BOOLEAN, FALSE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, GetProcessId, INFINITE, RegisterWaitForSingleObject, UnregisterWaitEx,
    WT_EXECUTEINWAITTHREAD, WT_EXECUTEONLYONCE,
};

use crate::tty::ChildEvent;

enum Interest {
    Unregistered,
    Registered(Arc<Poller>, Event),
    ExitPending,
}

struct ChildExitSender {
    sender: mpsc::Sender<ChildEvent>,
    interest: Mutex<Interest>,
    process: OwnedHandle,
}

/// WinAPI callback to run when child process exits.
extern "system" fn child_exit_callback(ctx: *mut c_void, timed_out: BOOLEAN) {
    if timed_out != 0 {
        return;
    }

    // The watcher waits for this callback before dropping its Arc.
    let event_tx = unsafe { &*ctx.cast::<ChildExitSender>() };

    let mut exit_code = 0_u32;
    let child_handle = event_tx.process.as_raw_handle();
    let status = unsafe { GetExitCodeProcess(child_handle, &mut exit_code) };
    let exit_status = if status == FALSE { None } else { Some(ExitStatus::from_raw(exit_code)) };
    let mut interest = event_tx.interest.lock().unwrap();
    // Registration after recv must observe the completed state transition.
    event_tx.sender.send(ChildEvent::Exited(exit_status)).ok();
    if let Interest::Registered(poller, event) = &*interest {
        poller.post(CompletionPacket::new(*event)).ok();
    } else {
        // The process can exit before the reader thread registers its poller.
        *interest = Interest::ExitPending;
    }
}

pub struct ChildExitWatcher {
    wait_handle: AtomicPtr<c_void>,
    event_rx: mpsc::Receiver<ChildEvent>,
    context: Arc<ChildExitSender>,
    pid: Option<NonZeroU32>,
}

impl ChildExitWatcher {
    pub fn new(process: OwnedHandle) -> Result<ChildExitWatcher, Error> {
        let child_handle = process.as_raw_handle();
        let (event_tx, event_rx) = mpsc::channel();

        let mut wait_handle: HANDLE = ptr::null_mut();
        let context = Arc::new(ChildExitSender {
            sender: event_tx,
            interest: Mutex::new(Interest::Unregistered),
            process,
        });

        let success = unsafe {
            RegisterWaitForSingleObject(
                &mut wait_handle,
                child_handle,
                Some(child_exit_callback),
                Arc::as_ptr(&context).cast_mut().cast(),
                INFINITE,
                WT_EXECUTEINWAITTHREAD | WT_EXECUTEONLYONCE,
            )
        };

        if success == 0 {
            Err(Error::last_os_error())
        } else {
            let pid = unsafe { NonZeroU32::new(GetProcessId(child_handle)) };
            Ok(ChildExitWatcher {
                event_rx,
                context,
                pid,
                wait_handle: AtomicPtr::from(wait_handle),
            })
        }
    }

    pub fn event_rx(&self) -> &mpsc::Receiver<ChildEvent> {
        &self.event_rx
    }

    pub fn register(&self, poller: &Arc<Poller>, event: Event) {
        let mut interest = self.context.interest.lock().unwrap();
        if matches!(*interest, Interest::ExitPending) {
            poller.post(CompletionPacket::new(event)).ok();
        }
        *interest = Interest::Registered(poller.clone(), event);
    }

    pub fn deregister(&self) {
        *self.context.interest.lock().unwrap() = Interest::Unregistered;
    }

    /// Retrieve the process handle of the underlying child process.
    ///
    /// This function does **not** pass ownership of the raw handle to you,
    /// and the handle is only guaranteed to be valid while the hosted application
    /// has not yet been destroyed.
    ///
    /// If you terminate the process using this handle, the terminal will get a
    /// timeout error, and the child watcher will emit an `Exited` event.
    pub fn raw_handle(&self) -> HANDLE {
        self.context.process.as_raw_handle()
    }

    /// Retrieve the Process ID associated to the underlying child process.
    pub fn pid(&self) -> Option<NonZeroU32> {
        self.pid
    }
}

impl Drop for ChildExitWatcher {
    fn drop(&mut self) {
        let wait = self.wait_handle.load(Ordering::Relaxed);
        // No callback lock is held here. Wait for any in-flight callback, including
        // when the terminal closes before the process exit notification arrives.
        if unsafe { UnregisterWaitEx(wait, INVALID_HANDLE_VALUE) } == 0 {
            // Never free a context Windows might still call into.
            log::error!("UnregisterWaitEx failed: {}", Error::last_os_error());
            std::mem::forget(self.context.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::AsHandle;
    use std::process::Command;
    use std::sync::Arc;
    use std::time::Duration;

    use super::super::PTY_CHILD_EVENT_TOKEN;
    use super::*;

    #[test]
    pub fn event_is_emitted_when_child_exits() {
        const WAIT_TIMEOUT: Duration = Duration::from_millis(200);

        let poller = Arc::new(Poller::new().unwrap());

        let mut child = Command::new("cmd.exe").spawn().unwrap();
        let child_exit_watcher = ChildExitWatcher::new(child.as_handle().try_clone_to_owned().unwrap()).unwrap();
        child_exit_watcher.register(&poller, Event::readable(PTY_CHILD_EVENT_TOKEN));

        child.kill().unwrap();

        // Poll for the event or fail with timeout if nothing has been sent.
        let mut events = polling::Events::new();
        poller.wait(&mut events, Some(WAIT_TIMEOUT)).unwrap();
        assert_eq!(events.iter().next().unwrap().key, PTY_CHILD_EVENT_TOKEN);
        // Verify that at least one `ChildEvent::Exited` was received.
        let expected_status = ExitStatus::from_raw(1);
        assert_eq!(
            child_exit_watcher.event_rx().try_recv(),
            Ok(ChildEvent::Exited(Some(expected_status)))
        );
    }
}
