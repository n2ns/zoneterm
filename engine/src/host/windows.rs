//! Shells of the Windows PC itself: PowerShell and the Command Prompt. Its paths are kept as
//! `/C:/Users/me`, so folders are handled as on every other host, and `/` lists the drives.
use super::{FileRead, Shell};
use std::path::PathBuf;

#[cfg(windows)]
pub(crate) mod clients;

/// The name of this host in saved settings and workspace roots. No WSL distribution can have it.
pub(super) const NAME: &str = "windows:local";

/// `path` as Windows writes it. The list of drives has no path there.
pub fn native(path: &str) -> String {
    let path = path.trim_matches('/').replace('/', r"\");
    if path.ends_with(':') {
        path + r"\"
    } else {
        path
    }
}

/// The path kept for the absolute path `native` on a drive.
pub fn from_native(native: &str) -> Option<String> {
    let native = native.strip_prefix(r"\\?\").unwrap_or(native);
    let (drive, rest) = native.split_once(':')?;
    let letter = drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic();
    if !letter || !rest.starts_with(['\\', '/']) || rest.contains(char::is_control) {
        return None;
    }
    let path = format!(
        "/{}:{}",
        drive.to_ascii_uppercase(),
        rest.replace('\\', "/")
    );
    Some(path.trim_end_matches('/').to_owned())
}

/// `path` for a program, or `None` for the list of drives.
pub(super) fn file(path: &str) -> Option<PathBuf> {
    let native = native(path);
    from_native(&native).map(|_| native.into())
}

/// `remembered` if that folder still exists, else the user's home.
pub(super) fn start_directory(remembered: Option<&str>) -> Option<String> {
    if let Some(path) = remembered
        && file(path).is_some_and(is_folder)
    {
        return Some(path.to_owned());
    }
    from_native(std::env::home_dir()?.to_str()?)
}

/// Whether `path` is a folder that answers soon. A network drive can be offline.
fn is_folder(path: PathBuf) -> bool {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || tx.send(path.is_dir()));
    rx.recv_timeout(std::time::Duration::from_secs(1))
        .unwrap_or(false)
}

/// List `directory` as the records that `list_directory` of the other hosts writes. Entries
/// that Windows hides as its own are left out.
#[cfg(windows)]
pub(crate) fn list_directory(directory: &str, include_files: bool) -> std::io::Result<Vec<u8>> {
    use crate::platform::job::Job;
    use std::os::windows::{fs::MetadataExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, GetLogicalDrives,
    };
    const OWN: u32 = FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
    let mut records = Vec::new();
    let mut add = |kind: u8, name: &str| {
        records.push(kind);
        records.extend_from_slice(name.as_bytes());
        records.push(0);
    };
    let Some(directory) = file(directory) else {
        // SAFETY: GetLogicalDrives has no arguments and only returns a bit for each letter.
        let drives = unsafe { GetLogicalDrives() };
        for letter in (0..26).filter(|bit| drives & (1 << bit) != 0) {
            add(b'd', &format!("{}:", char::from(b'A' + letter as u8)));
        }
        return Ok(records);
    };
    for entry in std::fs::read_dir(&directory)?.flatten() {
        let (Ok(metadata), Ok(name)) = (entry.metadata(), entry.file_name().into_string()) else {
            continue;
        };
        if metadata.file_attributes() & OWN == OWN {
            continue;
        }
        // A link counts as what it points to.
        let is_dir = metadata.is_dir() || metadata.is_symlink() && entry.path().is_dir();
        if is_dir {
            add(b'd', &name);
        } else if include_files {
            add(b'f', &name);
        }
    }
    let mut names = b".\0".to_vec();
    for record in records.split_inclusive(|&byte| byte == 0) {
        names.extend_from_slice(b"./");
        names.extend_from_slice(&record[1..]);
    }
    let mut git = std::process::Command::new("git");
    std::os::windows::process::CommandExt::creation_flags(&mut git, 0x0800_0000); // CREATE_NO_WINDOW
    records.push(0);
    // The installed git.exe starts another one, which must end with it.
    let job = Job::new()?;
    records.extend(n2n_protocol::ignored::ignored(
        git.current_dir(&directory),
        names,
        |child| {
            let _ = job.assign(child.as_raw_handle());
        },
    ));
    Ok(records)
}

pub(super) fn read_file(path: &str, limit: usize) -> FileRead {
    use std::io::Read;
    let Some(path) = file(path) else {
        return FileRead::NotFile;
    };
    match std::fs::metadata(&path) {
        Ok(metadata) if !metadata.is_file() => return FileRead::NotFile,
        Ok(metadata) if metadata.len() > limit as u64 => return FileRead::TooLarge,
        Ok(_) => {}
        Err(_) => return FileRead::Unavailable,
    }
    let mut data = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(limit as u64 + 1).read_to_end(&mut data));
    match read {
        Ok(_) if data.len() > limit => FileRead::TooLarge,
        Ok(_) => FileRead::Data(data),
        Err(_) => FileRead::Unavailable,
    }
}

