if n2n_local_tty && [[ -f $N2N_DIR/agy.sh ]]; then
    local n2n_agy_auto=@AUTO@
    source "$N2N_DIR/agy.sh" && n2n_agy "$@"
else
    command agy "$@"
fi
