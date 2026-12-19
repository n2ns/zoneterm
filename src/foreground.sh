unset N2N_BRIDGE
# This private directory belongs only to the current PTY. No user rc/plugin files are edited.
n2n_dir=
prepare_integrations() {
    (umask 077; printf %s "$N2N_PTY_TOKEN" > "$n2n_dir/token")
    cat > "$n2n_dir/event" <<'N2N_EVENT'
@EVENT@
N2N_EVENT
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
    if [ -n "$n2n_dir" ] && [ -x "$n2n_dir/event" ]; then
        if [ -d "$n2n_dir/zsh" ]; then
            exec /usr/bin/env N2N_DIR="$n2n_dir" N2N_TTY="$(tty)" ZDOTDIR="$n2n_dir/zsh" \
                ${ZDOTDIR+"N2N_ZDOTDIR=$ZDOTDIR"} "$SHELL" "$@"
        fi
        exec /usr/bin/env N2N_DIR="$n2n_dir" N2N_TTY="$(tty)" \
@WRAPPERS@ "$SHELL" "$@"
    fi
    exec "${SHELL:-/bin/sh}" "$@"
}

# Both launch and monitor reports use the same PTY key, never a command-line argument.
n2n_sign='
    use strict;
    my $key = $ENV{N2N_PTY_TOKEN} // "";
    sub report {
        my ($osc, $body) = @_;
        return unless length $key && eval {require Digest::SHA; 1};
        my $mac = Digest::SHA::sha256_hex("$body:$key");
        print "\033]$osc;$body:$mac\007";
    }
'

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
if [ -x /usr/bin/perl ] && [ -t 1 ]; then
    if { [ "${SHELL##*/}" = bash ] || [ "${SHELL##*/}" = zsh ]; } &&
        { [ "$#" = 0 ] || [ "$n2n_mode" = --agent ]; }; then
        n2n_dir=$(mktemp -d /tmp/n2n-ai.XXXXXXXXXX) && prepare_integrations
    fi
    /usr/bin/perl -MPOSIX -e "$n2n_sign"'
        my ($shell, $dir, $mode) = @ARGV;
        $SIG{HUP} = $SIG{TERM} = sub {exit};
        END {
            if ($dir && $dir =~ m{\A/tmp/n2n-ai\.[a-zA-Z0-9]{10}\z}) {
                unlink "$dir/$_" for qw(event token @FILES@);
                rmdir "$dir/$_" for qw(@DIRS@);
                rmdir $dir;
            }
        }
        $SIG{INT} = $SIG{QUIT} = "IGNORE";
        $| = 1;
@PROC@

        sub foreground {
            my ($pid) = @_;
            return "" if !$pid || $pid <= 0;
            my ($name, $script) = proc_args($pid);
            $name //= "";
            if ($name =~ m{(?:^|/)node(?:js)?$}) {
                $name = $script // "";
            }
@PROCESSES@
            return "";
        }

@MONITORS@
        report(7504, "launcher=$shell") if $mode eq "--agent";
        my $last = "";
        my $cwd = "";
        my $last_pid = 0;
        my $next_check = 0;
        while (getppid() == $shell) {
            my $pid = POSIX::tcgetpgrp(1);
            last unless defined $pid;
            # PID changes are checked every tick. Avoid repeatedly opening the
            # same command line while an AI program owns the terminal.
            my $agent = $last;
            my $check = $pid != $last_pid || $next_check-- <= 0;
            if ($check) {
                $agent = $pid == $shell ? "" : foreground($pid);
                last unless defined(my $current = POSIX::tcgetpgrp(1));
                next if $current != $pid;
                $next_check = $agent ? 4 : 0;
            }
            # A command chain may replace an AI with the same executable
            # without the monitor ever sampling the shell in between.
            if ($agent ne $last || ($agent && $pid != $last_pid)) {
                report(7506, $agent ? "fg:$agent:$pid" : "fg:");
                $last = $agent;
            } else {
                # Report the shell directory, never a temporary directory of a subprocess.
                my $path = proc_cwd($shell);
                if (defined $path && $path ne $cwd && $path !~ /[\x00-\x1f\x7f]/) {
                    require MIME::Base64;
                    report(7506, "cwd:" . MIME::Base64::encode_base64($path, ""));
                    $cwd = $path;
                }
            }
            $last_pid = $pid;
@POLL@
            select undef, undef, undef, 0.35;
        }
    ' "$$" "$n2n_dir" "$n2n_mode" </dev/null 2>/dev/null &
fi
if [ "$n2n_mode" = "--agent" ]; then
    # The command is a fixed CLI name supplied by Session::launch. Load the
    # interactive PATH, then leave the terminal open even if the CLI fails.
    /usr/bin/perl -e "$n2n_sign"'report(7506, shift)' "fg:$2" 2>/dev/null
    if [ "$1" = --restore-agent ]; then
        # WSL may have fallen back to another folder. Recheck the physical cwd,
        # home and the default session store from saved.py after loading profiles.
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
    elif [ -n "$n2n_return" ]; then
        shift
        ( login_shell -ilc '[ "$1" -ef . ] || exit 1; shift; "$@"' n2n-launch "$n2n_return" "$@" )
    else
        shift
        ( login_shell -ilc '"$@"' n2n-launch "$@" )
    fi
    /usr/bin/perl -e "$n2n_sign"'report(7506, shift)' "exit:$?" 2>/dev/null
    # An in-place launch already has a shell waiting in the original PTY.
    if [ -n "$n2n_return" ]; then exit; fi
elif [ "$#" -gt 0 ]; then
    unset N2N_PTY_TOKEN
    exec "$@"
fi
login_shell -l
