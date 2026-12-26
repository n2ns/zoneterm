#!/bin/sh
# Run from the repository root on the Mac, locally or over SSH.
set -eu
if [ "$#" -gt 1 ] || { [ "$#" -eq 1 ] && [ -z "$1" ]; }; then
    echo "Usage: sh $0 [case]" >&2
    exit 2
fi
if [ "$(uname -s)" != Darwin ] || [ ! -f src/workspace/window_test/cases.rs ]; then
    echo "Run from the N2N Terminal checkout on macOS." >&2
    exit 2
fi
# macOS sh supports pipefail. A harness failure must survive the output filter.
# shellcheck disable=SC3040
set -o pipefail
uid=$(id -u)
if [ "$(stat -f %u /dev/console)" != "$uid" ]; then
    echo "The current user does not own the foreground desktop." >&2
    exit 2
fi

export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:$PATH"
cargo build --locked --features window-test --bin n2n-terminal
target=$(cargo metadata --locked --no-deps --format-version 1 |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
[ -n "$target" ] && [ -x "$target/debug/n2n-terminal" ] || exit 1

# Run the harness on the main thread of the logged-in Aqua session.
run_on_desktop() {
    if [ "$(launchctl managername)" = Aqua ]; then
        "$@"
    else
        sudo -n launchctl asuser "$uid" sudo -n -u "$(id -un)" "$@"
    fi
}
# The desktop shell expands its own positional arguments after sudo.
# shellcheck disable=SC2016
run_on_desktop /bin/sh -c '
    set -e
    cd "$1"
    export PATH="$2"
    unset N2N_TEST_LIVE N2N_TEST_RESTART_DIR N2N_WINDOW_CASE
    if [ -n "$4" ]; then export N2N_WINDOW_CASE="$4"; fi
    exec /usr/bin/caffeinate -di "$3"
' window-test "$PWD" "$PATH" "$target/debug/n2n-terminal" "${1:-}" 2>&1 |
    awk -v single="$#" '
        /^Window case: [a-z-]+$/ { started++; print; fflush() }
        /^Window case [a-z-]+: .*\(completed=(true|false)\)$/ {
            print $3, $NF
            if ($NF == "(completed=true)") completed++
            else failed = 1
            fflush()
        }
        /^N2N_WINDOW_CASE_COMPLETE$/ { print; completed++ }
        /panicked at/ {
            for (i = 1; i <= NF; i++)
                if ($i ~ /^src\/[a-zA-Z0-9_\/.]+\.rs:[0-9]+:[0-9]+:$/) print "Panic at", $i
        }
        END { if (!completed || failed || (single ? completed != 1 : completed != started)) exit 1 }
    '
