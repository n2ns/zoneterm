def _verify_row(row, uid, cwd):
    if row.get("sessionId", uid) != uid:
        return False
    # Claude may write metadata and attachments before the first turn.
    if row.get("type") not in ("user", "assistant"):
        return None
    return row.get("sessionId") == uid and row.get("cwd") == cwd


def _verify(home, uid, cwd, hibernate):
    project = re.sub(r"[^a-zA-Z0-9]", "-", cwd)
    path = home / ".claude/projects" / project / (uid + ".jsonl")
    return _saved_jsonl(path, uid, cwd, hibernate, _verify_row)
