if n2n_local_tty && [[ -s $N2N_DIR/token && ( $# == 0 || $1 == resume || $1 == fork ) &&
    $(command codex --help </dev/null 2>/dev/null) == *--no-daemon* ]]; then
    if [[ @AUTO@ == 1 && ( $# == 0 || $# == 1 || ( $# == 2 && $2 =~ ^[0-9a-f-]{36}$ ) ) ]]; then
        set -- --dangerously-bypass-approvals-and-sandbox "$@"
    fi
    OSC7577_TOKEN=$(<"$N2N_DIR/token") command codex --no-daemon "$@"
else
    command codex "$@"
fi
