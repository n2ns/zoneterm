//! Check a client's resume records in the user's home, without starting the client. Each
//! check reads only metadata: a bounded prefix of a transcript or one database row.
use rusqlite::types::Value;
use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension, ToSql};
use serde::Deserialize;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Whether `client` can resume session `id` in `cwd`, the resolved working directory. With
/// `hibernate`, the session must also be idle. `env` reads the environment that the client
/// would start with: a store moved by one of `store_env` is not the one checked here. An error
/// means that the records could not be read now, for example because a database is locked.
pub fn saved(
    home: &Path,
    client: &str,
    id: &str,
    cwd: &str,
    hibernate: bool,
    store_env: &str,
    env: impl Fn(&str) -> Option<OsString>,
) -> io::Result<bool> {
    if store_env
        .split_whitespace()
        .any(|key| env(key).is_some_and(|value| !value.is_empty()))
    {
        return Ok(false);
    }
    // ZoneTerm already checked the client's format. Allow only a single safe path component.
    let bytes = id.as_bytes();
    if !(1..=128).contains(&bytes.len())
        || !bytes[0].is_ascii_alphanumeric()
        || !bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Ok(false);
    }
    let Some(check) = check(client) else {
        return Ok(false);
    };
    match check(home, id, cwd, hibernate) {
        Err(error) if temporary(&*error) => Err(io::Error::other(error.to_string())),
        checked => Ok(checked.unwrap_or(false)),
    }
}

type Check = fn(&Path, &str, &str, bool) -> Checked;

fn check(client: &str) -> Option<Check> {
    Some(match client {
        "claude" => claude,
        "codex" => codex,
        "pi" => pi,
        "agy" => agy,
        "opencode" => opencode,
        _ => return None,
    })
}

type Checked = Result<bool, Box<dyn std::error::Error>>;

/// Whether the same check can succeed later. Any other error means that the records cannot be
/// used.
fn temporary(error: &(dyn std::error::Error + 'static)) -> bool {
    use io::ErrorKind::*;
    if let Some(error) = error.downcast_ref::<rusqlite::Error>() {
        return matches!(
            error.sqlite_error_code(),
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
        );
    }
    error.downcast_ref::<io::Error>().is_some_and(|error| {
        !matches!(
            error.kind(),
            NotFound
                | PermissionDenied
                | NotADirectory
                | IsADirectory
                | InvalidFilename
                | InvalidInput
        )
    })
}

fn claude(home: &Path, id: &str, cwd: &str, _: bool) -> Checked {
    // Claude replaces each UTF-16 unit of the folder that is no ASCII letter or digit.
    let mut project: String = cwd
        .encode_utf16()
        .map(|unit| match u8::try_from(unit) {
            Ok(byte) if byte.is_ascii_alphanumeric() => byte.into(),
            _ => '-',
        })
        .collect();
    let projects = home.join(".claude/projects");
    let name = format!("{id}.jsonl");
    let mut path = projects.join(&project).join(&name);
    // It cuts a longer name and adds a hash. The record itself tells its folder.
    if project.len() > 200 {
        project.truncate(200);
        project.push('-');
        let mut folders = std::fs::read_dir(projects)?.flatten().filter(|folder| {
            let folder = folder.file_name();
            folder.to_str().is_some_and(|f| f.starts_with(&project))
        });
        let Some(found) = folders.find_map(|folder| {
            let path = folder.path().join(&name);
            path.is_file().then_some(path)
        }) else {
            return Ok(false);
        };
        path = found;
    }
    saved_jsonl(&path, |row| {
        if row.session.as_ref().is_some_and(|v| v != id) {
            return Some(false);
        }
        // Claude may write metadata and attachments before the first turn.
        if !matches!(text(&row.kind), Some("user" | "assistant")) {
            return None;
        }
        Some(
            text(&row.session) == Some(id)
                && text(&row.cwd).is_some_and(|folder| same_folder(folder, cwd)),
        )
    })
}

/// The threads in the Codex home `store` whose writer lock file passes `held`.
pub(crate) fn codex_locks(
    store: &Path,
    held: impl Fn(&Path, &std::fs::Metadata) -> bool,
) -> Vec<String> {
    let Ok(files) = std::fs::read_dir(store.join("thread-writer-locks")) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for file in files.flatten() {
        let name = file.file_name();
        let Some(id) = name.to_str().and_then(|n| n.strip_suffix(".lock")) else {
            continue;
        };
        if id.len() != 36
            || !id
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-'))
        {
            continue;
        }
        if let Ok(info) = std::fs::symlink_metadata(file.path())
            && info.file_type().is_file()
            && held(&file.path(), &info)
        {
            ids.push(id.to_owned());
        }
    }
    ids
}

/// Resolve multiple writer locks held by one foreground process. Every lock must
/// belong to the same CLI tree. Missing records and side chats are ambiguous.
pub(crate) fn codex_root(store: &Path, owned: &[String]) -> Option<String> {
    if owned.len() < 2 {
        return None;
    }
    let ids = serde_json::to_string(owned).ok()?;
    let row = lookup(
        &store.join("state_5.sqlite"),
        "WITH RECURSIVE held AS MATERIALIZED (
            SELECT id, source, thread_source, archived, attached_thread_parent_id, agent_role, agent_path
            FROM threads WHERE id IN (SELECT value FROM json_each(?1))
        ), tree(root, id) AS (
            SELECT id, id FROM held WHERE source='cli' AND thread_source='user'
                AND archived=0 AND attached_thread_parent_id IS NULL
                AND agent_role IS NULL AND agent_path IS NULL
            UNION
            SELECT tree.root, child.id FROM tree JOIN held AS child
                ON child.thread_source='subagent'
                AND CASE WHEN json_valid(child.source)
                    THEN json_extract(child.source,'$.subagent.thread_spawn.parent_thread_id') END = tree.id
        )
        SELECT root FROM tree GROUP BY root HAVING count(*)=json_array_length(?1)",
        &[&ids],
    ).ok()??;
    match row.as_slice() {
        [Value::Text(id)] => Some(id.clone()),
        _ => None,
    }
}

