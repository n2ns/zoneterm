//! What a client gets when it starts in a Windows terminal. These are the rules of the shell
//! wrappers in `engine/src/ai/adapters/*/wrapper.sh`, which must change together with them.
//! `shell_test.rs` compares the two.
use crate::{agy, opencode};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[cfg(all(test, unix))]
mod shell_test;

/// The launch of a client, from the user's arguments.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub args: Vec<String>,
    pub env: Vec<(&'static str, String)>,
}

/// What a launch depends on.
pub struct Context<'a> {
    /// The private directory of the terminal.
    pub dir: &'a Path,
    pub home: &'a Path,
    /// The key of the terminal.
    pub key: &'a str,
    /// Whether the client may act without asking.
    pub auto: bool,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    /// What the client prints for these arguments.
    pub ask: &'a dyn Fn(&[&str]) -> String,
}

/// Variables that move the settings of agy. ZoneTerm does not know the settings there.
const AGY_STORES: [&str; 5] = [
    "GEMINI_HOME",
    "ANTIGRAVITY_CONFIG_REL_DIR",
    "ANTIGRAVITY_APP_DATA_DIR",
    "ANTIGRAVITY_EXECUTABLE_DATA_DIR",
    "ANTIGRAVITY_SIDECAR_APP_DATA_DIR",
];

fn uuid(text: &str) -> bool {
    text.len() == 36
        && text
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
}

/// A launch without a prompt or options of its own. `args` follows the options that a wrapper
/// keeps.
fn plain(args: &[&str]) -> bool {
    match args {
        [] | ["--continue" | "--resume"] => true,
        ["--resume" | "--session", id] => uuid(id),
        _ => false,
    }
}

impl Plan {
    /// Run `client` as the user typed it.
    pub fn unchanged(client: &str, args: &[String], env: &dyn Fn(&str) -> Option<String>) -> Self {
        let mut plan = Self {
            args: args.to_vec(),
            env: Vec::new(),
        };
        if client == "agy" {
            plan.set_unset(env, "AGY_CLI_OSC94", "on");
        }
        plan
    }

    pub fn new(client: &str, args: &[String], context: &Context) -> Self {
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        let mut plan = Self::unchanged(client, args, context.env);
        match client {
            "codex" => plan.codex(&words, context),
            "claude" => plan.claude(&words, context),
            "pi" => plan.pi(&words, context),
            "agy" => plan.agy(&words, context),
            "opencode" => plan.opencode(&words, context),
            _ => {}
        }
        plan
    }

    /// Set a variable unless the user has.
    fn set_unset(&mut self, env: &dyn Fn(&str) -> Option<String>, key: &'static str, value: &str) {
        if env(key).is_none_or(|value| value.is_empty()) {
            self.env.push((key, value.into()));
        }
    }

    fn prepend(&mut self, args: &[&str]) {
        self.args.splice(0..0, args.iter().map(|&arg| arg.into()));
    }

    fn codex(&mut self, args: &[&str], context: &Context) {
        if !matches!(args, [] | ["resume" | "fork", ..])
            || !context.dir.join("token").is_file()
            || !(context.ask)(&["--help"]).contains("--no-daemon")
        {
            return;
        }
        if context.auto && (args.len() < 2 || args.len() == 2 && uuid(args[1])) {
            self.prepend(&["--dangerously-bypass-approvals-and-sandbox"]);
        }
        self.prepend(&["--no-daemon"]);
        self.env.push(("OSC7577_TOKEN", context.key.into()));
    }

    fn claude(&mut self, args: &[&str], context: &Context) {
        let mut rest = args;
        while let ["--permission-mode" | "--settings", _, next @ ..] = rest {
            rest = next;
        }
        let plugin = context.dir.join("claude");
        if !plain(rest) || !plugin.is_dir() {
            return;
        }
        // Both --settings and --permission-mode can specify an explicit policy.
        if context.auto && rest.len() == args.len() {
            self.prepend(&["--dangerously-skip-permissions"]);
        }
        self.prepend(&["--plugin-dir", &plugin.to_string_lossy()]);
    }

