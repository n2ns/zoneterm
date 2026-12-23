use crate::host::{self, Query, ssh};
use std::cmp::Ordering;
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    /// Git ignores it, but not the folder that it is in.
    pub ignored: bool,
}

#[cfg(test)]
pub fn list(host: &str, path: &str) -> Result<Vec<String>, String> {
    Query::default().list(host, path).map(names)
}

#[cfg(test)]
fn names(entries: Vec<Entry>) -> Vec<String> {
    entries.into_iter().map(|entry| entry.name).collect()
}

pub fn entries(host: &str, path: &str) -> Result<Vec<Entry>, String> {
    Query::default().entries(host, path)
}

impl Query {
    /// The folders in `path`.
    pub fn list(&self, host: &str, path: &str) -> Result<Vec<Entry>, String> {
        read_level(self, host, path, false)
    }

    pub fn entries(&self, host: &str, path: &str) -> Result<Vec<Entry>, String> {
        read_level(self, host, path, true)
    }
}

/// The records that `host::list_directory` describes, or `None` when the folder cannot be read.
fn records(
    query: &Query,
    host: &str,
    directory: &str,
    include_files: bool,
) -> std::io::Result<Option<Vec<u8>>> {
    if ssh::alias(host).is_some() {
        let files = if include_files { "1" } else { "" };
        let args = ["list-directory", directory, files];
        return host::run_helper(query, host, &args, Duration::from_secs(30));
    }
    #[cfg(windows)]
    if host == host::windows::NAME {
        return host::windows::list_directory(directory, include_files).map(Some);
    }
    let mut command = host::command(host, "/").ok_or(std::io::ErrorKind::InvalidInput)?;
    let output = query.run(host::list_directory(&mut command, directory, include_files))?;
    Ok(output.status.success().then_some(output.stdout))
}

fn read_level(
    query: &Query,
    host: &str,
    path: &str,
    include_files: bool,
) -> Result<Vec<Entry>, String> {
    if !path.starts_with('/') || path.starts_with("//") || path.contains('\0') {
        return Err(if cfg!(windows) {
            tr!("请选择 Linux 绝对路径", "Choose an absolute Linux path")
        } else {
            tr!("请选择绝对路径", "Choose an absolute path")
        }
        .into());
    }

    let directory = format!("{}/", path.trim_end_matches('/'));
    let wsl = cfg!(windows) && ssh::alias(host).is_none() && host != host::windows::NAME;
    // Keep the picker query directory-only.
    let records =
        records(query, host, &directory, include_files).map_err(|error| match error.kind() {
            std::io::ErrorKind::InvalidInput if wsl => {
                tr!("WSL 发行版名称无效", "Invalid WSL distribution name").to_owned()
            }
            std::io::ErrorKind::InvalidInput => tr!("主机名称无效", "Invalid host name").into(),
            std::io::ErrorKind::TimedOut if wsl => {
                tr!("读取 WSL 目录超时", "Reading the WSL folder timed out.").into()
            }
            std::io::ErrorKind::TimedOut => {
                tr!("读取目录超时", "Reading the folder timed out.").into()
            }
            std::io::ErrorKind::Unsupported => tr!(
                "暂不支持浏览此 SSH 主机的目录",
                "Browsing folders is not supported on this SSH host yet."
            )
            .into(),
            _ if wsl => tr!("无法启动 WSL", "Could not start WSL").into(),
            _ => tr_fmt!(
                "无法读取目录 · {error}",
                "Could not read the folder · {error}"
            ),
        })?;
    let records = records.ok_or(tr!(
        "无法读取目录，请检查目录是否存在及访问权限",
        "Could not read this folder. Check the path and permissions."
    ))?;
    Ok(parse_entries(&records))
}

