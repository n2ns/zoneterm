//! Files as the words that a shell or an AI client on a host reads.
use super::{Host, Query};
use std::path::PathBuf;
#[cfg(windows)]
use std::path::{Component, Path, Prefix};

// Use the distribution's actual mount points. Pass file names
// as separate arguments to keep them out of shell code.
#[cfg(windows)]
const CONVERT: &str = r#"for file do
    path=$(/usr/bin/wslpath -au "$file") && [ -e "$path" ] || exit 1
    printf "%s\000" "$path"
done"#;

#[cfg(windows)]
fn supported(path: &Path, host: &Host) -> bool {
    if !path.is_absolute() || !path.to_str().is_some_and(|s| !s.contains(char::is_control)) {
        return false;
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => true,
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            (server.eq_ignore_ascii_case("wsl$") || server.eq_ignore_ascii_case("wsl.localhost"))
                && matches!(host, Host::Wsl(distro) if share.eq_ignore_ascii_case(distro))
        }
        _ => false,
    }
}

fn valid_path(path: &str) -> bool {
    path.starts_with('/') && !path.starts_with("//") && !path.contains(char::is_control)
}

fn shell_word(path: &str) -> String {
    format!("'{}'", path.replace('\'', "'\\''"))
}

/// A Windows path as one word of the Command Prompt if `cmd`, or else of PowerShell, which also
/// ends a string at a typographic quote.
fn windows_word(path: &str, cmd: bool) -> String {
    if cmd {
        let mut word = String::from("\"");
        for (i, c) in path.char_indices() {
            // The Command Prompt puts the value of a variable in place of `%NAME%`, also in
            // quotes. Outside of them, a caret makes this another name and then goes away. After
            // a backslash, the quote would not end the string for the program that gets it.
            if c == '%' && path[..i].contains('%') && !path[..i].ends_with('\\') {
                word += "\"^%\"";
            } else {
                word.push(c);
            }
        }
        return word + "\"";
    }
    let mut word = String::from("'");
    for c in path.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            word.push(c);
        }
        word.push(c);
    }
    word + "'"
}

/// Insert a file of `host` as a draft, into its shell or into an AI client if `ai`. A shell of
/// Windows itself can be the Command Prompt, which `cmd` tells.
pub fn file_reference(host: &Host, path: &str, ai: bool, cmd: bool) -> Option<String> {
    match host {
        Host::Windows => Some(windows_reference(path, cmd)),
        _ => reference(path, ai),
    }
}

/// Files dropped from the desktop of this computer, as words for a shell on `host`. See
/// `file_reference` for `cmd`.
pub fn dropped_files(
    query: &Query,
    host: &Host,
    files: &[PathBuf],
    cmd: bool,
) -> Result<String, &'static str> {
    match host {
        Host::Windows => windows_words(files, cmd),
        Host::Ssh(_) => upload(query, host, files),
        _ => convert(query, host, files),
    }
}

/// The most that one drop uploads. Larger files are better copied with a tool that shows progress.
const MAX_UPLOAD: u64 = 100 << 20;

/// Copy the files to the host, whose shells cannot read this computer.
fn upload(query: &Query, host: &Host, files: &[PathBuf]) -> Result<String, &'static str> {
    let unreadable = tr!("无法读取拖入的文件", "Could not read the dropped files.");
    let mut total = 0;
    let mut sources = Vec::new();
    for path in files {
        let info = std::fs::metadata(path).map_err(|_| unreadable)?;
        if !info.is_file() {
            return Err(tr!(
                "SSH 终端只接受文件，不接受文件夹",
                "SSH terminals accept files, but not folders."
            ));
        }
        total += info.len();
        let name = path.file_name().and_then(|name| name.to_str());
        let name = name.filter(|name| !name.contains(char::is_control));
        sources.push((path, name.ok_or(unreadable)?));
    }
    if total > MAX_UPLOAD {
        return Err(tr!(
            "拖入的文件超过 100 MiB，请用 scp 等工具传输",
            "The dropped files exceed 100 MiB. Use a tool such as scp to copy them."
        ));
    }
    let mut words = Vec::new();
    for (path, name) in sources {
        let mut file = std::fs::File::open(path).map_err(|_| unreadable)?;
        let path = super::server::upload(query, host, name, &mut file)
            .ok()
            .filter(|path| valid_path(path))
            .ok_or(tr!(
                "无法将文件上传到 SSH 主机",
                "Could not upload the files to the SSH host."
            ))?;
        words.push(shell_word(&path));
    }
    Ok(words.join(" "))
}

/// Insert a file of Windows itself into one of its shells as a draft.
fn windows_reference(path: &str, cmd: bool) -> String {
    let path = super::windows::native(path);
    format!("{} ", windows_word(&path, cmd))
}

/// Dropped files as words for a shell of Windows itself.
fn windows_words(files: &[PathBuf], cmd: bool) -> Result<String, &'static str> {
    let words: Option<Vec<_>> = files
        .iter()
        .map(|file| {
            let path = file.to_str().filter(|p| !p.contains(char::is_control))?;
            Some(windows_word(path, cmd))
        })
        .collect();
    words.map(|words| words.join(" ")).ok_or(tr!(
        "无法读取拖入的文件",
        "Could not read the dropped files."
    ))
}

