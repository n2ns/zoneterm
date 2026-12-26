    [ -n "${WSL_INTEROP-}" ] || return 0
    local n2n_target n2n_rest n2n_entry n2n_pass
    for n2n_target in /mnt/c/Windows /mnt/c/Windows/System32 /mnt/c/Windows/System32/WindowsPowerShell/v1.0; do
        # A literal match avoids probing unrelated directories on the common path.
        # Unlike case, test uses exact equality even with Bash nocasematch.
        for n2n_pass in literal alias; do
            n2n_rest="${PATH-}:"
            while [ -n "$n2n_rest" ]; do
                n2n_entry=${n2n_rest%%:*}
                n2n_rest=${n2n_rest#*:}
                [ -n "$n2n_entry" ] || continue
                if [ "${n2n_entry%/}" = "$n2n_target" ] ||
                    { [ "$n2n_pass" = alias ] && [ "$n2n_entry" -ef "$n2n_target" ]; }; then
                    continue 3
                fi
            done
        done
        if [ -d "$n2n_target" ]; then
            PATH=${PATH:+"$PATH:"}$n2n_target
        fi
    done
    export PATH