fn parse_entries(bytes: &[u8]) -> Vec<Entry> {
    // The first empty record ends the entries.
    let mut records = bytes.split(|&b| b == 0);
    let entries = records.by_ref().take_while(|record| !record.is_empty());
    let mut entries: Vec<_> = entries
        .filter_map(|record| {
            let (tag, bytes) = record.split_first()?;
            let name = std::str::from_utf8(bytes).ok()?;
            let is_dir = match tag {
                b'd' => true,
                b'f' => false,
                _ => return None,
            };
            (!name.is_empty()).then(|| (is_dir, name.to_lowercase(), name))
        })
        .collect();
    let mut ignored: std::collections::HashSet<_> = records.collect();
    // In an ignored folder every entry is ignored. Someone who opens it wants to see them.
    if ignored.contains(&b"."[..]) {
        ignored.clear();
    }
    // Fold once per entry. Original spelling breaks ties independently of find order.
    entries.sort_unstable_by(|(a_dir, a, left), (b_dir, b, right)| {
        b_dir
            .cmp(a_dir)
            .then_with(|| natural_cmp(a, b))
            .then_with(|| left.cmp(right))
    });
    entries
        .into_iter()
        .map(|(is_dir, _, name)| Entry {
            name: name.to_owned(),
            is_dir,
            ignored: ignored.contains(format!("./{name}").as_bytes()),
        })
        .collect()
}

