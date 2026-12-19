def _verify(home, uid, cwd, hibernate):
    root = home / ".codex"
    row = _lookup(root / "state_5.sqlite", """
        SELECT rollout_path FROM threads WHERE id=? AND cwd=? AND archived=0
        AND attached_thread_parent_id IS NULL AND agent_role IS NULL
        AND source='cli' AND thread_source='user' AND agent_path IS NULL
        """, uid, cwd)
    if not row or not row[0]:
        return False
    rollout = Path(row[0])
    if (not rollout.resolve().is_relative_to((root / "sessions").resolve()) or
            not rollout.name.endswith("-" + uid + ".jsonl") or not _file(rollout)):
        return False
    if not hibernate:
        # Restart can resume an interrupted turn's conversation.
        return True
    # A thread and its writer lock can both exist before the first user turn.
    return _lookup(root / "thread_history_1.sqlite", """
        SELECT status, completed_at IS NOT NULL, first_user_item_id IS NOT NULL
        FROM thread_turns WHERE thread_id=? ORDER BY rollout_ordinal DESC LIMIT 1
        """, uid) == ("completed", 1, 1)
