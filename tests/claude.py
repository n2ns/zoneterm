"""Exercise the Bash and zsh launch wrappers using an isolated PTY. zsh must be installed."""

import json
import os
from pathlib import Path
import pty
import subprocess
import tempfile


def helper():
    """n2n-server: N2N_TEST_HELPER, or the copy ZoneTerm installed in this distribution."""
    path = os.environ.get("N2N_TEST_HELPER") or next(Path.home().glob(".n2n-server/*/n2n-server"))
    return f'"{path}"'


def check(agent, shell):
    src = Path(__file__).resolve().parents[1] / "engine/src"
    # Bash gets the functions through the environment and zsh through .zshenv, as in launch.rs.
    launch = (src / "ai/launch.rs").read_text()
    functions = {}
    for name in ("n2n_local_tty", "n2n_plain_launch"):
        body = launch.split(f'"{name}",', 1)[1].split('r#"', 1)[1].split('"#', 1)[0]
        functions[name] = body
    body = (src / "ai/adapters" / agent / "wrapper.sh").read_text()

    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        plugin = home / "claude"
        plugin.mkdir()
        exe = home / "bin" / agent
        exe.parent.mkdir()
        exe.write_text('#!/bin/bash\nprintf "%s\\0" "$@" > "$HOME/argv"\n')
        if agent == "opencode":
            exe.write_text("""#!/bin/bash
if [[ $1 == --version ]]; then echo "opencode v2.6.4"; exit; fi
printf "%s" "$OPENCODE_CLI_CONFIG_CONTENT" > "$HOME/overlay"
printf "%s\\0" "$@" > "$HOME/argv"
""")
        exe.chmod(0o700)
        master, slave = pty.openpty()
        with open(master, "rb"), open(slave, "r+b", buffering=0) as tty:
            env = dict(PATH=str(exe.parent), HOME=tmp, N2N_DIR=tmp,
                       N2N_TTY=os.ttyname(slave), HISTFILE="/dev/null", ZDOTDIR=tmp)

            def launch(*args, auto=True, isolated=False):
                wrapper = (body.replace("@AUTO@", str(int(auto)))
                           .replace("@ISOLATE_EXTENSIONS@", str(int(isolated)))
                           .replace("@HELPER@", helper()))
                bodies = {**functions, agent: wrapper}
                if shell == "zsh":
                    (home / ".zshenv").write_text("\n".join(
                        f"{name}() {{\nemulate -L zsh\n{body}\n}}" for name, body in bodies.items()))
                    command = ["/bin/zsh", "-d", "-ic"]
                else:
                    env.update((f"BASH_FUNC_{name}%%", "() {\n" + body + "\n}")
                               for name, body in bodies.items())
                    command = ["/bin/bash", "--noprofile", "--norc", "-ic"]
                subprocess.run(
                    [*command, f'{agent} "$@"', "test", *args],
                    stdin=tty, stdout=tty, stderr=subprocess.PIPE, env=env, cwd=tmp,
                    timeout=5, check=True,
                )
                return (home / "argv").read_bytes().rstrip(b"\0").decode().split("\0")

            if agent == "opencode":
                folder = home / agent
                folder.mkdir()
                (folder / "tui.ts").touch()
                overlay = home / "overlay"
                assert launch() == ["--standalone", "--auto"]
                assert json.loads(overlay.read_text()) == {"plugins": [str(folder)], "tabs": {"mode": "off"}}
                path = home / ".config/opencode/cli.json"
                path.parent.mkdir(parents=True)
                original = '{"plugins":["mine"],"tabs":{"mode":"on"}}'
                path.write_text(original)
                env["OPENCODE_CLI_CONFIG_CONTENT"] = '{"theme":{"mode":"dark"}}'
                args = ["--session", "ses_012345abcdefABCxyz01234567"]
                assert launch(*args, auto=False) == ["--standalone"] + args
                assert json.loads(overlay.read_text()) == {
                    "theme": {"mode": "dark"}, "plugins": ["mine", str(folder)]
                }
                assert path.read_text() == original
                assert launch("--server", "http://localhost") == ["--server", "http://localhost"]
                assert overlay.read_text() == env["OPENCODE_CLI_CONFIG_CONTENT"]
                return

            if agent == "pi":
                extension = home / "pi.ts"
                extension.touch()
                prefix = ["--extension", str(extension)]
                user = ["-e", "path with spaces.ts", "--extension", "other.ts"]
                resume = ["--session", "11111111-2222-3333-4444-555555555555"]
                assert launch(*user, *resume) == prefix + user + resume
                assert launch(*user, *prefix) == user + prefix
                assert launch(*user, "--help") == user + ["--help"]
                assert launch(isolated=True) == ["--no-extensions"] + prefix
                return

            prefix = ["--plugin-dir", str(plugin)]
            skip = ["--dangerously-skip-permissions"]
            assert launch() == prefix + skip
            assert launch("--continue") == prefix + skip + ["--continue"]
            assert launch(auto=False) == prefix
            for args in [
                ["--settings", "user settings.json", "--resume"],
                ["--settings", '{"permissions":{"defaultMode":"plan"}}'],
                ["--permission-mode", "plan"],
                ["--permission-mode", "default", "--settings", "file.json"],
            ]:
                assert launch(*args) == prefix + args
            assert launch("--settings=user.json") == ["--settings=user.json"]


if __name__ == "__main__":
    for shell in ("bash", "zsh"):
        for agent in ("claude", "pi", "opencode"):
            check(agent, shell)