fn natural_cmp(mut a: &str, mut b: &str) -> Ordering {
    fn number(s: &str) -> (&str, &str) {
        let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let (digits, rest) = s.split_at(end);
        (digits.trim_start_matches('0'), rest)
    }

    while let (Some(x), Some(y)) = (a.chars().next(), b.chars().next()) {
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let (n, rest_a) = number(a);
            let (m, rest_b) = number(b);
            // Compare significant lengths before digits, without an integer size limit.
            let order = (n.len(), n).cmp(&(m.len(), m));
            if !order.is_eq() {
                return order;
            }
            a = rest_a;
            b = rest_b;
        } else if x != y {
            return x.cmp(&y);
        } else {
            a = &a[x.len_utf8()..];
            b = &b[y.len_utf8()..];
        }
    }
    a.len().cmp(&b.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_linux_names_intact() {
        let output = "d项目 A & B\0d.hidden\0dline\nbreak\0d-flag\0";
        assert_eq!(
            names(parse_entries(output.as_bytes())),
            ["-flag", ".hidden", "line\nbreak", "项目 A & B"]
        );
        assert!(parse_entries(b"").is_empty());
    }

    #[test]
    fn marks_what_git_ignores_unless_it_ignores_the_folder_itself() {
        let ignored = |output: &[u8]| {
            let entries = parse_entries(output).into_iter();
            names(entries.filter(|entry| entry.ignored).collect())
        };
        let listed = b"dsrc\0dtarget\0fa\nb\0fdraft\0\0".as_slice();
        assert!(ignored(listed).is_empty());
        let found = [listed, b"./target\0./a\nb\0"].concat();
        assert_eq!(ignored(&found), ["target", "a\nb"]);
        assert!(ignored(&[listed, b".\0./target\0./src\0"].concat()).is_empty());
    }

    #[test]
    fn orders_names_naturally_without_changing_spelling() {
        let output = "dProject10\0d_projects\0dproject2\0d.hidden\0dBeta\0dalpha\0dProject2\0";
        assert_eq!(
            names(parse_entries(output.as_bytes())),
            [
                ".hidden",
                "_projects",
                "alpha",
                "Beta",
                "Project2",
                "project2",
                "Project10"
            ]
        );
    }

    #[test]
    fn natural_order_starts_with_folders_and_preserves_type_like_prefixes() {
        let entries = parse_entries(b"fd10\0df10\0fd2\0df2\0fline\nbreak\0");
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.is_dir, e.name.as_str()))
                .collect::<Vec<_>>(),
            [
                (true, "f2"),
                (true, "f10"),
                (false, "d2"),
                (false, "d10"),
                (false, "line\nbreak")
            ]
        );
    }

    #[test]
    fn compares_multiple_numeric_runs_without_overflow() {
        assert!(natural_cmp("项目002-v3", "项目2-v10").is_lt());
        assert!(natural_cmp("a000b", "a0b").is_eq());
        assert!(natural_cmp(&"9".repeat(80), &"1".repeat(81)).is_lt());
    }

    #[test]
    fn rejects_non_linux_paths_and_options() {
        for path in [
            r"C:\Users",
            r"\\wsl$\Ubuntu_26",
            "//host/share",
            "-exec",
            "",
        ] {
            assert!(list("Ubuntu_26", path).is_err());
        }
        assert!(list("--shutdown", "/").is_err());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn lists_local_folders_and_files() {
        let temporary = tempfile::tempdir().unwrap();
        let dir = temporary.path();
        std::fs::create_dir(dir.join("sub dir")).unwrap();
        std::fs::write(dir.join("it's 图.txt"), "").unwrap();
        std::os::unix::fs::symlink(dir.join("sub dir"), dir.join("link")).unwrap();
        std::os::unix::fs::symlink(dir.join("missing"), dir.join("broken")).unwrap();
        let path = dir.to_str().unwrap();
        let listed = entries(crate::host::TEST_HOST, path);
        let folders = list(crate::host::TEST_HOST, path);
        let file = list(crate::host::TEST_HOST, &format!("{path}/it's 图.txt"));
        let entry = |name: &str, is_dir| Entry {
            name: name.into(),
            is_dir,
            ignored: false,
        };
        assert_eq!(
            listed.unwrap(),
            [
                entry("link", true),
                entry("sub dir", true),
                entry("broken", false),
                entry("it's 图.txt", false)
            ]
        );
        assert_eq!(folders.unwrap(), ["link", "sub dir"]);
        assert!(file.is_err());
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires WSL Ubuntu_26"]
    fn lists_wsl_root() {
        let dirs = list("Ubuntu_26", "/").unwrap();
        assert!(dirs.iter().any(|name| name == "home"));
        assert!(dirs.iter().any(|name| name == "bin"));
        assert!(dirs.iter().all(|name| !name.contains('/')));
        let root = entries("Ubuntu_26", "/").unwrap();
        assert!(root.iter().any(|e| e.name == "bin" && e.is_dir));
        let etc = entries("Ubuntu_26", "/etc").unwrap();
        assert!(etc.iter().any(|e| e.name == "passwd" && !e.is_dir));
        assert!(
            !list("Ubuntu_26", "/etc")
                .unwrap()
                .iter()
                .any(|name| name == "passwd")
        );
        assert!(list("Ubuntu_26", "/etc/passwd").is_err());
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution with Git"]
    fn wsl_marks_what_git_ignores() {
        let host = crate::host::TEST_HOST;
        let run = |script: &str| {
            let mut command = crate::host::command(host, "/").unwrap();
            let output = command.args(["/bin/sh", "-c", script]).output().unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap()
        };
        let root = run(
            "d=$(mktemp -d) && cd $d && git init -q && mkdir -p dist/sub vendor src && \
             printf 'dist/\n*.log\nvendor/\n:odd\n' > .gitignore && \
             touch a.log :odd ./-x.log kept.log vendor/kept README && \
             git add -f vendor/kept kept.log && printf %s $d",
        );
        let ignored = |path: &str| {
            let entries = entries(host, path).map(|entries| entries.into_iter());
            entries.map(|entries| names(entries.filter(|e| e.ignored).collect()))
        };
        let found = ignored(&root);
        let inside = ignored(&format!("{root}/dist"));
        let folders = Query::default().list(host, &root);
        let outside = ignored("/etc");
        run(&format!("rm -rf {root}"));
        assert_eq!(found.unwrap(), ["dist", "-x.log", ":odd", "a.log"]);
        assert!(inside.unwrap().is_empty() && outside.unwrap().is_empty());
        let folders = folders.unwrap().into_iter().filter(|e| e.ignored);
        assert_eq!(names(folders.collect()), ["dist"]);
    }

    #[test]
    #[cfg(windows)]
    #[ignore = "requires the Ubuntu_26 WSL distribution"]
    fn an_unreadable_entry_does_not_hide_the_others() {
        let host = crate::host::TEST_HOST;
        let list = |path: &str| {
            entries(host, path).map(|found| {
                found
                    .into_iter()
                    .map(|e| (e.name, e.is_dir))
                    .collect::<Vec<_>>()
            })
        };
        let run = |script: &str| {
            let mut command = crate::host::command(host, "/").unwrap();
            let output = command.args(["/bin/sh", "-c", script]).output().unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap()
        };
        let root = run(
            "d=$(mktemp -d) && cd $d && mkdir -p 'a dir' closed/inner && touch file && \
             ln -s closed/inner link && chmod 000 closed && printf %s $d",
        );
        let found = list(&root);
        let closed = list(&format!("{root}/closed"));
        run(&format!("chmod 700 {root}/closed && rm -r {root}"));
        let names = [
            ("a dir", true),
            ("closed", true),
            ("file", false),
            ("link", false),
        ];
        assert_eq!(
            found.unwrap(),
            names.map(|(name, dir)| (name.to_owned(), dir))
        );
        assert!(closed.is_err());
        assert!(list(&root).is_err());
    }
}
