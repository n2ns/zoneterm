# Only compiled adapter commands are inserted into this script.
set -eu
export PATH="@CLIENT_PATH@"
name=$1

download() {
    curl -q -fsSL --proto =https --proto-redir =https --connect-timeout 15 --max-time 240 \
        --output "$2" "$1"
    test -s "$2"
}

install_script() {
    download "$1" "$work/install"
    "/bin/$2" "$work/install" "${@:3}"
}

download_release() {
    local base="https://github.com/$1/releases/latest/download" asset="$name-$os-$arch.${2:-tar.gz}"
    download "$base/$asset" "$asset"
    download "$base/SHA256SUMS" SHA256SUMS
    awk -v file="$asset" '$2 == file { print $1 "  " file }' SHA256SUMS >expected
    if [[ $os == darwin ]]; then
        shasum -a 256 --check --strict expected
    else
        sha256sum --check --strict expected
    fi
    # The tar of macOS also reads ZIP files.
    tar -xzf "$asset" --no-same-owner
}

install_cli() {
    # Serialize writes across ZoneTerm windows and recheck the executable under the lock.
    mkdir -p "$HOME/.local/bin"
    exec 9<"$HOME/.local/bin"
    os=$(uname -s | tr DL dl)
    if [[ $os == darwin ]]; then
        # Older versions of macOS have no command that locks an open file.
        perl -MFcntl=:flock -e 'open(my $file, "<&=", 9) or die; alarm 300; flock($file, LOCK_EX) or die'
    else
        flock -w 300 9
    fi
    if type -P "$name" >/dev/null; then return 0; fi
    case "$(uname -m)" in
        x86_64) arch=x64 ;;
        aarch64|arm64) arch=arm64 ;;
        *) return 1 ;;
    esac
    work=$(mktemp -d "$HOME/.local/n2n-install.XXXXXXXXXX")
    trap 'rm -rf -- "$work"' EXIT
    cd "$work"
    # Refuse package-manager fallbacks even when the user's shell has npm installed.
    mkdir blocked
    printf '#!/bin/sh\nexit 126\n' >blocked/npm
    chmod +x blocked/npm
    ln -s npm blocked/npx
    export PATH="$work/blocked:$PATH"
    @INSTALL@
}

install_cli >/dev/null
printf '\000n2n-installed\000'
