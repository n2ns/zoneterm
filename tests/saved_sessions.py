"""Exercise each adapter's restart and hibernation checks in an isolated home."""

from contextlib import closing
from functools import partial
import json
import os
from pathlib import Path
import sqlite3
import tempfile
from unittest.mock import patch
from uuid import uuid4


def verifier(agent):
    ai = Path(__file__).resolve().parents[1] / "src/ai"
    common = (ai / "saved.py").read_text()
    adapter = (ai / "adapters" / agent / "saved.py").read_text()
    scope = {}
    exec(common + "\n" + adapter, scope)
    return partial(scope["saved"], store_env="N2N_TEST_STORE N2N_TEST_OTHER_STORE")


def sql_records(home, uid, cwd):
    codex = home / ".codex"
    rollout = codex / "sessions" / f"rollout-{uid}.jsonl"
    rollout.parent.mkdir(parents=True)
    rollout.write_text("{}")
    with closing(sqlite3.connect(codex / "state_5.sqlite")) as db:
        db.execute("""CREATE TABLE threads AS SELECT ? AS rollout_path, ? AS id,
            ? AS cwd, 0 AS archived, NULL AS attached_thread_parent_id, NULL AS agent_role,
            'cli' AS source, 'user' AS thread_source, NULL AS agent_path""", (str(rollout), uid, cwd))
    agy = home / ".gemini/antigravity-cli"
    conversation = agy / "conversations" / f"{uid}.db"
    conversation.parent.mkdir(parents=True)
    conversation.write_text("conversation")
    with closing(sqlite3.connect(agy / "conversation_summaries.db")) as db:
        db.execute("""CREATE TABLE conversation_summaries AS SELECT ? AS conversation_id,
            ? AS workspace_uris, 0 AS nesting_depth, 'CASCADE_RUN_STATUS_RUNNING' AS status,
            0 AS not_fully_idle, 0 AS killed, 1 AS last_user_input_step_index, 2 AS step_count""",
                   (uid, json.dumps([Path(cwd).as_uri()])))


def check_opencode(home, cwd):
    saved = verifier("opencode")
    uid = "ses_012345abcdefABCxyz01234567"
    other = "ses_012345abcdefabcxyz01234567"
    path = home / ".local/share/opencode/opencode.db"
    path.parent.mkdir(parents=True)
    assert not saved(uid, hibernate=False) and not path.exists()
    with closing(sqlite3.connect(path)) as db:
        db.execute("PRAGMA journal_mode=WAL")
        db.execute("""CREATE TABLE session_v2 (id TEXT PRIMARY KEY, directory, parent_id,
            workspace_id, time_archived, time_suspended, time_busy, time_idle, idle_outcome)""")
        db.executemany("INSERT INTO session_v2 VALUES (?, ?, NULL, NULL, NULL, NULL, ?, 2, 'succeeded')",
                       [(uid, cwd, 1), (other, cwd, 3)])
        db.commit()
        assert saved(uid) and saved(uid, hibernate=False)
        assert not saved(other) and saved(other, hibernate=False)
        with patch.dict(os.environ, {"N2N_TEST_STORE": "/custom"}):
            assert not saved(uid, hibernate=False)
        for row in [("/other", None, None, None), (cwd, other, None, None),
                    (cwd, None, "remote", None), (cwd, None, None, 1)]:
            db.execute("""UPDATE session_v2 SET directory=?, parent_id=?, workspace_id=?,
                       time_archived=? WHERE id=?""", (*row, uid))
            db.commit()
            assert not saved(uid) and not saved(uid, hibernate=False)
            assert saved(other, hibernate=False)
        db.execute("UPDATE session_v2 SET time_busy=1, time_suspended=3 WHERE id=?", (other,))
        db.commit()
        assert not saved(other) and saved(other, hibernate=False)


def check():
    agents = {name: verifier(name) for name in ("codex", "claude", "pi", "agy")}
    uid, other = str(uuid4()), str(uuid4())
    cwd = "/demo/a-b"
    with tempfile.TemporaryDirectory() as root, patch.dict(os.environ, {"HOME": root}, clear=True), \
            patch("os.getcwd", return_value=cwd):
        check_opencode(Path(root), cwd)
        sql_records(Path(root), uid, cwd)
        for name in ("codex", "agy"):
            saved = agents[name]
            assert saved(uid, hibernate=False), name
            # Interrupted sessions are eligible for restart, not hibernation.
            assert not saved(uid), name
        for agent, relative, key, kind in [
            ("claude", f".claude/projects/-demo-a-b/{uid}.jsonl", "sessionId", "user"),
            ("pi", f".pi/agent/sessions/--demo-a-b--/2026-01-01T00-00-00-000Z_{uid}.jsonl",
             "id", "session"),
        ]:
            saved = agents[agent]
            path = Path(root) / relative
            path.parent.mkdir(parents=True)
            prefix = json.dumps({"type": "mode", key: uid}) + "\n" if agent == "claude" else ""
            record = {"type": kind, key: uid, "cwd": cwd}
            for invalid in [
                "{",
                "{}",
                json.dumps({**record, key: other}),
                # These paths map to the same directory name in both CLIs.
                json.dumps({**record, "cwd": "/demo/a/b"}),
                json.dumps({**record, "padding": "x" * (512 * 1024)}),
            ]:
                path.write_text(prefix + invalid + "\n")
                assert not saved(uid, hibernate=False), agent
                assert saved(uid), agent
            path.write_text(prefix + json.dumps(record) + "\n")
            assert saved(uid, hibernate=False), agent
        for name, saved in agents.items():
            for invalid in ("", "../escape", "-f", "a b", "*", "a" * 129):
                with patch.dict(saved.func.__globals__, {"_verify": lambda *_: True}):
                    assert not saved(invalid), name
            assert not saved(other, hibernate=False), name
            with patch("os.getcwd", return_value="/demo/a/b"):
                assert not saved(uid, hibernate=False), name
            # The Rust launcher supplies only the selected adapter's variable names.
            for key in ("N2N_TEST_STORE", "N2N_TEST_OTHER_STORE"):
                with patch.dict(os.environ, {key: "/custom"}):
                    assert not saved(uid, hibernate=False), name
                    assert not saved(uid), name
                    assert saved(uid, store_env="UNRELATED", hibernate=False), name
                with patch.dict(os.environ, {key: ""}):
                    assert saved(uid, hibernate=False), name


if __name__ == "__main__":
    check()
