if n2n_local_tty && [[ -f $N2N_DIR/agy.sh ]]; then
    local n2n_agy_auto=@AUTO@
    # An interactive zsh also expands global aliases while it reads the file.
    if [[ -n ${ZSH_VERSION-} ]]; then setopt no_aliases; fi
    source "$N2N_DIR/agy.sh" && n2n_agy "$@"
else
    command agy "$@"
fi
