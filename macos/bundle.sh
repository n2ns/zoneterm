#!/bin/sh
# Build N2N Terminal.app in the release directory of the Cargo target, or in debug with
# --debug. Run on a Mac from the repository root. The bundle is signed ad hoc, which runs on this Mac only.
set -eu
profile=release
# The program names source files in panic messages. Leave the user name and local folders out.
CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037%s' \
    "--remap-path-prefix=$HOME=~" "--remap-path-prefix=$PWD=n2n-terminal")
export CARGO_ENCODED_RUSTFLAGS
case "${1:-}" in
--debug) profile=debug ;;
"") cargo build --locked --release ;;
*) echo "usage: $0 [--debug]" >&2; exit 2 ;;
esac
[ "$profile" = release ] || cargo build --locked
target=$(cargo metadata --locked --no-deps --format-version 1 |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
[ -n "$target" ] || { echo "Cargo did not report its target directory" >&2; exit 1; }
app="$target/$profile/N2N Terminal.app"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
rm -rf "$app"
licenses="$app/Contents/Resources/licenses"
mkdir -p "$app/Contents/MacOS" "$licenses"
cp "$target/$profile/n2n-terminal" "$app/Contents/MacOS/"
cp assets/n2n-terminal.icns "$app/Contents/Resources/"
cp LICENSE "$licenses/N2N-Terminal.txt"
cp assets/LICENSE-lobe-icons "$licenses/lobe-icons.txt"
cp assets/LICENSE-pi "$licenses/pi-logo.txt"
cp assets/LICENSE-opencode "$licenses/opencode-logo.txt"
# Only a release build collects these.
[ "$profile" = debug ] || cp "$target"/release/licenses/* "$licenses/"
cp vendor/alacritty_terminal/LICENSE-APACHE "$licenses/alacritty-terminal.txt"
cp vendor/vte/LICENSE-MIT "$licenses/vte.txt"
sed "s/@VERSION@/$version/g" macos/Info.plist >"$app/Contents/Info.plist"
codesign --force --sign - "$app"
echo "$app"
