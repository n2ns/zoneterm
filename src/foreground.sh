unset N2N_BRIDGE
# This private directory belongs only to the current PTY. No user rc/plugin files are edited.
n2n_dir=
prepare_integrations() {
    (umask 077; printf %s "$N2N_PTY_TOKEN" > "$n2n_dir/token")
    # Write the helper path as it is now, so hooks work whatever HOME they run with.
    n2n_helper=$(printf %s @HELPER@ | sed "s/'/'\\\\''/g")
    printf "#!/bin/sh\nexec '%s' event \"\$@\"\n" "$n2n_helper" > "$n2n_dir/event"
    unset n2n_helper
@ASSETS@
    chmod 700 "$n2n_dir/event"
    if [ "${SHELL##*/}" = zsh ]; then
        mkdir "$n2n_dir/zsh" || return 1
        cat > "$n2n_dir/zsh/.zshenv" <<'N2N_ZSH'
@ZSHENV@
N2N_ZSH
    fi
}

# Bash and zsh load their normal login files, so user aliases/functions still take precedence.
login_shell() {
    unset N2N_PTY_TOKEN
@SYSTEM_PATH@
    if [ -n "$n2n_dir" ] && [ -x "$n2n_dir/event" ]; then
        if [ -d "$n2n_dir/zsh" ]; then
            exec /usr/bin/env N2N_DIR="$n2n_dir" N2N_TTY="$n2n_tty" ZDOTDIR="$n2n_dir/zsh" \
                ${ZDOTDIR+"N2N_ZDOTDIR=$ZDOTDIR"} "$SHELL" "$@"
        fi
        exec /usr/bin/env N2N_DIR="$n2n_dir" N2N_TTY="$n2n_tty" \
@WRAPPERS@ "$SHELL" "$@"
    fi
    exec "${SHELL:-/bin/sh}" "$@"
}

# Both direct launches and verified restarts use the same foreground monitor.
n2n_return=
if [ "$1" = --return-to-shell ]; then
    n2n_return=$2
    shift 2
fi
n2n_mode=$1
if [ "$n2n_mode" = --restore-agent ]; then
    n2n_mode=--agent
fi

# Stays on this PTY only. Never read from the interactive input stream.
if [ -x @HELPER@ ] && [ -t 1 ]; then
    if { [ "${SHELL##*/}" = bash ] || [ "${SHELL##*/}" = zsh ]; } &&
        { [ "$#" = 0 ] || [ "$n2n_mode" = --agent ]; }; then
        # The monitor removes this directory. Until it runs, closing the terminal removes it here.
        # Bash can run the trap before an assignment, so set the name before creating anything.
        trap 'rm -rf "$n2n_dir"; exit' HUP
        n2n_dir=$(mktemp -u /tmp/n2n-ai.XXXXXXXXXX)
        if mkdir -m 700 "$n2n_dir"; then prepare_integrations; else n2n_dir=; fi
    fi
    # Both launch and monitor reports are signed with the PTY key, never a command-line argument.
    # It ignores HUP until it handles the signal itself. Never ignore HUP in this shell: macOS
    # sends it only once.
    (
        trap '' HUP
        exec @HELPER@ monitor "$$" "$n2n_dir" "$n2n_mode" "@FILES@" "@DIRS@" @CLIENTS@
    ) </dev/null 2>/dev/null &
    # Running tty gives the monitor time to ignore HUP before the trap ends. End the trap before
    # login_shell: its exec drops a signal caught while expanding the arguments.
    n2n_tty=$(tty)
    trap - HUP
    # Dash can drop a signal that arrives as the trap ends.
    [ -t 1 ] || exit
fi
if [ "$n2n_mode" = "--agent" ]; then
    # The command is a fixed CLI name supplied by Session::launch. Load the
    # interactive PATH, then leave the terminal open even if the CLI fails.
    @HELPER@ report 7506 "fg:$2" 2>/dev/null
    if [ "$1" = --restore-agent ]; then
        # WSL may have fallen back to another folder. Recheck the physical cwd,
        # home and the default session store after loading profiles.
        (
            [ "$#" -ge 4 ] && [ "$3" -ef . ] || exit 1
            name=$2
            shift 3
            login_shell -ilc '
                [ "$#" -ge 4 ] && [ -n "$1" ] && [ "$1" = "$(/bin/pwd -P)" ] &&
                    [ -n "$2" ] && [ "$2" = "${HOME-}" ] || exit 1
                # A same-name function in a login profile can switch accounts
                # or storage. Only run the per-terminal wrapper on restart.
                [ -n "${N2N_DIR-}" ] || exit 1
                if [ -n "${ZSH_VERSION-}" ]; then
                    [ "${functions_source[$3]-}" = "$N2N_DIR/zsh/.zshenv" ] || exit 1
                else
                    [ "$(shopt -s extdebug && declare -F "$3")" = "$3 0 environment" ] || exit 1
                fi
                case "$3" in
@RESTORE@
                    *) exit 1 ;;
                esac || exit 1
                shift 2
                "$@"
            ' n2n-launch "$(/bin/pwd -P)" "${HOME-}" "$name" "$@"
        )
    else
        # Host startup can fall back to another directory, and a profile can change it again.
        (
            name=$2
            directory=$3
            if [ "$directory" = "~" ]; then directory=${HOME-}; fi
            [ "$directory" -ef . ] || exit 1
            shift 3
            login_shell -ilc '[ "$1" -ef . ] || exit 1; shift; "$@"' n2n-launch "$directory" "$name" "$@"
        )
    fi
    @HELPER@ report 7506 "exit:$?" 2>/dev/null
    # An in-place launch already has a shell waiting in the original PTY.
    if [ -n "$n2n_return" ]; then exit; fi
elif [ "$#" -gt 0 ]; then
    unset N2N_PTY_TOKEN
    exec "$@"
fi
login_shell -l
