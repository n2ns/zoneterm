//! The user's OpenSSH client configuration. The system `ssh` evaluates it for one host without
//! connecting, so `Include`, `Match` and defaults mean the same here as in OpenSSH.
use super::proxy::{self, Proxy};
use crate::app_name;
use russh::MethodKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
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

/// What `ssh` would be told to connect to: a name of the configuration, and for a jump host
/// what its user's `ProxyJump` sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub alias: String,
    user: Option<String>,
    port: Option<u16>,
    /// The jump hosts before this one, which replace those that the configuration names.
    jump: Option<String>,
}

impl Target {
    pub fn new(alias: &str) -> Self {
        Self {
            alias: alias.to_owned(),
            user: None,
            port: None,
            jump: None,
        }
    }

    /// The last host of a `ProxyJump` list, which is reached through the others.
    fn last_jump(list: &str) -> Option<Self> {
        let (jump, last) = match list.rsplit_once(',') {
            Some((jump, last)) => (Some(jump.to_owned()), last),
            None => (None, list),
        };
        let last = last.trim_start_matches("ssh://").trim_end_matches('/');
        let (user, address) = match last.rsplit_once('@') {
            Some((user, address)) => (Some(user.to_owned()), address),
            None => (None, last),
        };
        let (host, port) = if let Some(rest) = address.strip_prefix('[') {
            let (host, port) = rest.split_once(']')?;
            (host, port.strip_prefix(':'))
        } else {
            match address.split_once(':') {
                // An address of IPv6 without brackets has no port.
                Some((host, port)) if !port.contains(':') => (host, Some(port)),
                _ => (address, None),
            }
        };
        let port = port.map(str::parse).transpose().ok()?;
        super::valid_alias(host).then(|| Self {
            alias: host.to_owned(),
            user,
            port,
            jump,
        })
    }

    pub fn arguments(&self) -> Vec<String> {
        let mut arguments = vec!["-G".to_owned()];
        let port = self.port.map(|port| port.to_string());
        for (option, value) in [("-l", &self.user), ("-p", &port), ("-J", &self.jump)] {
            if let Some(value) = value {
                arguments.extend([option.to_owned(), value.clone()]);
            }
        }
        arguments.push(self.alias.clone());
        arguments
    }

    /// Tells this server and login from others. A jump host that nothing sets apart from the
    /// host of that name shares its connections.
    pub fn key(&self) -> String {
        self.arguments()[1..].join(" ")
    }
}