/// Insert a reference as a draft, without submitting it or accepting a CLI suggestion.
fn reference(path: &str, ai: bool) -> Option<String> {
    if !valid_path(path) {
        return None;
    }
    if !ai {
        return Some(format!("{} ", shell_word(path)));
    }
    if path.contains(char::is_whitespace) || path.contains(['"', '\\']) {
        return Some(format!(
            " @\"{}\" ",
            path.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    }
    Some(format!(" @{path} "))
}

#[cfg(windows)]
fn shell_words(output: &[u8], count: usize) -> Option<String> {
    let fields = std::str::from_utf8(output).ok()?.strip_suffix('\0')?;
    let mut words = Vec::new();
    for path in fields.split('\0') {
        if !valid_path(path) {
            return None;
        }
        words.push(shell_word(path));
    }
    (words.len() == count).then(|| words.join(" "))
}

/// Shells on macOS run on this machine, so a dropped path needs no conversion.
#[cfg(not(windows))]
fn convert(_query: &Query, _host: &Host, files: &[PathBuf]) -> Result<String, &'static str> {
    let words: Option<Vec<_>> = files
        .iter()
        .map(|file| {
            let path = file.to_str().filter(|path| valid_path(path))?;
            file.exists().then(|| shell_word(path))
        })
        .collect();
    words
        .filter(|words| !words.is_empty())
        .map(|words| words.join(" "))
        .ok_or(tr!(
            "无法读取拖入的文件",
            "Could not read the dropped files."
        ))
}

#[cfg(windows)]
fn convert(query: &Query, host: &Host, files: &[PathBuf]) -> Result<String, &'static str> {
    if files.is_empty() || !files.iter().all(|p| supported(p, host)) {
        return Err(tr!(
            "请拖入本机磁盘或当前 WSL 发行版中的文件",
            "Drop files from a local drive or the current WSL distribution."
        ));
    }
    let mut command = super::command(host, "/")
        .ok_or(tr!("WSL 发行版名称无效", "Invalid WSL distribution name."))?;
    let output = query
        .run(
            command
                .args(["/bin/sh", "-c", CONVERT, "n2n-drop"])
                .args(files),
        )
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::TimedOut => tr!(
                "WSL 文件路径转换超时",
                "WSL file path conversion timed out."
            ),
            _ => tr!(
                "无法启动 WSL 转换文件路径",
                "Could not start WSL to convert file paths."
            ),
        })?;
    if !output.status.success() {
        return Err(tr!(
            "当前 WSL 无法访问拖入的文件",
            "WSL cannot access the dropped files."
        ));
    }
    shell_words(&output.stdout, files.len()).ok_or(tr!(
        "WSL 返回的文件路径无效",
        "WSL returned invalid file paths."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_shells_get_a_quoted_windows_path() {
        assert_eq!(
            windows_reference("/D:/a %TEMP% %b", true),
            r#""D:\a %TEMP"^%" "^%"b" "#
        );
        assert_eq!(
            windows_reference("/D:/a b/x.rs", true),
            "\"D:\\a b\\x.rs\" "
        );
        assert_eq!(windows_reference("/D:/it's.rs", false), r"'D:\it''s.rs' ");
        let files = [r"D:\a\1.txt", "C:\\\u{2019}2"].map(PathBuf::from);
        assert_eq!(
            windows_words(&files, false).unwrap(),
            "'D:\\a\\1.txt' 'C:\\\u{2019}\u{2019}2'"
        );
    }

    #[test]
    fn references_preserve_the_path_and_never_submit_input() {
        assert_eq!(reference("/src/lib.rs", true).unwrap(), " @/src/lib.rs ");
        assert_eq!(
            reference("/a b/图.png", true).unwrap(),
            " @\"/a b/图.png\" "
        );
        assert_eq!(reference("/a b/o'k", false).unwrap(), r"'/a b/o'\''k' ");
        for bad in ["relative", "//host/file", "/a\rb", "/a\nb", "/a\x1b[201~"] {
            assert!(reference(bad, true).is_none() && reference(bad, false).is_none());
        }
    }

    #[cfg(windows)]
    #[test]
    fn quotes_each_path_without_commands_or_control_sequences() {
        assert_eq!(
            shell_words("/mnt/d/中文 图.png\0/tmp/it's $(test)&!\0".as_bytes(), 2).unwrap(),
            r"'/mnt/d/中文 图.png' '/tmp/it'\''s $(test)&!'"
        );
        for bad in [
            "//share/x\0",
            "relative\0",
            "/ok\0/bad\0",
            "/tmp/\nls\0",
            "/tmp/\x1b[201~\0",
            "/missing",
        ] {
            assert!(shell_words(bad.as_bytes(), 1).is_none());
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn local_files_are_quoted_and_missing_ones_refused() {
        let temporary = tempfile::tempdir().unwrap();
        let dir = temporary.path().to_owned();
        let file = dir.join("it's 图.png");
        std::fs::write(&file, "").unwrap();
        let query = Query::default();
        let host = &Host::Local;
        let quoted = convert(&query, host, &[file.clone(), dir.clone()]);
        let missing = convert(&query, host, &[dir.join("missing")]);
        let path = dir.to_str().unwrap();
        assert_eq!(
            quoted.unwrap(),
            format!(r"'{path}/it'\''s 图.png' '{path}'")
        );
        assert!(missing.is_err());
        assert!(convert(&query, host, &[PathBuf::from("relative")]).is_err());
        assert!(convert(&query, host, &[]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn rejects_other_distros_network_shares_and_control_characters() {
        let ubuntu = Host::Wsl("Ubuntu_26".into());
        for valid in [
            r"D:\1 2.jpg",
            r"\\wsl.localhost\Ubuntu_26\home\x",
            r"\\WSL$\ubuntu_26\tmp",
        ] {
            assert!(supported(Path::new(valid), &ubuntu));
        }
        for invalid in [
            r"D:relative",
            r"\\wsl$\Ubuntu\home",
            r"\\server\Ubuntu_26\tmp",
            r"\\.\COM1",
            "D:\\x\ry",
        ] {
            assert!(!supported(Path::new(invalid), &ubuntu));
        }
    }
}