/// Report the folder with each prompt, after the user's profile has set the prompt up. The
/// process keeps its first directory, so nothing else tells where the shell is.
const PROMPT: &str = "$global:N2NPrompt = $function:prompt; \
function global:prompt { \
$text = & $global:N2NPrompt; \
$folder = $ExecutionContext.SessionState.Path.CurrentFileSystemLocation.ProviderPath; \
[char]27 + ']9;9;' + $folder + [char]27 + '\\' + $text }";

/// Put the wrappers of the AI clients first again after the profile, before the clients it added.
const CLIENT_PATH: &str = "if ($env:N2N_BIN) { $env:PATH = (@($env:N2N_BIN) + \
@($env:PATH -split ';' | Where-Object { $_ -ne $env:N2N_BIN })) -join ';' }";

/// PowerShell 7 if it is installed.
fn powershell() -> &'static str {
    // The Store installs it as a link that cannot be opened.
    let newer = std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| dir.join("pwsh.exe").symlink_metadata().is_ok())
    });
    if newer { "pwsh.exe" } else { "powershell.exe" }
}

/// What a shell runs when it starts.
pub(crate) enum Start {
    PowerShell,
    CommandPrompt,
    /// PowerShell with these arguments for n2n-server, which starts an AI client. An `overlay`
    /// ends with the client.
    Client {
        args: Vec<String>,
        overlay: bool,
    },
}

/// A shell in `path`.
pub(crate) fn shell(path: &str, start: Start) -> Shell {
    let directory = file(path)
        // This can take as long as a disk needs to start up.
        .filter(|path| path.is_dir())
        .or_else(std::env::home_dir);
    if matches!(start, Start::CommandPrompt) {
        let prompt = std::env::var("PROMPT").unwrap_or_else(|_| "$P$G".into());
        return Shell {
            program: "cmd.exe",
            args: Vec::new(),
            directory,
            // `$e` is Escape and `$P` the folder.
            env: vec![("PROMPT".into(), format!(r"$e]9;9;$P$e\{prompt}"))],
        };
    }
    let mut args = vec!["-NoLogo".to_owned()];
    let mut command = format!("{PROMPT}; {CLIENT_PATH}");
    let mut env = Vec::new();
    let mut stay = true;
    if let Start::Client {
        args: client,
        overlay,
    } = start
    {
        stay = !overlay;
        command.push_str("; & $env:N2N_HELPER");
        for arg in client {
            // The arguments are fixed words and a checked session ID.
            command.push_str(&format!(" '{}'", arg.replace('\'', "''")));
        }
        env.push(("N2N_LAUNCH_DIR".into(), native(path)));
    }
    if stay {
        args.push("-NoExit".into());
    }
    args.extend(["-Command".into(), command]);
    Shell {
        program: powershell(),
        args,
        directory,
        env,
    }
}

