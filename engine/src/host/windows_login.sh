    if [ -n "${WSL_INTEROP-}" ]; then
        if [ -z "$n2n_dir" ] || [ ! -x "$n2n_dir/event" ]; then
            # Shells without ZoneTerm hooks can only inherit the launch environment.
            n2n_windows_path() {
@PATH_BODY@
            }
            n2n_windows_path
        elif [ "$1" = -ilc ]; then
            # No prompt for a direct launch. Keep the original argv after the command.
            n2n_command=$2
            shift 2
            set -- -ilc "n2n_windows_path
$n2n_command" "$@"
        elif [ "${SHELL##*/}" = bash ]; then
            # Bash reads ENV in POSIX mode. Only undo the mode if we enabled it.
            if cat > "$n2n_dir/login.bash" <<'N2N_BASH_LOGIN'
@BASH_LOGIN@
N2N_BASH_LOGIN
            then
                unset N2N_SAVED_ENV
                if [ -n "${ENV+x}" ]; then export N2N_SAVED_ENV="$ENV"; fi
                export ENV="$n2n_dir/login.bash"
                # Bash invoked as /bin/sh has local POSIX flags. Only exported
                # flags would put the user's own Bash in POSIX mode.
                export N2N_NORMAL_BASH=1
                if [ -n "${POSIXLY_CORRECT+x}${POSIX_PEDANTIC+x}${SHELLOPTS+x}" ]; then
                    if /usr/bin/printenv POSIXLY_CORRECT >/dev/null ||
                        /usr/bin/printenv POSIX_PEDANTIC >/dev/null; then
                        unset N2N_NORMAL_BASH
                    else
                        case ":$(/usr/bin/printenv SHELLOPTS):" in
                            *:posix:*) unset N2N_NORMAL_BASH ;;
                        esac
                    fi
                fi
                set -- --posix "$@"
            fi
        fi
    fi
