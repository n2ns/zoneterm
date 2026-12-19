use crate::host::Query;
use std::cmp::Ordering;

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
}

pub fn list(host: &str, path: &str) -> Result<Vec<String>, String> {
    Query::default().list(host, path)
}

fn names(entries: Vec<Entry>) -> Vec<String> {
    entries.into_iter().map(|entry| entry.name).collect()
}

pub fn entries(host: &str, path: &str) -> Result<Vec<Entry>, String> {
    Query::default().entries(host, path)
}

impl Query {
    pub fn list(&self, host: &str, path: &str) -> Result<Vec<String>, String> {
        Ok(names(read_level(self, host, path, false)?))
    }

    pub fn entries(&self, host: &str, path: &str) -> Result<Vec<Entry>, String> {
        read_level(self, host, path, true)
    }
}

fn read_level(
    query: &Query,
    host: &str,
    path: &str,
    include_files: bool,
) -> Result<Vec<Entry>, String> {
    if !path.starts_with('/') || path.starts_with("//") || path.contains('\0') {
        return Err(tr!("请选择 Linux 绝对路径", "Choose an absolute Linux path").into());
    }

    // A trailing slash requires a directory. With -xtype d, find includes symlinks to
    // directories without following them recursively.
    let directory = format!("{}/", path.trim_end_matches('/'));
    let mut find = crate::host::command(host, "/")
        .ok_or(tr!("WSL 发行版名称无效", "Invalid WSL distribution name"))?;
    find.arg("/usr/bin/find")
        .arg(directory)
        .args(["-mindepth", "1", "-maxdepth", "1"])
        .args(["-xtype", "d", "-printf", r"d%f\0"]);
    // Tag each NUL-delimited record. Keep the picker query directory-only.
    if include_files {
        find.args(["-o", "-printf", r"f%f\0"]);
    }
    let output = query.run(&mut find).map_err(|error| match error.kind() {
        std::io::ErrorKind::TimedOut => {
            tr!("读取 WSL 目录超时", "Reading the WSL folder timed out.")
        }
        _ => tr!("无法启动 WSL", "Could not start WSL"),
    })?;
    if !output.status.success() {
        return Err(tr!(
            "无法读取目录，请检查目录是否存在及访问权限",
            "Could not read this folder. Check the path and permissions."
        )
        .into());
    }
    Ok(parse_entries(&output.stdout))
}

fn parse_entries(bytes: &[u8]) -> Vec<Entry> {
    let mut entries: Vec<_> = bytes
        .split(|&b| b == 0)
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
}
