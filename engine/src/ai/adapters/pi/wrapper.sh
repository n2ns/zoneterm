local i=1
while (( i < $# )) && [[ ${!i} == -e || ${!i} == --extension ]]; do
    (( i += 1 ))
    if [[ ${!i} == "$N2N_DIR/pi.ts" ]]; then
        command pi "$@"
        return
    fi
    (( i += 1 ))
done
if n2n_plain_launch "${@:i}" && [[ -f $N2N_DIR/pi.ts ]]; then
    # Have Pi place the PTY cursor in its editor for IME input. Explicit preferences win.
    set -- --extension "$N2N_DIR/pi.ts" "$@"
    if [[ @ISOLATE_EXTENSIONS@ == 1 ]]; then set -- --no-extensions "$@"; fi
    PI_HARDWARE_CURSOR=${PI_HARDWARE_CURSOR-1} N2N_PI_AUTO=@AUTO@ command pi "$@"
else
    command pi "$@"
fi
