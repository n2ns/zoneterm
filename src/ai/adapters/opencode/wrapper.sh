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
if overlay=$(@HELPER@ opencode-config); then
    local -x OPENCODE_CLI_CONFIG_CONTENT="$overlay"
fi
if [[ @AUTO@ == 1 ]]; then set -- --auto "$@"; fi
command opencode --standalone "$@"
