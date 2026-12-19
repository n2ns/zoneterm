import sys


def proc(pid):
    return Path(f"/proc/{pid}/stat").read_text().rsplit(") ", 1)[1].split()


def alone(shell, agent):
    # Only an N2N launcher can own a hibernation candidate.
    args = Path(f"/proc/{shell}/cmdline").read_bytes().split(b"\0")
    i = args.index(b"n2n-terminal")
    if args[i+1] not in (b"--agent", b"--restore-agent") or args[i+2] != agent.encode():
        return False
    root = proc(shell)
    tty, pid = int(root[4]), int(root[5])
    if not tty or pid <= 1 or shell == pid:
        return False
    fg = proc(pid)
    if fg[4:6] != root[4:6] or int(fg[2]) != pid:
        return False
    if Path(f"/proc/{pid}/comm").read_text().strip() != agent:
        return False
    parent = int(fg[1])
    if parent != shell and int(proc(parent)[1]) != shell:
        return False
    # Fail closed even for tool servers. A live subprocess may own a task.
    tasks = list(Path(f"/proc/{pid}/task").iterdir())
    return (bool(tasks) and all(not (t / "children").read_bytes().strip() for t in tasks)
            and proc(shell)[5] == str(pid))


agent, uid, cwd, store_env, *launcher = sys.argv[1:]
# WSL can fall back to a different directory if the original path is gone.
if not os.path.samefile(cwd, ".") or not saved(uid, store_env=store_env, hibernate=bool(launcher)):
    sys.exit(1)
if launcher and not alone(int(launcher[0]), agent):
    sys.exit(1)