fn codex(home: &Path, id: &str, cwd: &str, hibernate: bool) -> Checked {
    let root = home.join(".codex");
    let row = lookup(
        &root.join("state_5.sqlite"),
        "SELECT rollout_path, cwd FROM threads WHERE id=? AND archived=0
        AND attached_thread_parent_id IS NULL AND agent_role IS NULL
        AND source='cli' AND thread_source='user' AND agent_path IS NULL",
        &[&id],
    )?;
    let Some([Value::Text(rollout), Value::Text(folder)]) = row.as_deref() else {
        return Ok(false);
    };
    if rollout.is_empty() || !same_folder(folder, cwd) {
        return Ok(false);
    }
    // A relative path would be relative to the terminal's directory.
    let rollout = Path::new(cwd).join(rollout);
    let (Ok(resolved), Ok(sessions)) =
        (rollout.canonicalize(), root.join("sessions").canonicalize())
    else {
        return Ok(false);
    };
    let name = rollout.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if !resolved.starts_with(sessions)
        || !name.ends_with(&format!("-{id}.jsonl"))
        || !file(&rollout)
    {
        return Ok(false);
    }
    if !hibernate {
        // Restart can resume an interrupted turn's conversation.
        return Ok(true);
    }
    // A thread and its writer lock can both exist before the first user turn.
    let turn = lookup(
        &root.join("thread_history_1.sqlite"),
        "SELECT status, completed_at IS NOT NULL, first_user_item_id IS NOT NULL
        FROM thread_turns WHERE thread_id=? ORDER BY rollout_ordinal DESC LIMIT 1",
        &[&id],
    )?;
    Ok(turn
        == Some(vec![
            Value::Text("completed".into()),
            Value::Integer(1),
            Value::Integer(1),
        ]))
}

