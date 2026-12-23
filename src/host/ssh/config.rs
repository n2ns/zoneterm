//! The user's OpenSSH client configuration. The system `ssh` evaluates it for one host without
//! connecting, so `Include`, `Match` and defaults mean the same here as in OpenSSH.
use russh::MethodKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Files may include each other. OpenSSH stops at the same depth.
const INCLUDE_DEPTH: usize = 16;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// What to do with a server whose key is not recorded.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Unknown {
    Ask,
    Accept,
    Refuse,
}

#[derive(Debug)]
pub(super) struct Config {
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The name that known host files record for this server.
    pub known_name: String,
    pub known_hosts: Vec<PathBuf>,
    /// The file for new host keys, unless the user wants none recorded.
    pub record: Option<PathBuf>,
    /// Record the hash of a server's name instead of the name.
    pub hash_names: bool,
    pub unknown: Unknown,
    /// How to log in, in order of preference.
    pub methods: Vec<MethodKind>,
    pub identities: Vec<PathBuf>,
    pub identities_only: bool,
    /// The socket or pipe of the key agent.
    pub agent: Option<PathBuf>,
    pub timeout: Duration,
}

/// The hosts that `~/.ssh/config` names, in file order and without patterns.
pub fn hosts() -> Vec<String> {
    let mut hosts = Vec::new();
    if let Some(home) = std::env::home_dir() {
        let directory = home.join(".ssh");
        read_hosts(&directory.join("config"), &directory, 0, &mut hosts);
    }
    hosts
}

fn read_hosts(file: &Path, directory: &Path, depth: usize, hosts: &mut Vec<String>) {
    let Ok(text) = std::fs::read(file) else {
        return;
    };
    for line in String::from_utf8_lossy(&text).lines() {
        let words = words(line);
        let Some((keyword, values)) = words.split_first() else {
            continue;
        };
        if keyword.eq_ignore_ascii_case("host") {
            for name in values {
                if super::valid_alias(name)
                    && !name.contains(['*', '?', '!'])
                    && !hosts.contains(name)
                {
                    hosts.push(name.clone());
                }
            }
        } else if keyword.eq_ignore_ascii_case("include") && depth < INCLUDE_DEPTH {
            for pattern in values {
                for file in included(pattern, directory) {
                    read_hosts(&file, directory, depth + 1, hosts);
                }
            }
        }
    }
}

/// Split a configuration line at blanks and the optional `=` after the keyword. Quotes group
/// a value that contains blanks.
fn words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut rest = line.trim_start();
    while !rest.is_empty() && !rest.starts_with('#') {
        let word;
        if let Some(quoted) = rest.strip_prefix('"') {
            (word, rest) = quoted.split_once('"').unwrap_or((quoted, ""));
        } else {
            let end = rest
                .find(|c: char| c.is_whitespace() || (c == '=' && words.is_empty()))
                .unwrap_or(rest.len());
            (word, rest) = rest.split_at(end);
        }
        words.push(word.to_owned());
        rest = rest.trim_start();
        if words.len() == 1 {
            rest = rest.strip_prefix('=').unwrap_or(rest).trim_start();
        }
    }
    words
}

/// The files an `Include` value names. Its last component may be a pattern.
fn included(pattern: &str, directory: &Path) -> Vec<PathBuf> {
    let path = match pattern.strip_prefix("~/") {
        Some(rest) => directory.parent().unwrap_or(directory).join(rest),
        None => directory.join(pattern),
    };
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Vec::new();
    };
    if !name.contains(['*', '?']) {
        return vec![path];
    }
    let mut files: Vec<_> = path
        .parent()
        .and_then(|parent| std::fs::read_dir(parent).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let file = entry.file_name();
            let file = file.to_string_lossy();
            (name.starts_with('.') || !file.starts_with('.')) && matches_pattern(name, &file)
        })
        .map(|entry| entry.path())
        .collect();
    files.sort();
    files
}

/// Match OpenSSH's `*` and `?`, ignoring ASCII case.
pub(super) fn matches_pattern(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    // Where to continue after the last `*` takes one more character.
    let mut retry = None;
    while t < text.len() {
        if pattern.get(p) == Some(&'*') {
            retry = Some((p + 1, t));
            p += 1;
        } else if pattern
            .get(p)
            .is_some_and(|c| *c == '?' || c.eq_ignore_ascii_case(&text[t]))
        {
            p += 1;
            t += 1;
        } else if let Some((after, taken)) = retry {
            retry = Some((after, taken + 1));
            (p, t) = (after, taken + 1);
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|c| *c == '*')
}

/// Ask the system `ssh` for the configuration of `alias`. It prints it without connecting.
pub(super) fn resolve(alias: &str) -> Result<Config, String> {
    #[cfg(test)]
    if let Some(text) = super::test_server::configuration(alias) {
        return parse(alias, &text, &std::env::temp_dir());
    }
    let mut command = Command::new(crate::platform::paths::ssh());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command
        .args(["-G", alias])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| {
            tr_fmt!(
                "无法运行系统自带的 ssh 来读取配置 · {error}",
                "Could not run the system ssh to read its configuration · {error}"
            )
        })?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(tr_fmt!(
            "SSH 配置有误 · {}",
            "Invalid SSH configuration · {}",
            message.trim()
        ));
    }
    let home = std::env::home_dir().unwrap_or_default();
    parse(alias, &String::from_utf8_lossy(&output.stdout), &home)
}

