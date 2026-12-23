#!/bin/sh
# Build N2N Terminal.app in target/release, or target/debug with --debug. Run on a Mac from
# the repository root. The bundle is signed ad hoc, which runs on this Mac only.
set -eu
profile=release
case "${1:-}" in
--debug) profile=debug ;;
"") cargo build --locked --release ;;
*) echo "usage: $0 [--debug]" >&2; exit 2 ;;
esac
[ "$profile" = release ] || cargo build --locked
app="target/$profile/N2N Terminal.app"
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
rm -rf "$app"
licenses="$app/Contents/Resources/licenses"
mkdir -p "$app/Contents/MacOS" "$licenses"
cp "target/$profile/n2n-terminal" "$app/Contents/MacOS/"
cp assets/n2n-terminal.icns "$app/Contents/Resources/"
cp LICENSE "$licenses/N2N-Terminal.txt"
cp assets/LICENSE-lobe-icons "$licenses/lobe-icons.txt"
cp vendor/alacritty_terminal/LICENSE-APACHE "$licenses/alacritty-terminal.txt"
cp vendor/vte/LICENSE-MIT "$licenses/vte.txt"
sed "s/@VERSION@/$version/g" macos/Info.plist >"$app/Contents/Info.plist"
codesign --force --sign - "$app"
echo "$app"
