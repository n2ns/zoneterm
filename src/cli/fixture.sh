# Exercise argument passing and digest verification without running vendor code.
set -eu
sandbox=$(mktemp -d)
trap 'rm -rf -- "$sandbox"' EXIT
export HOME="$sandbox"
export PATH=/usr/bin:/bin
type() { return 1; }
export original="$HOME" client="$1"
fixture_download() {
    while [[ $1 != --output ]]; do shift; done
    [[ $3 == https://* ]] || return 1
    case "$3" in
        https://github.com/*/releases/latest/download/*-"$(uname -s | tr DL dl)"-*)
            if [[ $client == pi ]]; then
                mkdir -p bundle/pi
                touch bundle/pi/pi
                chmod +x bundle/pi/pi
            else
                mkdir -p bundle
                touch bundle/opencode
                chmod +x bundle/opencode
            fi
            # Only the tar of macOS writes and reads ZIP files.
            tar -acf "$2" -C bundle .
            if command -v sha256sum >/dev/null; then sha256sum "$2"; else shasum -a 256 "$2"; fi >digest
            if [[ $download_status == 2 ]]; then printf 'bad' >>"$2"; fi
            return 0 ;;
        https://github.com/*/releases/latest/download/SHA256SUMS)
            cp digest "$2"
            return 0 ;;
    esac
    cat >"$2" <<'SCRIPT'
set -eu
if ( : <>/dev/tty ) 2>/dev/null; then exit 1; fi
case "$client" in
    agy) test "$1" = --dir && test "$2" = "$original/.local/bin" && test "$HOME" != "$original" ;;
    opencode) test "$1" = --no-modify-path && test "$2" = --binary && test -x "$3" ;;
    codex) test "$CODEX_NON_INTERACTIVE" = 1 ;;
    claude) test "$#" = 0 ;;
    *) exit 1 ;;
esac
SCRIPT
    return "$download_status"
}
