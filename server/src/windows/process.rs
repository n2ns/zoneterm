//! Which processes a client started and which files they have open.
use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use windows_sys::Wdk::Storage::FileSystem::{
    FileProcessIdsUsingFileInformation, NtQueryInformationFile,
};
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

struct Entry {
    id: u32,
    parent: u32,
    name: String,
}

fn processes() -> Vec<Entry> {
    // SAFETY: the call takes no pointer.
    let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    // SAFETY: the new handle has no other owner.
    let snapshot = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut found = Vec::new();
    // SAFETY: the snapshot is open, and the entry has the size that it names.
    let mut more = unsafe { Process32FirstW(snapshot.as_raw_handle(), &mut entry) };
    while more != 0 {
        let length = entry.szExeFile.iter().position(|&unit| unit == 0);
        found.push(Entry {
            id: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            name: String::from_utf16_lossy(&entry.szExeFile[..length.unwrap_or(0)]),
        });
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot.as_raw_handle(), &mut entry) };
    }
    found
}

/// `root` or the nearest process below it that runs the program `name`.
pub fn descendant(root: u32, name: &str) -> Option<u32> {
    let all = processes();
    let mut level: Vec<&Entry> = all.iter().filter(|entry| entry.id == root).collect();
    // Launchers add few levels. An ID in use again could close a circle.
    for _ in 0..5 {
        if let Some(found) = level
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(name))
        {
            return Some(found.id);
        }
        level = all
            .iter()
            .filter(|entry| level.iter().any(|parent| parent.id == entry.parent))
            .collect();
    }
    None
}

/// Whether the process has the file open. Asking neither locks the file nor reads it.
pub fn opened_by(file: &Path, process: u32) -> bool {
    let Ok(file) = File::options()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(file)
    else {
        return false;
    };
    // FILE_PROCESS_IDS_USING_FILE_INFORMATION: the number of IDs, and from the next pointer on
    // the IDs. A lock file has few users.
    let mut list = [0usize; 65];
    let mut status = IO_STATUS_BLOCK::default();
    // SAFETY: the handle is open, and the buffer has the size and the alignment of the list.
    let result = unsafe {
        NtQueryInformationFile(
            file.as_raw_handle(),
            &mut status,
            list.as_mut_ptr().cast(),
            size_of_val(&list) as u32,
            FileProcessIdsUsingFileInformation,
        )
    };
    if result < 0 {
        return false;
    }
    let count = (list[0] as u32 as usize).min(list.len() - 1);
    list[1..=count].contains(&(process as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_belongs_to_the_processes_that_have_it_open() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.lock");
        let file = File::create(&path).unwrap();
        file.lock().unwrap();
        let own = std::process::id();
        assert!(opened_by(&path, own));
        assert!(!opened_by(&path, own + 1));
        assert!(!opened_by(&folder.path().join("missing"), own));
    }

    #[test]
    fn finds_a_program_below_another_one() {
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "ping.exe -n 20 127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let start = std::time::Instant::now();
        let found = loop {
            let found = descendant(child.id(), "PING.EXE");
            if found.is_some() || start.elapsed().as_secs() > 10 {
                break found;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        let own = descendant(std::process::id(), "ping.exe");
        let itself = descendant(child.id(), "cmd.exe");
        let _ = std::process::Command::new("taskkill.exe")
            .args(["/f", "/t", "/pid", &child.id().to_string()])
            .output();
        child.wait().unwrap();
        assert!(found.is_some() && found != Some(child.id()));
        assert!(own.is_some());
        assert_eq!(itself, Some(child.id()));
    }
}