    fn pi(&mut self, args: &[&str], context: &Context) {
        let extension = context.dir.join("pi.ts");
        let path = extension.to_string_lossy();
        let mut rest = args;
        while let ["-e" | "--extension", name, next @ ..] = rest {
            if *name == path {
                return;
            }
            rest = next;
        }
        if !plain(rest) || !extension.is_file() {
            return;
        }
        self.prepend(&["--extension", &path]);
        if (context.env)("PI_HARDWARE_CURSOR").is_none() {
            self.env.push(("PI_HARDWARE_CURSOR", "1".into()));
        }
        self.env
            .push(("N2N_PI_AUTO", u8::from(context.auto).to_string()));
    }

    /// Settings on the command line stay with the user, without automatic approval.
    fn agy(&mut self, args: &[&str], context: &Context) {
        if !matches!(args, []) && !matches!(args, ["--conversation", id] if uuid(id)) {
            return;
        }
        let moved = |key: &&str| (context.env)(key).is_some_and(|value| !value.is_empty());
        let settings = context.home.join(".gemini/antigravity-cli/settings.json");
        let file = context.dir.join("agy.json");
        if !AGY_STORES.iter().any(moved)
            && let Some(overlay) = agy::settings(&settings.to_string_lossy(), b"")
            // Both of its commands are the user's. Theirs could not be quoted for `cmd /c`.
            && !overlay.starts_with("pipe:")
            && (context.ask)(&["--help"]).contains("--settings ")
            && std::fs::write(&file, overlay).is_ok()
        {
            self.prepend(&["--settings", &file.to_string_lossy()]);
        }
        // Permission policy applies even when the status overlay is unavailable.
        if context.auto {
            self.prepend(&["--dangerously-skip-permissions"]);
        }
    }

    /// Only local interactive V2 launches use the plugin and a private server.
    fn opencode(&mut self, args: &[&str], context: &Context) {
        let known = match args {
            [] | ["-c" | "--continue"] => true,
            ["-s" | "--session", id] => id.starts_with("ses_"),
            _ => false,
        };
        if !known
            || !context.dir.join("opencode/tui.ts").is_file()
            || !(context.ask)(&["--version"]).starts_with("opencode v2.")
        {
            return;
        }
        let overlay = opencode::config(|key| match key {
            "HOME" => Some(context.home.to_string_lossy().into_owned()),
            "N2N_DIR" => Some(context.dir.to_string_lossy().into_owned()),
            key => (context.env)(key),
        });
        if let Some(overlay) = overlay {
            self.env.push(("OPENCODE_CLI_CONFIG_CONTENT", overlay));
        }
        if context.auto {
            self.prepend(&["--auto"]);
        }
        self.prepend(&["--standalone"]);
    }
}

/// What the client that `command` starts prints for `args`. agy writes its help to standard error.
pub fn ask(mut command: Command, args: &[&str]) -> String {
    command
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map(|output| {
            String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).into_owned()
        })
        .unwrap_or_default()
}

/// Folders besides PATH where the installers put the clients.
const OTHER_FOLDERS: [&str; 2] = [".local/bin", ".opencode/bin"];

/// The program that `client` names in the folders of `path`, never one of ZoneTerm itself.
pub fn find(client: &str, path: impl Iterator<Item = PathBuf>, home: &Path) -> Option<PathBuf> {
    path.filter(|folder| folder.is_absolute() && !own_folder(folder))
        .chain(OTHER_FOLDERS.map(|folder| home.join(folder)))
        .flat_map(|folder| ["exe", "cmd"].map(|kind| folder.join(format!("{client}.{kind}"))))
        // An app of the Store is a link that cannot be followed.
        .find(|file| std::fs::symlink_metadata(file).is_ok_and(|file| !file.is_dir()))
}

/// `~/.n2n-server/<id>/bin`, also of another version.
fn own_folder(folder: &Path) -> bool {
    folder.file_name().is_some_and(|name| name == "bin")
        && folder
            .ancestors()
            .nth(2)
            .and_then(Path::file_name)
            .is_some_and(|name| name == ".n2n-server")
}

/// What a `.cmd` file of npm starts, relative to its folder. Without the file in between, Ctrl+C
/// does not ask to end a batch job, and every argument arrives as it is.
#[derive(Debug, PartialEq)]
pub enum Shim {
    Node(String),
    Program(String),
}