fn pi(home: &Path, id: &str, cwd: &str, hibernate: bool) -> Checked {
    let project = format!(
        "--{}--",
        cwd.trim_start_matches('/').replace(['/', '\\', ':'], "-")
    );
    let folder = home.join(".pi/agent/sessions").join(project);
    let suffix = format!("_{id}.jsonl");
    let mut found = None;
    for (i, entry) in std::fs::read_dir(folder)?.enumerate() {
        if hibernate && i >= 1024 {
            return Ok(false);
        }
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name
            .strip_suffix(&suffix)
            .is_some_and(|stamp| pi_timestamp(stamp.as_bytes()))
        {
            if found.is_some() {
                return Ok(false);
            }
            found = Some(entry.path());
        }
    }
    let Some(found) = found else {
        return Ok(false);
    };
    saved_jsonl(&found, |row| {
        Some(
            text(&row.kind) == Some("session")
                && text(&row.id) == Some(id)
                && text(&row.cwd).is_some_and(|folder| same_folder(folder, cwd)),
        )
    })
}

/// `YYYY-MM-DDTHH-MM-SS-mmmZ`.
fn pi_timestamp(stamp: &[u8]) -> bool {
    const PATTERN: &[u8] = b"dddd-dd-ddTdd-dd-dd-dddZ";
    stamp.len() == PATTERN.len()
        && stamp.iter().zip(PATTERN).all(|(b, p)| match p {
            b'd' => b.is_ascii_digit(),
            p => b == p,
        })
}

fn agy(home: &Path, id: &str, cwd: &str, hibernate: bool) -> Checked {
    let root = home.join(".gemini/antigravity-cli");
    if !file(&root.join("conversations").join(format!("{id}.db"))) {
        return Ok(false);
    }
    let summaries = root.join("conversation_summaries.db");
    let mut sql = String::from(
        "SELECT workspace_uris FROM conversation_summaries WHERE conversation_id=? AND nesting_depth=0",
    );
    if hibernate {
        sql.push_str(
            " AND status='CASCADE_RUN_STATUS_IDLE' AND not_fully_idle=0 AND killed=0
            AND last_user_input_step_index>=0 AND step_count>0",
        );
    }
    let row = lookup(&summaries, &sql, &[&id])?;
    let Some([Value::Text(workspaces)]) = row.as_deref() else {
        return Ok(false);
    };
    let workspaces: serde_json::Value = serde_json::from_str(workspaces)?;
    let uri = file_uri(cwd);
    let same = |workspace: &serde_json::Value| {
        workspace.as_str().is_some_and(|workspace| {
            if cfg!(windows) {
                // The colon after the drive may be escaped.
                let plain = |uri: &str| uri.to_lowercase().replace("%3a", ":");
                plain(workspace) == plain(&uri)
            } else {
                workspace == uri
            }
        })
    };
    Ok(workspaces.as_array().is_some_and(|w| w.iter().any(same)))
}

fn opencode(home: &Path, id: &str, cwd: &str, hibernate: bool) -> Checked {
    // OpenCode V2 stores all local projects in one database. A child session or a remote
    // workspace can share the same directory as the local CLI.
    let row = lookup(
        &home.join(".local/share/opencode/opencode.db"),
        "SELECT directory, time_suspended IS NULL AND time_busy <= time_idle
            AND idle_outcome='succeeded'
        FROM session_v2 WHERE id=? AND parent_id IS NULL
        AND workspace_id IS NULL AND time_archived IS NULL",
        &[&id],
    )?;
    let Some([Value::Text(folder), idle]) = row.as_deref() else {
        return Ok(false);
    };
    // During a new turn, time_idle still refers to the previous one.
    Ok(same_folder(folder, cwd) && (!hibernate || *idle == Value::Integer(1)))
}

/// Whether a client recorded the folder `cwd`. Windows ignores case, and programs there write
/// the same folder in several ways.
fn same_folder(recorded: &str, cwd: &str) -> bool {
    if !cfg!(windows) {
        return recorded == cwd;
    }
    let plain = |path: &str| {
        let path = path
            .strip_prefix(r"\\?\")
            .unwrap_or(path)
            .replace('\\', "/");
        path.trim_end_matches('/').to_lowercase()
    };
    plain(recorded) == plain(cwd)
}

fn text(value: &Option<serde_json::Value>) -> Option<&str> {
    value.as_ref()?.as_str()
}

/// A regular, readable, non-empty file that is not a symlink.
fn file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file() && m.len() > 0)
        && File::open(path).is_ok()
}

