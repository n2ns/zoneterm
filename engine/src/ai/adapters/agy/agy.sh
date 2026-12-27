# Both Bash and zsh source this file.
# Prepare a session-only override. Leave existing commands to agy.
n2n_agy_settings() {
    @HELPER@ agy-settings "$HOME/.gemini/antigravity-cli/settings.json" 2>/dev/null
}

n2n_agy() {
    local inline= override=
    local -a args=("$@") permission=()
    if [[ ${1-} == --settings && ${2-} =~ ^[[:space:]]*[{] ]]; then
        inline=$2
        shift 2
    fi
    if [[ $# != 0 && ! ( $# == 2 && $1 == --conversation && $2 =~ ^[0-9a-f-]{36}$ ) ]]; then
        AGY_CLI_OSC94=${AGY_CLI_OSC94:-on} command agy "${args[@]}"
        return
    fi
    # Permission policy applies even when the status overlay is unavailable.
    if [[ ${n2n_agy_auto-} == 1 ]] && { [[ -z $inline ]] ||
        printf %s "$inline" | @HELPER@ agy-auto 2>/dev/null; }; then
        permission=(--dangerously-skip-permissions)
    fi
    if [[ -t 0 && -t 1 && -n ${N2N_DIR-} && -x $N2N_DIR/event &&
          -n ${HOME-} && -z ${GEMINI_HOME-}${ANTIGRAVITY_CONFIG_REL_DIR-} &&
          -z ${ANTIGRAVITY_APP_DATA_DIR-}${ANTIGRAVITY_EXECUTABLE_DATA_DIR-} &&
          -z ${ANTIGRAVITY_SIDECAR_APP_DATA_DIR-} ]] &&
       override=$(printf %s "$inline" | n2n_agy_settings) &&
       [[ $(command agy --help </dev/null 2>&1) == *"--settings "* ]]; then
        local -x N2N_DIR=$N2N_DIR
        if [[ $override == pipe:* ]]; then
            # Keep configured commands out of agy argv and off disk.
            AGY_CLI_OSC94=${AGY_CLI_OSC94:-on} command agy "${permission[@]}" --settings <(printf %s "${override#pipe:}") "$@"
            return
        fi
        args=(--settings "$override" "$@")
    fi
    AGY_CLI_OSC94=${AGY_CLI_OSC94:-on} command agy "${permission[@]}" "${args[@]}"
}
