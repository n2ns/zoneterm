use alacritty_terminal::tty::Pty;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null;
use std::sync::OnceLock;
use windows_sys::Win32::{
    Foundation::HANDLE,
    System::{
        JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        },
        Threading::{GetCurrentProcess, TerminateProcess},
    },
};

pub(crate) struct Job(OwnedHandle);

impl Job {
    pub(crate) fn new() -> io::Result<Self> {
        Self::with(0)
    }

    /// A job for a shell of Windows itself. Programs it starts stay out of the job. Those in
    /// its console end with the console, and those with a window of their own run on.
    pub(crate) fn for_windows_shell() -> io::Result<Self> {
        Self::with(JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK)
    }

    fn with(limit: u32) -> io::Result<Self> {
        // Use an anonymous job with a non-inheritable handle. Children inherit membership only.
        let handle = unsafe { CreateJobObjectW(null(), null()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: This OwnedHandle alone closes the new handle returned by CreateJobObjectW.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle) });
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | limit;
        // SAFETY: The structure and size match the information class. Both job and limits
        // remain valid throughout the call.
        if unsafe {
            SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(job)
    }

    pub(crate) fn assign(&self, process: HANDLE) -> io::Result<()> {
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), process) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn application() -> io::Result<&'static Self> {
        // Create the application job before the first PTY. The kernel closes its static handle
        // on exit, reaping children even if the app crashes before startup gets their handles.
        static APPLICATION: OnceLock<io::Result<Job>> = OnceLock::new();
        APPLICATION
            .get_or_init(|| {
                // Shells of Windows itself leave it.
                let job = Job::with(JOB_OBJECT_LIMIT_BREAKAWAY_OK)?;
                job.assign(unsafe { GetCurrentProcess() })?;
                Ok(job)
            })
            .as_ref()
            .map_err(|error| {
                io::Error::other(tr_fmt!(
                    "无法管理 WSL 进程 · {error}",
                    "Could not manage the WSL process · {error}"
                ))
            })
    }

    pub(crate) fn ensure_application() -> io::Result<()> {
        Self::application().map(|_| ())
    }

    /// Whether `process` ends with the application.
    #[cfg(test)]
    pub(crate) fn owns(process: HANDLE) -> bool {
        use windows_sys::Win32::System::JobObjects::IsProcessInJob;
        let mut owned = 0;
        let app = Self::application().unwrap();
        // SAFETY: Both handles stay open and the result stays writable throughout the call.
        let ok = unsafe { IsProcessInJob(process, app.0.as_raw_handle(), &mut owned) };
        assert_ne!(ok, 0, "{}", io::Error::last_os_error());
        owned != 0
    }

    #[cfg(test)]
    pub(crate) fn active_processes() -> u32 {
        use windows_sys::Win32::System::JobObjects::{
            JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JobObjectBasicAccountingInformation,
            QueryInformationJobObject,
        };
        let app = Self::application().unwrap();
        let mut info = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        // Count this test instance and its children, even before tab assignment.
        let ok = unsafe {
            QueryInformationJobObject(
                app.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut info).cast(),
                size_of_val(&info) as u32,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(ok, 0, "{}", io::Error::last_os_error());
        info.ActiveProcesses
    }

    pub(crate) fn attach(&self, pty: &Pty) -> io::Result<()> {
        // Borrow the PTY process handle. A name or reused PID could target another session.
        let process = pty.child_watcher().raw_handle();
        if let Err(error) = self.assign(process) {
            unsafe { TerminateProcess(process, 1) };
            return Err(error);
        }
        Ok(())
    }
}

/// Handles open in this process, for leak tests.
#[cfg(test)]
pub(crate) fn process_handles() -> u32 {
    use windows_sys::Win32::System::Threading::GetProcessHandleCount;
    let mut count = 0;
    // SAFETY: The current process pseudo-handle needs no close. The count stays writable
    // throughout the call.
    assert_ne!(
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut count) },
        0
    );
    count
}