fn parse(alias: &str, text: &str, home: &Path) -> Result<Config, String> {
    let values = |key: &str| {
        text.lines()
            .filter_map(|line| line.trim_end().split_once(' '))
            .filter(|(name, _)| *name == key)
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
    };
    let value = |key| values(key).first().copied();
    let enabled = |key| value(key).is_none_or(|v| !matches!(v, "no" | "false"));
    if ["proxyjump", "proxycommand"]
        .iter()
        .any(|key| value(key).is_some_and(|v| v != "none"))
    {
        return Err(tr!(
            "这台主机要经过跳板机或代理命令连接，N2N 暂不支持",
            "This host connects through a jump host or proxy command, which N2N does not support yet."
        )
        .into());
    }
    let host = value("hostname").unwrap_or(alias).to_owned();
    let port = value("port").and_then(|p| p.parse().ok()).unwrap_or(22);
    let user = value("user").unwrap_or_default().to_owned();
    let known_name = match value("hostkeyalias") {
        Some(name) => name.to_owned(),
        None if port == 22 => host.clone(),
        None => format!("[{host}]:{port}"),
    };
    let expand = |path: &str| {
        let path = path.replace(
            "__PROGRAMDATA__",
            &std::env::var("PROGRAMDATA").unwrap_or_default(),
        );
        let path = path
            .replace("%d", &home.to_string_lossy())
            .replace("%h", &host)
            .replace("%n", alias)
            .replace("%p", &port.to_string())
            .replace("%r", &user)
            .replace("%k", &known_name)
            .replace("%%", "%");
        match path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(path),
        }
    };
    let files = |key| {
        paths(value(key).unwrap_or_default())
            .into_iter()
            .map(|path| expand(&path))
            .collect::<Vec<_>>()
    };
    let mut known_hosts = files("userknownhostsfile");
    // Windows prints `/dev/null` as `nul`.
    let discard = value("userknownhostsfile")
        .and_then(|list| list.split(' ').next())
        .is_none_or(|first| ["none", "nul", "/dev/null"].contains(&&*first.to_ascii_lowercase()));
    let record = known_hosts.first().filter(|_| !discard).cloned();
    known_hosts.extend(files("globalknownhostsfile"));
    let methods = value("preferredauthentications")
        .unwrap_or("publickey,keyboard-interactive,password")
        .split(',')
        .filter_map(|name| {
            let (method, key) = match name {
                "publickey" => (MethodKind::PublicKey, "pubkeyauthentication"),
                "keyboard-interactive" => (
                    MethodKind::KeyboardInteractive,
                    "kbdinteractiveauthentication",
                ),
                "password" => (MethodKind::Password, "passwordauthentication"),
                _ => return None,
            };
            enabled(key).then_some(method)
        })
        .collect();
    let agent = match value("identityagent") {
        Some("none") => None,
        None | Some("SSH_AUTH_SOCK") => crate::platform::paths::ssh_agent(),
        Some(path) => match path.strip_prefix('$') {
            Some(name) => std::env::var_os(name).map(PathBuf::from),
            None => Some(expand(path)),
        },
    };
    Ok(Config {
        unknown: match value("stricthostkeychecking") {
            Some("yes" | "true") => Unknown::Refuse,
            Some("accept-new" | "no" | "off" | "false") => Unknown::Accept,
            _ => Unknown::Ask,
        },
        methods,
        identities: values("identityfile")
            .into_iter()
            .filter(|path| *path != "none")
            .map(expand)
            .collect(),
        identities_only: value("identitiesonly").is_some_and(|v| matches!(v, "yes" | "true")),
        timeout: value("connecttimeout")
            .and_then(|v| v.parse().ok())
            // Zero is OpenSSH's default, which leaves the limit to the system.
            .filter(|seconds| *seconds > 0)
            .map_or(CONNECT_TIMEOUT, Duration::from_secs),
        host,
        port,
        user,
        known_name,
        known_hosts,
        record,
        hash_names: value("hashknownhosts").is_some_and(|v| matches!(v, "yes" | "true")),
        agent,
    })
}