/// The most of a transcript that is read. The first prompt can hold several images.
const TRANSCRIPT_LIMIT: u64 = 64 << 20;

/// What a check needs from a transcript record. Everything else, such as the images of a prompt,
/// is skipped without storing it. That also accepts the lone surrogates that Node writes for a
/// truncated emoji.
#[derive(Deserialize)]
struct Record {
    #[serde(rename = "type")]
    kind: Option<serde_json::Value>,
    #[serde(rename = "sessionId")]
    session: Option<serde_json::Value>,
    id: Option<serde_json::Value>,
    cwd: Option<serde_json::Value>,
}

/// Check a transcript's first records. Directory encodings are lossy, so the original
/// identity is checked in a bounded prefix, without full transcript validation. `verify`
/// decides on a record, or returns `None` to read the next one.
fn saved_jsonl(path: &Path, verify: impl Fn(&Record) -> Option<bool>) -> Checked {
    if !file(path) {
        return Ok(false);
    }
    let input = BufReader::new(File::open(path)?.take(TRANSCRIPT_LIMIT));
    for record in serde_json::Deserializer::from_reader(input).into_iter() {
        let record = match record {
            Ok(record) => record,
            Err(error) if error.is_io() => return Err(io::Error::from(error).into()),
            Err(_) => return Ok(false),
        };
        if let Some(valid) = verify(&record) {
            return Ok(valid);
        }
    }
    Ok(false)
}

/// The first row of a read-only query, or `None` when the database or the row is missing.
fn lookup(
    path: &Path,
    sql: &str,
    args: &[&dyn ToSql],
) -> Result<Option<Vec<Value>>, Box<dyn std::error::Error>> {
    if !file(path) {
        return Ok(None);
    }
    // Live WAL databases require their existing sidecars for an up-to-date read.
    let sidecar = |suffix: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };
    let live = sidecar("-wal").exists();
    if live && !sidecar("-shm").is_file() {
        return Ok(None);
    }
    let mut uri = file_uri(&path.to_string_lossy()) + "?mode=ro";
    if !live {
        uri += "&immutable=1";
    }
    let db = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.busy_timeout(Duration::from_millis(100))?;
    let mut statement = db.prepare(sql)?;
    let columns = statement.column_count();
    Ok(statement
        .query_row(args, |row| (0..columns).map(|i| row.get(i)).collect())
        .optional()?)
}

