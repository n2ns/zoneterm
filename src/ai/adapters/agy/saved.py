def _verify(home, uid, cwd, hibernate):
    root = home / ".gemini/antigravity-cli"
    if not _file(root / "conversations" / (uid + ".db")):
        return False
    summaries = root / "conversation_summaries.db"
    if not hibernate:
        row = _lookup(summaries, """
            SELECT workspace_uris FROM conversation_summaries
            WHERE conversation_id=? AND nesting_depth=0
            """, uid)
        workspaces = json.loads(row[0]) if row else None
        return isinstance(workspaces, list) and Path(cwd).as_uri() in workspaces
    return bool(_lookup(summaries, """
        SELECT 1 FROM conversation_summaries WHERE conversation_id=?
        AND status='CASCADE_RUN_STATUS_IDLE' AND not_fully_idle=0 AND killed=0
        AND nesting_depth=0 AND last_user_input_step_index>=0 AND step_count>0
        """, uid))