#[derive(Debug)]
pub(super) struct Config {
    pub target: Target,
    /// The host that the user opens. It differs from the target for a jump host.
    pub opens: String,
    pub proxy: Option<Proxy>,
    pub host: String,
    pub port: u16,
    pub user: String,
    /// The name that known host files record for this server.
    pub known_name: String,
    /// The name without the port, if `known_name` has one.
    pub portless_name: Option<String>,
    pub known_hosts: Vec<PathBuf>,
    /// How many of them, from the first, are the user's own.
    pub own_files: usize,
    /// The file for new host keys, unless the user wants none recorded.
    pub record: Option<PathBuf>,
    /// The user's lists of revoked host keys.
    pub revoked: Vec<PathBuf>,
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

/// Sites that only serve Git repositories and open no shell.
const CODE_SITES: [&str; 10] = [
    "github.com",
    "ssh.github.com",
    "gist.github.com",
    "gitlab.com",
    "altssh.gitlab.com",
    "bitbucket.org",
    "codeberg.org",
    "gitee.com",
    "ssh.dev.azure.com",
    "vs-ssh.visualstudio.com",
];

fn code_site(name: &str) -> bool {
    CODE_SITES
        .iter()
        .any(|site| site.eq_ignore_ascii_case(name))
}

/// The hosts of `~/.ssh/config` in file order. Names of a `Host` line with one `HostName` for all
/// of them share an entry, unless another line has settings for only some. Patterns and sites that
/// open no shell are left out.
pub fn hosts() -> Vec<Vec<String>> {
    std::env::home_dir().map_or_else(Vec::new, |home| {
        let directory = home.join(".ssh");
        hosts_in(&directory.join("config"), &directory)
    })
}

fn hosts_in(file: &Path, directory: &Path) -> Vec<Vec<String>> {
    let mut hosts = Vec::new();
    let mut lines = Vec::new();
    read_hosts(file, directory, 0, &mut hosts, &mut lines);
    let separate = |names: &[String]| {
        lines.iter().any(|line| {
            let named = names.iter().filter(|name| applies(line, name)).count();
            (1..names.len()).contains(&named)
        })
    };
    let hosts = hosts.into_iter().filter(|names| !names.is_empty());
    hosts
        .flat_map(|names| {
            if separate(&names) {
                names.into_iter().map(|name| vec![name]).collect()
            } else {
                vec![names]
            }
        })
        .collect()
}

/// Whether the patterns of a `Host` line include `name`.
fn applies(patterns: &[String], name: &str) -> bool {
    let any = |mut patterns: std::vec::IntoIter<&str>| patterns.any(|p| matches_pattern(p, name));
    let (excluded, included): (Vec<_>, Vec<_>) = patterns
        .iter()
        .map(String::as_str)
        .partition(|p| p.starts_with('!'));
    let excluded: Vec<_> = excluded.iter().map(|p| &p[1..]).collect();
    any(included.into_iter()) && !any(excluded.into_iter())
}

/// Add the entries of `file` to `hosts` and the patterns that it has settings for to `lines`.
fn read_hosts(
    file: &Path,
    directory: &Path,
    depth: usize,
    hosts: &mut Vec<Vec<String>>,
    lines: &mut Vec<Vec<String>>,
) {
    let Ok(text) = std::fs::read(file) else {
        return;
    };
    // The entries of the current `Host` line, one for each name, until its `HostName`.
    let mut current = 0..0;
    for line in String::from_utf8_lossy(&text).lines() {
        let words = words(line);
        let Some((keyword, values)) = words.split_first() else {
            continue;
        };
        if keyword.eq_ignore_ascii_case("host") {
            current = hosts.len()..hosts.len();
            for name in values {
                if super::valid_alias(name)
                    && !name.contains(['*', '?', '!'])
                    && !code_site(name)
                    && !hosts.iter().any(|names| names.contains(name))
                {
                    hosts.push(vec![name.clone()]);
                }
            }
            current.end = hosts.len();
            lines.push(values.to_vec());
        } else if keyword.eq_ignore_ascii_case("match") {
            current = 0..0;
            // The other criteria do not tell the names of an entry apart.
            for pair in values.windows(2) {
                if pair[0].eq_ignore_ascii_case("originalhost") {
                    lines.push(pair[1].split(',').map(str::to_owned).collect());
                }
            }
        } else if keyword.eq_ignore_ascii_case("hostname") {
            // The first value counts. One with `%h` differs for each name.
            let entries = std::mem::replace(&mut current, 0..0);
            if !entries.is_empty() && !values.iter().any(|name| name.contains('%')) {
                let first = entries.start;
                let mut names: Vec<_> = hosts.drain(entries).flatten().collect();
                if values.iter().any(|name| code_site(name)) {
                    names.clear();
                }
                hosts.insert(first, names);
            }
        } else if keyword.eq_ignore_ascii_case("include") && depth < INCLUDE_DEPTH {
            for pattern in values {
                for file in included(pattern, directory) {
                    read_hosts(&file, directory, depth + 1, hosts, lines);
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

/// The files an `Include` value names. Its components may be patterns.
fn included(pattern: &str, directory: &Path) -> Vec<PathBuf> {
    let path = match pattern.strip_prefix("~/") {
        Some(rest) => directory.parent().unwrap_or(directory).join(rest),
        None => directory.join(pattern),
    };
    let mut files = vec![PathBuf::new()];
    for component in path.components() {
        let name = component.as_os_str().to_string_lossy();
        if !name.contains(['*', '?']) {
            files.iter_mut().for_each(|file| file.push(component));
            continue;
        }
        files = files
            .iter()
            .filter_map(|folder| std::fs::read_dir(folder).ok())
            .flatten()
            .flatten()
            .filter(|entry| {
                let file = entry.file_name();
                let file = file.to_string_lossy();
                (name.starts_with('.') || !file.starts_with('.')) && matches_pattern(&name, &file)
            })
            .map(|entry| entry.path())
            .collect();
        files.sort();
    }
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

/// The configuration of `target`, followed by those of the jump hosts on the way to it, the
/// nearest to it first. Finding a loop here keeps logins from waiting for each other.
pub(super) fn route(target: Target) -> Result<Vec<Arc<Config>>, String> {
    let opens = target.alias.clone();
    let mut route: Vec<Arc<Config>> = Vec::new();
    let mut next = Some(target);
    while let Some(target) = next {
        if route.iter().any(|config| config.target == target) {
            return Err(tr_fmt!(
                "SSH 配置有误 · 跳板机 {} 又要经过自己连接",
                "Invalid SSH configuration · the jump host {} is reached through itself",
                target.alias
            ));
        }
        let mut config = resolve(&target)?;
        config.opens = opens.clone();
        next = match &config.proxy {
            Some(Proxy::Jump(jump)) => Some(jump.clone()),
            _ => None,
        };
        route.push(config.into());
    }
    Ok(route)
}

/// Ask the system `ssh` for the configuration of `target`. It prints it without connecting.
fn resolve(target: &Target) -> Result<Config, String> {
    #[cfg(test)]
    if let Some(text) = super::test_server::configuration(target) {
        return parse(target, &text, &std::env::temp_dir());
    }
    let mut command = Command::new(crate::platform::paths::ssh());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command
        .args(target.arguments())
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
    parse(target, &String::from_utf8_lossy(&output.stdout), &home)
}

fn parse(target: &Target, text: &str, home: &Path) -> Result<Config, String> {
    let alias = target.alias.as_str();
    let values = |key: &str| {
        text.lines()
            .filter_map(|line| line.trim_end().split_once(' '))
            .filter(|(name, _)| *name == key)
            .map(|(_, value)| value)
            .collect::<Vec<_>>()
    };
    let value = |key| values(key).first().copied();
    let enabled = |key| value(key).is_none_or(|v| !matches!(v, "no" | "false"));
    let host = value("hostname").unwrap_or(alias).to_owned();
    let port = value("port").and_then(|p| p.parse().ok()).unwrap_or(22);
    let user = value("user").unwrap_or_default().to_owned();
    let (known_name, portless_name) = match value("hostkeyalias") {
        Some(name) => (name.to_owned(), None),
        None if port == 22 => (host.clone(), None),
        None => (format!("[{host}]:{port}"), Some(host.clone())),
    };
    let token = |name| {
        Some(match name {
            '%' => "%".to_owned(),
            'd' => home.to_string_lossy().into_owned(),
            'h' => host.clone(),
            'n' => alias.to_owned(),
            'p' => port.to_string(),
            'r' => user.clone(),
            'k' => value("hostkeyalias").unwrap_or(alias).to_owned(),
            'u' => std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).ok()?,
            'l' => local_name()?,
            'L' => local_name()?.split('.').next()?.to_owned(),
            _ => return None,
        })
    };
    // Of the two, `ssh` prints only the one that counts.
    let proxy = if let Some(list) = value("proxyjump").filter(|list| *list != "none") {
        let list = proxy::expand(list, token)?;
        let jump = Target::last_jump(&list).ok_or_else(|| {
            tr_fmt!(
                "SSH 配置有误 · 无法识别跳板机 {list}",
                "Invalid SSH configuration · unknown jump host {list}"
            )
        })?;
        Some(Proxy::Jump(jump))
    } else if let Some(command) = value("proxycommand").filter(|command| *command != "none") {
        if value("proxyusefdpass").is_some_and(|v| matches!(v, "yes" | "true")) {
            return Err(tr!(
                concat!(app_name!(), " 不支持 ProxyUseFdpass"),
                concat!(app_name!(), " does not support ProxyUseFdpass.")
            )
            .into());
        }
        Some(Proxy::Command(proxy::expand(command, token)?))
    } else {
        None
    };
    let expand = |path: &str| {
        let path = path.replace(
            "__PROGRAMDATA__",
            &std::env::var("PROGRAMDATA").unwrap_or_default(),
        );
        let path = expand_tokens(&path, token);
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
    let revoked = match value("revokedhostkeys") {
        None | Some("none") => Vec::new(),
        Some(list) => {
            let mut files = files("revokedhostkeys");
            // What stands before the first full path must not be left out.
            let named = paths(list).join(" ").len();
            let rest = list[..list.len() - named].trim_end();
            if !rest.is_empty() {
                files.push(rest.into());
            }
            files
        }
    };
    let mut known_hosts = files("userknownhostsfile");
    // Windows prints `/dev/null` as `nul`.
    let discard = value("userknownhostsfile")
        .and_then(|list| list.split(' ').next())
        .is_none_or(|first| ["none", "nul", "/dev/null"].contains(&&*first.to_ascii_lowercase()));
    let record = known_hosts.first().filter(|_| !discard).cloned();
    let own_files = known_hosts.len();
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
        target: target.clone(),
        opens: alias.to_owned(),
        proxy,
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
        portless_name,
        known_hosts,
        own_files,
        record,
        revoked,
        hash_names: value("hashknownhosts").is_some_and(|v| matches!(v, "yes" | "true")),
        agent,
    })
}

/// Replace the `%` tokens that `token` knows and the variables in `${}` that are set. `ssh -G`
/// prints the names of identity files without doing so.
fn expand_tokens(text: &str, token: impl Fn(char) -> Option<String>) -> String {
    let mut expanded = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['%', '$']) {
        expanded.push_str(&rest[..at]);
        rest = &rest[at..];
        let variable = rest
            .strip_prefix("${")
            .and_then(|rest| rest.split_once('}'));
        let (value, length) = match (rest[1..].chars().next(), variable) {
            (_, Some((name, _))) => (std::env::var(name).ok(), name.len() + 3),
            (Some(name), None) if rest.starts_with('%') => (token(name), 1 + name.len_utf8()),
            _ => (None, 1),
        };
        match value {
            Some(value) => expanded.push_str(&value),
            None => expanded.push_str(&rest[..length]),
        }
        rest = &rest[length..];
    }
    expanded + rest
}

/// The name of this machine, as OpenSSH gets it from the system.
fn local_name() -> Option<String> {
    let mut command = Command::new("hostname");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command.stdin(Stdio::null()).output().ok()?;
    Some(String::from_utf8(output.stdout).ok()?.trim().to_owned())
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
        std::fs::write(ssh.join("conf.d/b.conf"), "Host beta github.com\n").unwrap();
        // A file that includes itself must not loop.
        std::fs::write(
            ssh.join("conf.d/a.conf"),
            "Host alpha\nInclude conf.d/a.conf\nInclude ~/.ssh/project?/*/config\n",
        )
        .unwrap();
        for project in ["projects/b", "projects/a", "projects/.hidden", "other/c"] {
            let folder = ssh.join(project);
            std::fs::create_dir_all(&folder).unwrap();
            let name = project.replace(['/', '.'], "-");
            std::fs::write(folder.join("config"), format!("Host {name}\n")).unwrap();
        }
        std::fs::write(ssh.join("conf.d/c.txt"), "Host ignored\n").unwrap();
        std::fs::write(
            ssh.join("extra"),
            "Host\textra\nHost work\n HostName GitHub.com\nHost gitlab.com\nUser git\n\
             Host left right\nUser me\nHost east west\nHostName %h.example\n",
        )
        .unwrap();
        let hosts = hosts_in(&ssh.join("config"), &ssh);
        let hosts: Vec<_> = hosts.iter().map(|names| names.join(" ")).collect();
        assert_eq!(
            hosts,
            [
                "one",
                "two",
                "four",
                "alpha",
                "projects-a",
                "projects-b",
                "beta",
                "extra",
                "left",
                "right",
                "east",
                "west",
                "five"
            ]
        );
    }

    #[test]
    fn names_with_settings_of_their_own_are_separate_hosts() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        let text = "Host vm1 vm2\nHostName 127.0.0.1\nHost vm2\nPort 2222\n\
                    Host same 192.0.2.1\nHostName 192.0.2.1\nHost same 192.0.2.1\nUser me\n";
        std::fs::write(&config, text).unwrap();
        assert_eq!(
            hosts_in(&config, root.path()),
            [vec!["vm1"], vec!["vm2"], vec!["same", "192.0.2.1"]]
        );
    }

    #[test]
    fn patterns_separate_the_hosts_they_configure() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        for (line, separate) in [
            ("Host *2", true),
            ("Host * !vm1", true),
            ("Match originalhost vm2,vm3", true),
            ("Match user me originalhost !vm1,*", true),
            ("Host *", false),
            ("Host vm*", false),
            ("Match host 127.0.0.1", false),
        ] {
            let text = format!("Host vm1 vm2\nHostName 127.0.0.1\n{line}\nPort 2222\n");
            std::fs::write(&config, text).unwrap();
            let count = if separate { 2 } else { 1 };
            assert_eq!(hosts_in(&config, root.path()).len(), count, "{line}");
        }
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
            &Target::new("box"),
            "user root\r\nhostname 192.0.2.9\r\nport 2200\r\nstricthostkeychecking ask\r\n\
             passwordauthentication no\r\npubkeyauthentication true\r\nidentitiesonly yes\r\n\
             identityagent none\r\nconnecttimeout 4\r\nproxycommand none\r\n\
             identityfile ~/.ssh/key\r\nidentityfile /keys/%h-%r\r\n\
             identityfile ${PATH}/%%h\r\nidentityfile /keys/%u-%L\r\n\
             identityfile ${N2N_UNSET}/%x\r\n\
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
        let name = local_name().unwrap();
        let short = name.split('.').next().unwrap();
        let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap();
        assert!(!short.is_empty() && !user.is_empty());
        assert_eq!(
            config.identities,
            [
                home.join(".ssh/key"),
                "/keys/192.0.2.9-root".into(),
                format!("{}/%h", std::env::var("PATH").unwrap()).into(),
                format!("/keys/{user}-{short}").into(),
                "${N2N_UNSET}/%x".into(),
            ]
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
            &Target::new("box"),
            "hostname h\nport 2200\nhostkeyalias Lab\nstricthostkeychecking accept-new\n",
            home,
        )
        .unwrap();
        assert_eq!(config.known_name, "Lab");
        let key = |text: &str| {
            let text = format!("hostname h\nport 2200\nidentityfile /keys/%k\n{text}");
            parse(&Target::new("box"), &text, home)
                .unwrap()
                .identities
                .remove(0)
        };
        assert_eq!(key("hostkeyalias Lab\n"), PathBuf::from("/keys/Lab"));
        // OpenSSH uses the name on the command line here, not the one it connects to.
        assert_eq!(key(""), PathBuf::from("/keys/box"));
        assert!(config.revoked.is_empty());
        let revoked = |list: &str| {
            let text = format!("revokedhostkeys {list}\n");
            parse(&Target::new("box"), &text, home).unwrap().revoked
        };
        assert!(revoked("none").is_empty());
        assert_eq!(revoked("keys"), [PathBuf::from("keys")]);
        assert_eq!(
            revoked("~/.ssh/revoked /etc/my keys"),
            [home.join(".ssh/revoked"), "/etc/my keys".into()]
        );
        let both = [PathBuf::from("/etc/revoked"), "my keys".into()];
        assert_eq!(revoked("my keys /etc/revoked"), both);
        assert_eq!(config.unknown, Unknown::Accept);
        assert_eq!(
            parse(&Target::new("box"), "hostname h\n", home)
                .unwrap()
                .known_name,
            "h"
        );
        let strict = parse(&Target::new("box"), "stricthostkeychecking true\n", home).unwrap();
        assert_eq!(strict.unknown, Unknown::Refuse);
        assert_eq!(
            parse(&Target::new("box"), "connecttimeout 0\n", home)
                .unwrap()
                .timeout,
            CONNECT_TIMEOUT
        );
        let ordered = "preferredauthentications gssapi-with-mic,password,publickey\n";
        assert_eq!(
            parse(&Target::new("box"), ordered, home).unwrap().methods,
            [MethodKind::Password, MethodKind::PublicKey]
        );
        // Keys are not recorded in the system's file when the user's file is disabled.
        for discard in ["nul", "none", "/dev/null", "NUL /b"] {
            let text = format!("userknownhostsfile {discard}\nglobalknownhostsfile /etc/known\n");
            let config = parse(&Target::new("box"), &text, home).unwrap();
            assert_eq!(config.record, None);
            assert_eq!(config.known_hosts.last().unwrap(), Path::new("/etc/known"));
        }
    }

    #[test]
    fn reads_jump_hosts_and_proxy_commands() {
        let read = |text: &str| {
            let text = format!("hostname 192.0.2.9\nuser me\nport 2200\n{text}\n");
            parse(&Target::new("box"), &text, Path::new("/home/me")).map(|config| config.proxy)
        };
        let jump = |list: &str| match read(&format!("proxyjump {list}")) {
            Ok(Some(Proxy::Jump(target))) => target.arguments().join(" "),
            other => panic!("{list}: {other:?}"),
        };
        for (list, arguments) in [
            ("gate", "-G gate"),
            ("me@gate:2222", "-G -l me -p 2222 gate"),
            ("ssh://me@gate:2222/", "-G -l me -p 2222 gate"),
            ("a,b@c:1,gate", "-G -J a,b@c:1 gate"),
            ("me@[::1]:23", "-G -l me -p 23 ::1"),
            ("[2001:db8::1]", "-G 2001:db8::1"),
            ("%r@gate-%h", "-G -l me gate-192.0.2.9"),
            (r"corp\me@corp@gate", r"-G -l corp\me@corp gate"),
        ] {
            assert_eq!(jump(list), arguments, "{list}");
        }
        for list in ["-oProxyCommand=x", "me@", "gate:port", "[::1", "%x", "%"] {
            assert!(read(&format!("proxyjump {list}")).is_err(), "{list}");
        }
        assert_eq!(
            read("proxycommand nc -X 5 '%h' %p %r %n 100%% $HOME"),
            Ok(Some(Proxy::Command(
                "nc -X 5 '192.0.2.9' 2200 me box 100% $HOME".into()
            )))
        );
        assert_eq!(read("proxyjump none\nproxycommand none"), Ok(None));
        assert!(read("proxycommand nc %h\nproxyusefdpass yes").is_err());
        // A host name must not add to the command.
        let host = Target::new("box$(id)");
        assert!(parse(&host, "proxycommand nc %h %p\n", Path::new("/")).is_err());
    }
}
