local i=1
while (( i < $# )) && [[ ${!i} == --permission-mode || ${!i} == --settings ]]; do
    (( i += 2 ))
done
if n2n_plain_launch "${@:i}" && [[ -d $N2N_DIR/claude ]]; then
    # Both --settings and --permission-mode can specify an explicit policy.
    if [[ @AUTO@ == 1 && ( $# == 0 || $1 == --continue || $1 == --resume || $1 == --session ) ]]; then
        set -- --dangerously-skip-permissions "$@"
    fi
    command claude --plugin-dir "$N2N_DIR/claude" "$@"
else
    command claude "$@"
fi
