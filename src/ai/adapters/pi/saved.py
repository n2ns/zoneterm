def _verify_row(row, uid, cwd):
    return (row.get("type") == "session" and row.get("id") == uid
            and row.get("cwd") == cwd)


def _verify(home, uid, cwd, hibernate):
    project = "--" + re.sub(r"[/\\:]", "-", cwd.lstrip("/")) + "--"
    folder = home / ".pi/agent/sessions" / project
    pattern = re.compile(r"\d{4}-\d\d-\d\dT\d\d-\d\d-\d\d-\d{3}Z_" + uid + r"\.jsonl")
    found = None
    with os.scandir(folder) as files:
        for i, entry in enumerate(files):
            if hibernate and i >= 1024:
                return False
            if pattern.fullmatch(entry.name):
                if found is not None:
                    return False
                found = Path(entry.path)
    return found is not None and _saved_jsonl(found, uid, cwd, hibernate, _verify_row)