pub fn shim(text: &str) -> Option<Shim> {
    let line = text.lines().rfind(|line| line.contains(r#""%dp0%\"#))?;
    let (before, rest) = line.split_once(r#""%dp0%\"#)?;
    let (target, after) = rest.split_once('"')?;
    if after.trim() != "%*" || target.contains('%') {
        return None;
    }
    let before = before.trim_end();
    if before.ends_with(r#""%_prog%""#) {
        // Arguments of Node itself would stand in between.
        Some(Shim::Node(target.into()))
    } else if before.is_empty() && target.to_lowercase().ends_with(".exe") {
        Some(Shim::Program(target.into()))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    struct Terminal {
        root: tempfile::TempDir,
        env: HashMap<&'static str, &'static str>,
        help: &'static str,
        auto: bool,
    }

    impl Terminal {
        fn new(help: &'static str) -> Self {
            let root = tempfile::tempdir().unwrap();
            for folder in ["claude", "opencode"] {
                std::fs::create_dir(root.path().join(folder)).unwrap();
            }
            for file in ["token", "pi.ts", "opencode/tui.ts"] {
                std::fs::write(root.path().join(file), "").unwrap();
            }
            Self {
                root,
                env: HashMap::new(),
                help,
                auto: true,
            }
        }

        fn path(&self, name: &str) -> String {
            self.root.path().join(name).to_str().unwrap().into()
        }

        fn plan(&self, client: &str, args: &[&str]) -> Plan {
            let args: Vec<_> = args.iter().map(|&arg| arg.to_owned()).collect();
            let context = Context {
                dir: self.root.path(),
                home: self.root.path(),
                key: "key",
                auto: self.auto,
                env: &|key| self.env.get(key).map(|&value| value.into()),
                ask: &|_| self.help.into(),
            };
            Plan::new(client, &args, &context)
        }

        fn args(&self, client: &str, args: &[&str]) -> Vec<String> {
            self.plan(client, args).args
        }
    }

    #[test]
    fn codex_runs_its_own_instance_for_sessions_only() {
        let mut terminal = Terminal::new("  --no-daemon");
        let skip = "--dangerously-bypass-approvals-and-sandbox";
        assert_eq!(terminal.args("codex", &[]), ["--no-daemon", skip]);
        assert_eq!(
            terminal.args("codex", &["resume", ID]),
            ["--no-daemon", skip, "resume", ID]
        );
        assert_eq!(
            terminal.args("codex", &["resume", "--last"]),
            ["--no-daemon", "resume", "--last"]
        );
        assert_eq!(terminal.args("codex", &["exec", "x"]), ["exec", "x"]);
        assert_eq!(
            terminal.plan("codex", &[]).env,
            [("OSC7577_TOKEN", "key".to_owned())]
        );
        terminal.auto = false;
        assert_eq!(terminal.args("codex", &[]), ["--no-daemon"]);
        // An older version keeps its arguments.
        terminal.help = "";
        assert_eq!(terminal.plan("codex", &[]), Plan::default());
    }

    #[test]
    fn claude_and_pi_keep_explicit_policies_and_extensions() {
        let mut terminal = Terminal::new("");
        let plugin = terminal.path("claude");
        let prefix = ["--plugin-dir", plugin.as_str()];
        let skip = "--dangerously-skip-permissions";
        assert_eq!(terminal.args("claude", &[]), [prefix[0], prefix[1], skip]);
        assert_eq!(
            terminal.args("claude", &["--resume", ID]),
            [prefix[0], prefix[1], skip, "--resume", ID]
        );
        for args in [
            &["--settings", "user settings.json", "--resume"][..],
            &["--permission-mode", "plan"],
        ] {
            assert_eq!(terminal.args("claude", args), [&prefix, args].concat());
        }
        for args in [
            &["--settings=user.json"][..],
            &["-p", "x"],
            &["--resume", "x"],
        ] {
            assert_eq!(terminal.args("claude", args), args);
        }

        let extension = terminal.path("pi.ts");
        let prefix = ["--extension", extension.as_str()];
        let user = ["-e", "path with spaces.ts", "--session", ID];
        assert_eq!(terminal.args("pi", &user), [&prefix[..], &user].concat());
        let again = [&user[..2], &prefix].concat();
        assert_eq!(terminal.args("pi", &again), again);
        assert_eq!(terminal.args("pi", &["--help"]), ["--help"]);
        let auto = |terminal: &Terminal| terminal.plan("pi", &[]).env;
        assert_eq!(
            auto(&terminal),
            [
                ("PI_HARDWARE_CURSOR", "1".to_owned()),
                ("N2N_PI_AUTO", "1".to_owned())
            ]
        );
        terminal.env.insert("PI_HARDWARE_CURSOR", "");
        terminal.auto = false;
        assert_eq!(auto(&terminal), [("N2N_PI_AUTO", "0".to_owned())]);
        assert_eq!(terminal.args("claude", &[]).len(), 2);
    }

    #[test]
    fn agy_gets_the_overlay_as_a_file() {
        let mut terminal = Terminal::new("  --settings JSON");
        let file = terminal.path("agy.json");
        let skip = "--dangerously-skip-permissions";
        let resume = ["--conversation", ID];
        let prefix = [skip, "--settings", file.as_str()];
        assert_eq!(
            terminal.args("agy", &resume),
            [&prefix[..], &resume].concat()
        );
        let overlay = std::fs::read_to_string(&file).unwrap();
        let overlay: serde_json::Value = serde_json::from_str(&overlay).unwrap();
        assert!(overlay["statusLine"]["command"].is_string());
        for args in [&["--settings", "{}"][..], &["-p", "x"]] {
            assert_eq!(terminal.args("agy", args), args);
        }
        assert_eq!(
            terminal.plan("agy", &["-p"]).env,
            [("AGY_CLI_OSC94", "on".to_owned())]
        );
        // The policy applies without the overlay.
        terminal.env.insert("GEMINI_HOME", "D:/other");
        assert_eq!(terminal.args("agy", &[]), [skip]);
        terminal.env.clear();
        let settings = terminal.root.path().join(".gemini/antigravity-cli");
        std::fs::create_dir_all(&settings).unwrap();
        let command = r#"{"type":"command","command":"mine"}"#;
        let both = format!(r#"{{"statusLine":{command},"title":{command}}}"#);
        std::fs::write(settings.join("settings.json"), both).unwrap();
        assert_eq!(terminal.args("agy", &[]), [skip]);
    }

    #[test]
    fn opencode_gets_its_plugin_only_in_version_2() {
        let mut terminal = Terminal::new("opencode v2.6.4\r\n");
        let id = "ses_012345abcdefABCxyz01234567";
        let plan = terminal.plan("opencode", &["--session", id]);
        assert_eq!(plan.args, ["--standalone", "--auto", "--session", id]);
        let [("OPENCODE_CLI_CONFIG_CONTENT", overlay)] = plan.env.as_slice() else {
            panic!("{plan:?}")
        };
        assert!(overlay.contains("plugins") && overlay.contains("/opencode"));
        let server = ["--server", "http://localhost"];
        assert_eq!(terminal.args("opencode", &server), server);
        terminal.help = "1.9.0";
        assert_eq!(terminal.plan("opencode", &[]), Plan::default());
    }

    #[test]
    fn finds_the_users_client_but_never_a_wrapper() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path();
        let file = |path: &str| {
            let path = home.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, "").unwrap();
            path
        };
        let folders = || {
            [".n2n-server/0/bin", "npm", "tools"]
                .map(|folder| home.join(folder))
                .into_iter()
        };
        file(".n2n-server/0/bin/codex.exe");
        assert_eq!(find("codex", folders(), home), None);
        let installed = file(".local/bin/codex.exe");
        assert_eq!(find("codex", folders(), home), Some(installed));
        let program = file("tools/codex.exe");
        assert_eq!(find("codex", folders(), home), Some(program));
        // The first folder counts. npm also puts a script for other shells there.
        file("npm/codex");
        let script = file("npm/codex.cmd");
        assert_eq!(find("codex", folders(), home), Some(script));
    }

    #[test]
    fn reads_only_plain_npm_shims() {
        let node = "@ECHO off\r\nIF EXIST \"%dp0%\\node.exe\" (\r\n  SET \"_prog=%dp0%\\node.exe\"\r\n) ELSE (\r\n  SET \"_prog=node\"\r\n)\r\n\r\nendLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  \"%dp0%\\node_modules\\@openai\\codex\\bin\\codex.js\" %*\r\n";
        let script = r"node_modules\@openai\codex\bin\codex.js";
        assert_eq!(shim(node), Some(Shim::Node(script.into())));
        let program = "CALL :find_dp0\r\n\"%dp0%\\node_modules\\x\\bin\\claude.exe\"   %*\r\n";
        let target = r"node_modules\x\bin\claude.exe";
        assert_eq!(shim(program), Some(Shim::Program(target.into())));
        for other in [
            node.replace("\"  \"", "\" --no-warnings \""),
            program.replace("%*", "--flag %*"),
            "@node x.js %*".into(),
        ] {
            assert_eq!(shim(&other), None);
        }
    }
}
