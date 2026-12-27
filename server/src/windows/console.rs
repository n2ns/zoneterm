//! The console of the terminal. ConPTY passes the reports on to ZoneTerm in order with the output.
use std::fs::File;
use std::io::{IsTerminal, Write};
use std::os::windows::io::AsRawHandle;
use windows_sys::Win32::System::Console::{
    AttachConsole, CTRL_BREAK_EVENT, CTRL_C_EVENT, ENABLE_PROCESSED_OUTPUT,
    ENABLE_VIRTUAL_TERMINAL_PROCESSING, FreeConsole, GetConsoleMode, SetConsoleCtrlHandler,
    SetConsoleMode,
};

/// Whether the user types into this process and sees its output.
pub fn interactive() -> bool {
    std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
}

fn open() -> Option<(File, u32)> {
    // Reading its mode needs both rights.
    let console = File::options()
        .read(true)
        .write(true)
        .open("CONOUT$")
        .ok()?;
    let mut mode = 0;
    // SAFETY: the handle is open and the mode writable during the call.
    let known = unsafe { GetConsoleMode(console.as_raw_handle(), &mut mode) };
    (known != 0).then_some((console, mode))
}

const SEQUENCES: u32 = ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;

/// Write control sequences while no client uses the console.
pub fn write(text: &str) {
    let Some((mut console, mode)) = open() else {
        return;
    };
    let changed = mode & SEQUENCES != SEQUENCES;
    // SAFETY: the handle stays open during both calls.
    if changed && unsafe { SetConsoleMode(console.as_raw_handle(), mode | SEQUENCES) } == 0 {
        return;
    }
    let _ = console.write_all(text.as_bytes());
    if changed {
        unsafe { SetConsoleMode(console.as_raw_handle(), mode) };
    }
}

/// The same while the client owns the mode. Without control sequences, it would show the text.
pub fn write_beside_client(text: &str) {
    if let Some((mut console, mode)) = open()
        && mode & SEQUENCES == SEQUENCES
    {
        let _ = console.write_all(text.as_bytes());
    }
}

/// Move this process to the console of `process`.
pub fn attach(process: u32) -> bool {
    // SAFETY: neither call takes a pointer. Standard input is a pipe, which stays open.
    unsafe {
        FreeConsole();
        AttachConsole(process) != 0
    }
}

/// Keep running on Ctrl+C. A process that ignores it passes that on to its children, but not a
/// handler.
pub fn leave_interrupts_to_client() {
    unsafe extern "system" fn handle(event: u32) -> i32 {
        i32::from(matches!(event, CTRL_C_EVENT | CTRL_BREAK_EVENT))
    }
    // SAFETY: the handler has the required signature and lives as long as the process.
    unsafe { SetConsoleCtrlHandler(Some(handle), 1) };
}