/// A `file:` URI for an absolute path, like Python's `Path.as_uri`.
fn file_uri(path: &str) -> String {
    // Only Windows paths use backslashes as separators.
    let path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    let mut uri = String::from(if path.starts_with('/') {
        "file://"
    } else {
        "file:///"
    });
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/_.-~".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const STORES: &str = "N2N_TEST_STORE N2N_TEST_OTHER_STORE";
    const CWD: &str = "/demo/a-b";

    #[test]
    fn every_client_has_a_resume_check() {
        for client in n2n_protocol::reports::CLIENTS {
            assert!(check(client).is_some(), "{client}");
        }
        assert!(check("").is_none() && check("shell").is_none());
    }

    struct Home {
        root: PathBuf,
        env: HashMap<&'static str, &'static str>,
    }

    impl Home {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("n2n-saved-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            Self {
                root,
                env: HashMap::new(),
            }
        }

        fn saved_in(&self, client: &str, id: &str, cwd: &str, hibernate: bool) -> bool {
            self.saved_with(client, id, cwd, hibernate, STORES)
        }

        fn saved_with(
            &self,
            client: &str,
            id: &str,
            cwd: &str,
            hibernate: bool,
            stores: &str,
        ) -> bool {
            self.checked(client, id, cwd, hibernate, stores).unwrap()
        }

        fn checked(
            &self,
            client: &str,
            id: &str,
            cwd: &str,
            hibernate: bool,
            stores: &str,
        ) -> io::Result<bool> {
            saved(&self.root, client, id, cwd, hibernate, stores, |key| {
                self.env.get(key).map(OsString::from)
            })
        }

        fn saved(&self, client: &str, id: &str, hibernate: bool) -> bool {
            self.saved_in(client, id, CWD, hibernate)
        }

        fn write(&self, relative: &str, content: &str) -> PathBuf {
            let path = self.root.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
            path
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    const ID: &str = "0b3a3d2e-5f6a-4b7c-8d9e-0f1a2b3c4d5e";
    const OTHER: &str = "1c4b4e3f-6a7b-4c8d-9e0f-1a2b3c4d5e6f";

    #[test]
    fn claude_folders_are_named_as_claude_names_them() {
        let home = Home::new("claude-folder");
        let long = format!("/{}", "deep/folder/".repeat(20));
        let cut = format!("-{}", "deep-folder-".repeat(20));
        let cut = format!("{}-1k9x2", &cut[..200]);
        for (cwd, project) in [
            ("/demo/\u{1f680}a \u{9879}", "-demo---a--"),
            (long.as_str(), cut.as_str()),
        ] {
            let record = format!(r#"{{"type":"user","sessionId":"{ID}","cwd":"{cwd}"}}"#);
            home.write(&format!(".claude/projects/{project}/{ID}.jsonl"), &record);
            assert!(home.saved_in("claude", ID, cwd, false), "{cwd}");
            assert!(!home.saved_in("claude", OTHER, cwd, false), "{cwd}");
        }
        let other = format!("{long}b");
        assert!(!home.saved_in("claude", ID, &other, false));
    }

    fn sql_records(home: &Home) {
        let rollout = home.write(&format!(".codex/sessions/rollout-{ID}.jsonl"), "{}");
        let db = Connection::open(home.root.join(".codex/state_5.sqlite")).unwrap();
        db.execute(
            "CREATE TABLE threads AS SELECT ?1 AS rollout_path, ?2 AS id,
            ?3 AS cwd, 0 AS archived, NULL AS attached_thread_parent_id, NULL AS agent_role,
            'cli' AS source, 'user' AS thread_source, NULL AS agent_path",
            (rollout.to_str().unwrap(), ID, CWD),
        )
        .unwrap();
        home.write(
            &format!(".gemini/antigravity-cli/conversations/{ID}.db"),
            "conversation",
        );
        let db = Connection::open(
            home.root
                .join(".gemini/antigravity-cli/conversation_summaries.db"),
        )
        .unwrap();
        db.execute(
            "CREATE TABLE conversation_summaries AS SELECT ?1 AS conversation_id,
            ?2 AS workspace_uris, 0 AS nesting_depth, 'CASCADE_RUN_STATUS_RUNNING' AS status,
            0 AS not_fully_idle, 0 AS killed, 1 AS last_user_input_step_index, 2 AS step_count",
            (ID, serde_json::json!([file_uri(CWD)]).to_string()),
        )
        .unwrap();
    }

    #[test]
    fn codex_requires_one_complete_owned_tree() {
        let home = Home::new("codex-tree");
        sql_records(&home);
        let store = home.root.join(".codex");
        let ids = [OTHER.to_owned(), ID.to_owned()];
        assert_eq!(codex_root(&store, &ids), None);
        let db = Connection::open(store.join("state_5.sqlite")).unwrap();
        db.execute(
            "INSERT INTO threads (id,source,thread_source,archived) VALUES (?1,'cli','user',0)",
            [OTHER],
        )
        .unwrap();
        assert_eq!(codex_root(&store, &ids), None);
        let child = |parent: &str| {
            let source =
                serde_json::json!({"subagent":{"thread_spawn":{"parent_thread_id":parent}}});
            db.execute(
                "UPDATE threads SET source=?1,thread_source='subagent' WHERE id=?2",
                (source.to_string(), OTHER),
            )
            .unwrap();
        };
        child("unrelated");
        assert_eq!(codex_root(&store, &ids), None);
        child(ID);
        assert_eq!(codex_root(&store, &ids).as_deref(), Some(ID));
    }

    #[test]
    fn opencode_checks_the_shared_database() {
        let mut home = Home::new("opencode");
        let id = "ses_012345abcdefABCxyz01234567";
        let other = "ses_012345abcdefabcxyz01234567";
        let path = home.root.join(".local/share/opencode/opencode.db");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert!(!home.saved("opencode", id, false) && !path.exists());
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        db.execute_batch(
            "CREATE TABLE session_v2 (id TEXT PRIMARY KEY, directory, parent_id,
            workspace_id, time_archived, time_suspended, time_busy, time_idle, idle_outcome)",
        )
        .unwrap();
        for (row, busy) in [(id, 1), (other, 3)] {
            db.execute(
                "INSERT INTO session_v2 VALUES (?1, ?2, NULL, NULL, NULL, NULL, ?3, 2, 'succeeded')",
                (row, CWD, busy),
            )
            .unwrap();
        }
        assert!(home.saved("opencode", id, true) && home.saved("opencode", id, false));
        assert!(!home.saved("opencode", other, true) && home.saved("opencode", other, false));
        home.env.insert("N2N_TEST_STORE", "/custom");
        assert!(!home.saved("opencode", id, false));
        home.env.clear();
        for (directory, parent, workspace, archived) in [
            ("/other", None, None, None),
            (CWD, Some(other), None, None),
            (CWD, None, Some("remote"), None),
            (CWD, None, None, Some(1)),
        ] {
            db.execute(
                "UPDATE session_v2 SET directory=?1, parent_id=?2, workspace_id=?3,
                time_archived=?4 WHERE id=?5",
                (directory, parent, workspace, archived, id),
            )
            .unwrap();
            assert!(!home.saved("opencode", id, true) && !home.saved("opencode", id, false));
            assert!(home.saved("opencode", other, false));
        }
        db.execute(
            "UPDATE session_v2 SET time_busy=1, time_suspended=3 WHERE id=?1",
            [other],
        )
        .unwrap();
        assert!(!home.saved("opencode", other, true) && home.saved("opencode", other, false));
    }

    #[test]
    fn each_client_checks_its_records() {
        let mut home = Home::new("clients");
        sql_records(&home);
        for client in ["codex", "agy"] {
            assert!(home.saved(client, ID, false), "{client}");
            // Interrupted sessions are eligible for restart, not hibernation.
            assert!(!home.saved(client, ID, true), "{client}");
        }
        Connection::open(
            home.root
                .join(".gemini/antigravity-cli/conversation_summaries.db"),
        )
        .unwrap()
        .execute(
            "UPDATE conversation_summaries SET status='CASCADE_RUN_STATUS_IDLE'",
            [],
        )
        .unwrap();
        assert!(home.saved("agy", ID, true));
        assert!(!home.saved_in("agy", ID, "/other", true));
        for (client, relative, key, kind) in [
            (
                "claude",
                format!(".claude/projects/-demo-a-b/{ID}.jsonl"),
                "sessionId",
                "user",
            ),
            (
                "pi",
                format!(".pi/agent/sessions/--demo-a-b--/2026-01-01T00-00-00-000Z_{ID}.jsonl"),
                "id",
                "session",
            ),
        ] {
            let prefix = if client == "claude" {
                serde_json::json!({"type": "mode", key: ID}).to_string() + "\n"
            } else {
                String::new()
            };
            let record = serde_json::json!({"type": kind, key: ID, "cwd": CWD});
            let with = |field: &str, value: serde_json::Value| {
                let mut record = record.clone();
                record[field] = value;
                record.to_string()
            };
            for invalid in [
                "{".to_owned(),
                "{}".to_owned(),
                with(key, OTHER.into()),
                // These paths map to the same directory name in both CLIs.
                with("cwd", "/demo/a/b".into()),
            ] {
                home.write(&relative, &format!("{prefix}{invalid}\n"));
                assert!(!home.saved(client, ID, false), "{client}");
                assert!(!home.saved(client, ID, true), "{client}");
            }
            home.write(&relative, &format!("{prefix}{record}\n"));
            assert!(home.saved(client, ID, false), "{client}");
            assert!(home.saved(client, ID, true), "{client}");
        }
        for client in ["codex", "claude", "pi", "agy"] {
            for invalid in ["", "../escape", "-f", "a b", "*", &"a".repeat(129)] {
                assert!(!home.saved(client, invalid, true), "{client} {invalid}");
            }
            assert!(!home.saved(client, OTHER, false), "{client}");
            assert!(!home.saved_in(client, ID, "/demo/a/b", false), "{client}");
            // ZoneTerm supplies only the selected client's variable names.
            for key in ["N2N_TEST_STORE", "N2N_TEST_OTHER_STORE"] {
                home.env.insert(key, "/custom");
                assert!(!home.saved(client, ID, false), "{client}");
                assert!(!home.saved(client, ID, true), "{client}");
                assert!(
                    home.saved_with(client, ID, CWD, false, "UNRELATED"),
                    "{client}"
                );
                home.env.insert(key, "");
                assert!(home.saved(client, ID, false), "{client}");
                home.env.clear();
            }
        }
    }

    #[test]
    fn a_large_first_prompt_and_many_records_before_it_are_read() {
        let home = Home::new("large");
        let path = format!(".claude/projects/-demo-a-b/{ID}.jsonl");
        // Claude writes a pasted screenshot into the record of the prompt.
        let content = |id: &str| {
            let image =
                serde_json::json!({"type": "image", "source": {"data": "A".repeat(2 << 20)}});
            serde_json::json!({
                "message": {"role": "user", "content": [image]},
                "type": "user", "sessionId": id, "cwd": CWD,
            })
        };
        let metadata = serde_json::json!({"type": "attachment", "sessionId": ID}).to_string();
        for lines in [0, 500] {
            let before = format!("{metadata}\n").repeat(lines);
            home.write(&path, &format!("{before}{}\n", content(ID)));
            assert!(home.saved("claude", ID, false), "{lines}");
            home.write(&path, &format!("{before}{}\n", content(OTHER)));
            assert!(!home.saved("claude", ID, false), "{lines}");
        }
        // The end of the file is missing.
        home.write(&path, &content(ID).to_string()[..1 << 20]);
        assert!(!home.saved("claude", ID, false));
    }

    #[test]
    fn a_locked_database_is_not_a_missing_session() {
        let home = Home::new("locked");
        sql_records(&home);
        let check = || home.checked("codex", ID, CWD, false, STORES);
        let db = Connection::open(home.root.join(".codex/state_5.sqlite")).unwrap();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        db.execute("UPDATE threads SET archived=0", []).unwrap();
        assert!(check().unwrap());
        db.pragma_update(None, "locking_mode", "EXCLUSIVE").unwrap();
        db.execute("UPDATE threads SET archived=0", []).unwrap();
        assert!(check().is_err());
        db.pragma_update(None, "locking_mode", "NORMAL").unwrap();
        db.execute("UPDATE threads SET archived=0", []).unwrap();
        assert!(check().unwrap());
        // A newer client may use other tables. Trying again would not help.
        db.execute("ALTER TABLE threads RENAME TO renamed", [])
            .unwrap();
        assert!(!check().unwrap());
    }

    #[test]
    fn transcripts_may_hold_lone_surrogates() {
        let home = Home::new("surrogates");
        let record = serde_json::json!({"type": "user", "sessionId": ID, "cwd": CWD});
        // Node writes a truncated emoji as a lone surrogate escape. Python accepts it.
        let prefix = r#"{"type": "summary", "summary": "cut \ud83d", "pair": "\ud83d\ude00", "slash": "\\ud83d"}"#;
        home.write(
            &format!(".claude/projects/-demo-a-b/{ID}.jsonl"),
            &format!("{prefix}\n{record}\n"),
        );
        assert!(home.saved("claude", ID, false));
    }

    #[test]
    #[cfg(not(windows))]
    fn backslashes_in_unix_paths_are_escaped() {
        assert_eq!(file_uri("/home/u/a\\b"), "file:///home/u/a%5Cb");
    }

    #[test]
    fn file_uris_match_python() {
        assert_eq!(file_uri("/demo/a b/ü"), "file:///demo/a%20b/%C3%BC");
    }
}
