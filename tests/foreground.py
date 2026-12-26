"""Exercise the direct launch branch without reading a user's shell profiles."""
from pathlib import Path
import subprocess
import tempfile


source = (Path(__file__).resolve().parents[1] / "engine/src/foreground.sh").read_text()
bridge = source[source.index("n2n_return="):].replace("@HELPER@", "/bin/false").replace("@RESTORE@", "")
script = """
login_shell() {
    [ "$1" = -ilc ] || return 0
    shift
    cd "$PROFILE_CWD" || exit 1
    exec /bin/bash --noprofile --norc -c "$@"
}
""" + bridge


with tempfile.TemporaryDirectory() as tmp:
    folder = Path(tmp) / "a b's"
    folder.mkdir()

    def launch(start, profile, *args):
        result = subprocess.run(
            ["/bin/sh", "-c", script, "zoneterm", *args],
            cwd=start, env={"PROFILE_CWD": str(profile), "PATH": "/bin:/usr/bin"},
            capture_output=True, check=True, timeout=5,
        )
        return result.stdout

    for prefix in [[], ["--return-to-shell", str(folder)]]:
        for extra in [[], ["resume", "a b"]]:
            args = [*prefix, "--agent", "printf", str(folder), "<%s>", *extra]
            assert launch(folder, folder, *args) == (b"<resume><a b>" if extra else b"<>")
            assert not launch(tmp, folder, *args)
            assert not launch(folder, tmp, *args)
    folder.rmdir()
    assert not launch(tmp, tmp, "--agent", "printf", str(folder), "unexpected")
