# Keep the supporting assets alongside the standalone executable.
target="$HOME/.local/lib/n2n-pi"
if [[ ! -e "$target" ]]; then
    download_release earendil-works/pi
    test -x pi/pi
    mkdir -p "$HOME/.local/lib"
    mv -Tn pi "$target"
fi
test -x "$target/pi"
ln -sT "$target/pi" "$HOME/.local/bin/pi"