/// Split a list of paths at blanks. OpenSSH prints them without quotes, so a part that does
/// not begin like a path belongs to the one before it.
fn paths(list: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for part in list.split(' ') {
        let begins = part.starts_with(['/', '~', '%', '_']) || part.get(1..2) == Some(":");
        match paths.last_mut() {
            Some(path) if !begins => {
                path.push(' ');
                path.push_str(part);
            }
            _ if begins => paths.push(part.to_owned()),
            _ => {}
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_named_hosts_and_follows_includes() {
        let root = tempfile::tempdir().unwrap();
        let ssh = root.path().join(".ssh");
        std::fs::create_dir_all(ssh.join("conf.d")).unwrap();
        std::fs::write(
            ssh.join("config"),
            "# Host comment\r\nServerAliveInterval 5\r\nHost one two *.example !three\r\n\
             \tHostName 192.0.2.1\nhost=\"four\" one\nInclude conf.d/*.conf ~/.ssh/extra missing\n\
             HOST five # six\nHost -oProxyCommand=x\nMatch host seven\n",
        )
        .unwrap();
        std::fs::write(ssh.join("conf.d/b.conf"), "Host beta\n").unwrap();
        // A file that includes itself must not loop.
        std::fs::write(
            ssh.join("conf.d/a.conf"),
            "Host alpha\nInclude conf.d/a.conf\n",
        )
        .unwrap();
        std::fs::write(ssh.join("conf.d/c.txt"), "Host ignored\n").unwrap();
        std::fs::write(ssh.join("extra"), "Host\textra\n").unwrap();
        let mut hosts = Vec::new();
        read_hosts(&ssh.join("config"), &ssh, 0, &mut hosts);
        assert_eq!(
            hosts,
            ["one", "two", "four", "alpha", "beta", "extra", "five"]
        );
    }

    #[test]
    fn matches_openssh_patterns() {
        for (pattern, text, expected) in [
            ("*", "", true),
            ("*.example.com", "a.b.EXAMPLE.com", true),
            ("*.example.com", "example.com", false),
            ("192.0.2.?", "192.0.2.7", true),
            ("192.0.2.?", "192.0.2.17", false),
            ("a*b*c", "aXbYbZc", true),
            ("a*b*c", "aXbYbZ", false),
            ("host", "host2", false),
        ] {
            assert_eq!(matches_pattern(pattern, text), expected, "{pattern} {text}");
        }
    }

    #[test]
    fn reads_the_printed_configuration() {
        let home = Path::new("/home/me");
        let config = parse(
            "box",
            "user root\r\nhostname 192.0.2.9\r\nport 2200\r\nstricthostkeychecking ask\r\n\
             passwordauthentication no\r\npubkeyauthentication true\r\nidentitiesonly yes\r\n\
             identityagent none\r\nconnecttimeout 4\r\nproxycommand none\r\n\
             identityfile ~/.ssh/key\r\nidentityfile /keys/%h-%r\r\n\
             userknownhostsfile C:\\Users\\Some One/.ssh/known_hosts /b\r\n\
             globalknownhostsfile /etc/ssh/known\r\n",
            home,
        )
        .unwrap();
        assert_eq!(
            (config.host.as_str(), config.port, config.user.as_str()),
            ("192.0.2.9", 2200, "root")
        );
        assert_eq!(config.known_name, "[192.0.2.9]:2200");
        assert_eq!(config.unknown, Unknown::Ask);
        assert!(config.identities_only && config.agent.is_none());
        assert_eq!(
            config.methods,
            [MethodKind::PublicKey, MethodKind::KeyboardInteractive]
        );
        assert_eq!(config.record.as_ref(), config.known_hosts.first());
        assert_eq!(config.timeout, Duration::from_secs(4));
        assert_eq!(
            config.identities,
            [home.join(".ssh/key"), "/keys/192.0.2.9-root".into()]
        );
        assert_eq!(
            config.known_hosts,
            [
                PathBuf::from("C:\\Users\\Some One/.ssh/known_hosts"),
                "/b".into(),
                "/etc/ssh/known".into()
            ]
        );
    }

    #[test]
    fn uses_the_recorded_name_and_policy() {
        let home = Path::new("/home/me");
        let config = parse(
            "box",
            "hostname h\nport 2200\nhostkeyalias Lab\nstricthostkeychecking accept-new\n",
            home,
        )
        .unwrap();
        assert_eq!(config.known_name, "Lab");
        assert_eq!(config.unknown, Unknown::Accept);
        assert_eq!(parse("box", "hostname h\n", home).unwrap().known_name, "h");
        let strict = parse("box", "stricthostkeychecking true\n", home).unwrap();
        assert_eq!(strict.unknown, Unknown::Refuse);
        assert_eq!(
            parse("box", "connecttimeout 0\n", home).unwrap().timeout,
            CONNECT_TIMEOUT
        );
        let ordered = "preferredauthentications gssapi-with-mic,password,publickey\n";
        assert_eq!(
            parse("box", ordered, home).unwrap().methods,
            [MethodKind::Password, MethodKind::PublicKey]
        );
        // Keys are not recorded in the system's file when the user's file is disabled.
        for discard in ["nul", "none", "/dev/null", "NUL /b"] {
            let text = format!("userknownhostsfile {discard}\nglobalknownhostsfile /etc/known\n");
            let config = parse("box", &text, home).unwrap();
            assert_eq!(config.record, None);
            assert_eq!(config.known_hosts.last().unwrap(), Path::new("/etc/known"));
        }
        for proxy in ["proxyjump gate", "proxycommand nc %h %p"] {
            assert!(parse("box", proxy, home).is_err());
        }
    }
}
