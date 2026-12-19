"""Check resume metadata only, in the terminal's WSL working directory."""
import json
import os
import re
import sqlite3
from contextlib import closing
from pathlib import Path


def _file(path):
    return (not path.is_symlink() and path.is_file() and
            path.stat().st_size > 0 and os.access(path, os.R_OK))


def _saved_jsonl(path, uid, cwd, hibernate, verify_row):
    if not _file(path):
        return False
    if hibernate:
        return True
    # Directory encodings are lossy. Check the original identity in a bounded
    # prefix, without logging records or attempting full transcript validation.
    remaining = 256 * 1024
    with path.open("rb") as stream:
        for _ in range(64):
            line = stream.readline(remaining + 1)
            if not line or len(line) > remaining:
                return False
            remaining -= len(line)
            row = json.loads(line)
            if not isinstance(row, dict):
                return False
            valid = verify_row(row, uid, cwd)
            if valid is not None:
                return valid
    return False


def _lookup(path, sql, *args):
    if not _file(path):
        return None
    # Live WAL databases require their existing sidecars for an up-to-date read.
    wal = Path(str(path) + "-wal")
    live = wal.exists()
    if live and not Path(str(path) + "-shm").is_file():
        return None
    uri = path.as_uri() + "?mode=ro"
    if not live:
        uri += "&immutable=1"
    with closing(sqlite3.connect(uri, uri=True, timeout=0.1)) as db:
        return db.execute(sql, args).fetchone()


def saved(uid, *, store_env, hibernate=True):
    try:
        if any(os.getenv(key) for key in store_env.split()):
            return False
        # Rust already checked the adapter format. Allow only a single safe path component.
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,127}", uid):
            return False
        return _verify(Path.home(), uid, os.getcwd(), hibernate)
    except (OSError, ValueError, TypeError, AttributeError, RecursionError, sqlite3.Error):
        return False
