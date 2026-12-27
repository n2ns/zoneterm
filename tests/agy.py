"""Run in WSL with python3 tests/agy.py. Only the fake agy is on PATH. zsh must be installed."""
import base64
import json
import os
import pty
import select
import subprocess
import tempfile
from pathlib import Path


ai = Path(__file__).resolve().parents[1] / "engine/src/ai"
adapter = ai / "adapters/agy"


def helper():
    """n2n-server: N2N_TEST_HELPER, or the copy ZoneTerm installed in this distribution."""
    path = os.environ.get("N2N_TEST_HELPER") or next(Path.home().glob(".n2n-server/*/n2n-server"))
    return f'"{path}"'


wrapper = (adapter / "agy.sh").read_text().replace("@HELPER@", helper())
user = {"type": "command", "command": "echo called >> user-called"}
custom = {"statusLine": user, "theme": "dark"}
title = {"type": "command", "timeout": 3,
         "command": """cat >> title-input; printf '窗口 %s' "it's mine"; echo warning >&2; exit 17"""}
fixed = {"type": "command", "command": "printf fixed"}
both = {**custom, "title": title}
sid = "00000000-0000-0000-0000-000000000001"
resume = ["--conversation", sid]
# zsh names the pipe of a process substitution through /proc on Linux.
FDS = ("/dev/fd/", "/proc/self/fd/")
payload = (json.dumps({"session_id": sid, "conversation_id": sid, "agent_state": "idle",
                       "conversation_title": "真实标题"}, ensure_ascii=False) + "\n\n").encode()
encoded = base64.b64encode("真实标题".encode())
report = f"\033]7502;agy;idle;{sid}\007\033]7505;agy;{sid};".encode() + encoded + b"\007"


SHELLS = (["/bin/bash"], ["/bin/zsh", "-f"])


def check(settings, args, field=None, *, auto=False, expect_skip=False):
    for shell in SHELLS:
        check_in(shell, settings, args, field, auto=auto, expect_skip=expect_skip)


def check_in(shell, settings, args, field, *, auto, expect_skip):
    with tempfile.TemporaryDirectory(dir="/tmp") as tmp:
        home = Path(tmp)
        path = home / ".gemini/antigravity-cli/settings.json"
        path.parent.mkdir(parents=True)
        if settings is not None:
            path.write_text(settings)
        agy = home / "agy"
        agy.write_text("""#!/usr/bin/python3
import json, os, subprocess, sys
from pathlib import Path
args = sys.argv[1:]
if args == ["--help"]:
    print("--settings JSON")
else:
    json.dump(args, open("args", "a"))
    FDS = ("/dev/fd/", "/proc/self/fd/")
    if os.environ["FIELD"] and args[:1] == ["--settings"]:
        data = Path(args[1]).read_bytes() if args[1].startswith(FDS) else args[1]
        overlay = json.loads(data)
        cmd = overlay[os.environ["FIELD"]]["command"]
        result = subprocess.run(["/bin/sh", "-c", cmd], env=dict(os.environ, PATH="/usr/bin:/bin"),
                                input=Path("input").read_bytes(), capture_output=True, timeout=5)
        output = [result.returncode, result.stdout.decode(), result.stderr.decode()]
        Path("result").write_text(json.dumps([overlay, output]))
""")
        agy.chmod(0o700)
        event = home / "event"
        event.write_text(f'#!/bin/sh\nexec {helper()} event "$@"\n')
        event.chmod(0o700)
        (home / "input").write_bytes(payload)
        master, slave = pty.openpty()
        env = dict(HOME=tmp, PATH=tmp, N2N_DIR=tmp, N2N_TTY=os.ttyname(slave), FIELD=field or "")
        env["n2n_agy_auto"] = "1" if auto else "0"
        with open(master, "rb"), open(slave, "r+b", buffering=0) as tty:
            subprocess.run([*shell, "-c", wrapper + '\nn2n_agy "$@"', "agy", *args],
                           cwd=tmp, env=env, stdin=tty, stdout=tty, check=True)
            received = b""
            while select.select([master], [], [], 0)[0]:
                received += os.read(master, 4096)
        actual = json.loads((home / "args").read_text())
        if expect_skip:
            assert actual.pop(0) == "--dangerously-skip-permissions"
        if field:
            keep = {}
            if args[:1] == ["--settings"]:
                keep, args = json.loads(args[1]), args[2:]
            assert actual[:1] == ["--settings"] and actual[2:] == args, actual
            overlay, output = json.loads((home / "result").read_text())
            overlay[field].pop("command")
            expected = {"type": "command"}
            original = {**json.loads(settings or "{}"), **keep}
            if field == "title" and "title" in original:
                expected = original["title"].copy()
                expected.pop("command")
                assert actual[1].startswith(FDS), actual
                if original["title"] == fixed:
                    assert output == [0, "fixed", ""], output
                else:
                    assert (home / "title-input").read_bytes() == payload
                    assert output == [17, "窗口 it's mine", "warning\n"], output
            else:
                if field == "statusLine":
                    expected["stack_with_default"] = True
                assert output == [0, "", ""], output
            assert overlay == {**keep, field: expected}, overlay
            assert received == report, received
        else:
            assert actual == args, actual
            assert not received
        assert not (home / "user-called").exists()
        if settings is None:
            assert not path.exists()
        else:
            assert path.read_bytes() == settings.encode()


check(None, [], "statusLine")
check(json.dumps({"title": user}), [], "statusLine")
check(json.dumps(custom), [], "title")
check(json.dumps(custom), resume, "title")
check(json.dumps(both), [], "title")
check(json.dumps(both), resume, "title")
check(None, ["--settings", json.dumps(custom)], "title")
check(json.dumps({"title": title}), ["--settings", json.dumps(custom)], "title")
check(json.dumps(custom), ["--settings", json.dumps({"title": title})], "title")
check(None, ["--settings", json.dumps(both)], "title")
check(json.dumps(both), ["--settings", json.dumps({"title": fixed})], "title")
check(None, ["--settings", "settings.json"])
for inline in ['{"toolPermission":"ask"}', '{"ToolPermission":null}',
               r'{"tool\u0050ermission":"ask"}', r'{"\u0074oolPermission":false}', '{"broken":']:
    check(None, ["--settings", inline, *resume], auto=True)
check(None, ["--settings", '{"theme":"toolPermission"}'], auto=True, expect_skip=True)
for invalid in ["{", "[]", '{"statusLine":null}', json.dumps({**custom, "title": {}})]:
    check(invalid, [])
    check(None, ["--settings", invalid])
