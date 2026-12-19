def _verify(home, uid, cwd, hibernate):
    # OpenCode V2 stores all local projects in one database. A child session
    # or a remote workspace can share the same directory as the local CLI.
    row = _lookup(home / ".local/share/opencode/opencode.db", """
        SELECT time_suspended IS NULL AND time_busy <= time_idle AND idle_outcome='succeeded'
        FROM session_v2 WHERE id=? AND directory=? AND parent_id IS NULL
        AND workspace_id IS NULL AND time_archived IS NULL
        """, uid, cwd)
    # During a new turn, time_idle still refers to the previous one.
    return row is not None and (not hibernate or row == (1,))
