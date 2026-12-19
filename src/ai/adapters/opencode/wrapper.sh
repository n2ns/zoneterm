# Only local interactive V2 launches use the per-PTY plugin and private server.
if ! n2n_local_tty || [[ ! -r $N2N_DIR/opencode/tui.ts ]] ||
    ! [[ $# == 0 || ( $# == 1 && ( $1 == -c || $1 == --continue ) ) ||
        ( $# == 2 && ( $1 == -s || $1 == --session ) && $2 == ses_* ) ]] ||
    [[ $(command opencode --version </dev/null 2>/dev/null) != "opencode v2."* ]]; then
    command opencode "$@"
    return
fi
# CLI config overlays replace arrays. Carry forward any user plugin entries.
local overlay
if overlay=$(/usr/bin/python3 -I - <<\N2N_OPENCODE
import json, os, pathlib, sys
try:
    env = os.environ
    config = json.loads(env.get("OPENCODE_CLI_CONFIG_CONTENT") or "{}")
    root = env.get("XDG_CONFIG_HOME") or pathlib.Path.home() / ".config"
    path = pathlib.Path(root) / "opencode/cli.json"
    disk = json.loads(path.read_text()) if path.exists() else {}
    if "plugins" not in config:
        config["plugins"] = disk.get("plugins", [])
    # The default shared tab strip shows unrelated sessions from the same directory.
    if "tabs" not in disk and "tabs" not in config:
        config["tabs"] = {"mode": "off"}
    plugin = env["N2N_DIR"] + "/opencode"
    config["plugins"].append(plugin)
    print(json.dumps(config))
except (OSError, ValueError, TypeError, AttributeError):
    sys.exit(1)
N2N_OPENCODE
); then
    local -x OPENCODE_CLI_CONFIG_CONTENT="$overlay"
fi
if [[ @AUTO@ == 1 ]]; then set -- --auto "$@"; fi
command opencode --standalone "$@"