/// The folder of a shell's OSC 9;9 report, which may be in quotes.
pub(crate) fn reported_directory(payload: &[u8]) -> Option<String> {
    let path = std::str::from_utf8(payload.strip_prefix(b"9;9;")?).ok()?;
    from_native(path.trim_matches('"'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_keep_one_form_and_return_to_that_of_windows() {
        for (windows, path) in [
            (r"D:\", "/D:"),
            (r"D:\_Dev\项目 A", "/D:/_Dev/项目 A"),
            (r"C:\Users\me", "/C:/Users/me"),
        ] {
            assert_eq!(from_native(windows).as_deref(), Some(path));
            assert_eq!(native(path), windows);
        }
        assert_eq!(from_native(r"\\?\d:\x\").as_deref(), Some("/D:/x"));
        assert_eq!(native("/"), "");
        for other in [
            "",
            "D:",
            "D:relative",
            r"\\server\share",
            "/home/me",
            "D:\\x\ny",
        ] {
            assert_eq!(from_native(other), None, "{other}");
        }
    }

    #[test]
    fn a_client_starts_after_the_profile() {
        let args = ["launch", "claude"].map(str::to_owned);
        for overlay in [false, true] {
            let start = Start::Client {
                args: args.clone().into(),
                overlay,
            };
            let shell = shell("/D:/it's", start);
            assert_eq!(shell.args.iter().any(|arg| arg == "-NoExit"), !overlay);
            let command = shell.args.last().unwrap();
            assert!(command.ends_with("; & $env:N2N_HELPER 'launch' 'claude'"));
            // ConPTY would have to escape it.
            assert!(!command.contains('"'));
            assert_eq!(
                shell.env,
                [("N2N_LAUNCH_DIR".to_owned(), r"D:\it's".to_owned())]
            );
        }
    }

    #[test]
    fn only_a_folder_on_a_drive_is_taken_from_a_report() {
        let folder = Some("/D:/a b".to_owned());
        assert_eq!(reported_directory(br"9;9;D:\a b"), folder);
        assert_eq!(reported_directory(br#"9;9;"D:\a b""#), folder);
        for other in [
            &b"9;4;1;50"[..],
            br"9;9;\\server\share",
            b"9;9;/home/me",
            b"9;D:\\x",
        ] {
            assert_eq!(reported_directory(other), None);
        }
    }

    #[cfg(windows)]
    #[test]
    fn nothing_of_git_outlives_its_job() {
        use std::os::windows::io::AsRawHandle;
        use std::{io::Read, process::Stdio};
        let mut git = std::process::Command::new("git");
        git.args(["hash-object", "--stdin"]);
        let git = git.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = git.spawn().unwrap();
        let job = crate::platform::job::Job::new().unwrap();
        job.assign(child.as_raw_handle()).unwrap();
        // The second process has started when it takes the input.
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        // The pipe ends with its last process, while the input stays open.
        let mut output = child.stdout.take().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(output.read_to_end(&mut Vec::new()).is_ok()));
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(5)), Ok(true));
        child.wait().unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_shell_starts_at_home_when_its_folder_is_gone() {
        let temporary = tempfile::tempdir().unwrap();
        let path = from_native(temporary.path().to_str().unwrap()).unwrap();
        for start in [|| Start::PowerShell, || Start::CommandPrompt] {
            let there = shell(&path, start()).directory;
            assert_eq!(there.as_deref(), Some(temporary.path()));
            let gone = shell(&format!("{path}/missing"), start()).directory;
            assert_eq!(gone, std::env::home_dir());
        }
    }

    #[cfg(windows)]
    #[test]
    fn lists_and_reads_the_files_of_this_pc() {
        let temporary = tempfile::tempdir().unwrap();
        let root = from_native(temporary.path().to_str().unwrap()).unwrap();
        std::fs::create_dir(temporary.path().join("目录 1")).unwrap();
        std::fs::write(temporary.path().join("a.txt"), "hello").unwrap();
        let list = |files| {
            let records = list_directory(&format!("{root}/"), files).unwrap();
            let records = String::from_utf8(records).unwrap();
            let mut names: Vec<_> = records.split_terminator('\0').map(str::to_owned).collect();
            names.sort();
            names
        };
        // An empty record follows the entries.
        assert_eq!(list(false), ["", "d目录 1"]);
        assert_eq!(list(true), ["", "d目录 1", "fa.txt"]);
        let drives = String::from_utf8(list_directory("/", false).unwrap()).unwrap();
        assert!(drives.split_terminator('\0').any(|name| name == "dC:"));
        assert!(list_directory(&format!("{root}/missing/"), true).is_err());

        let git = |args: &[&str]| {
            let mut git = std::process::Command::new("git");
            let status = git.current_dir(temporary.path()).args(args).status();
            assert!(status.unwrap().success());
        };
        git(&["init", "--quiet"]);
        std::fs::write(temporary.path().join(".gitignore"), "目录*\n*.txt\n").unwrap();
        git(&["add", "--force", "a.txt"]);
        let ignored = |path: &str| -> Vec<_> {
            let entries = crate::dirs::entries(&crate::host::Host::Windows, path)
                .unwrap()
                .into_iter();
            entries.filter(|e| e.ignored).map(|e| e.name).collect()
        };
        assert_eq!(ignored(&root), ["目录 1"]);
        std::fs::write(temporary.path().join("目录 1/b.txt"), "").unwrap();
        assert!(ignored(&format!("{root}/目录 1")).is_empty());

        let read = |name: &str, limit| read_file(&format!("{root}/{name}"), limit);
        assert!(matches!(read("a.txt", 5), FileRead::Data(data) if data == b"hello"));
        assert!(matches!(read("a.txt", 4), FileRead::TooLarge));
        assert!(matches!(read("目录 1", 5), FileRead::NotFile));
        assert!(matches!(read("missing", 5), FileRead::Unavailable));

        assert_eq!(start_directory(Some(&root)), Some(root.clone()));
        let home = start_directory(None);
        assert!(home.is_some());
        assert_eq!(start_directory(Some(&format!("{root}/missing"))), home);
        assert_eq!(start_directory(Some("/")), home);
    }
}
