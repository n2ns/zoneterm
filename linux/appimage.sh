#!/bin/sh
# Build ZoneTerm-<version>-x86_64.AppImage in the `appimage` directory of the Cargo target. Run on
# x86-64 Linux from the repository root. The first run downloads the tools below.
set -eu
[ $# -eq 0 ] || { echo "usage: $0" >&2; exit 2; }
# The program names source files in panic messages. Leave the user name and local folders out.
CARGO_ENCODED_RUSTFLAGS=$(printf '%s\037%s' \
    "--remap-path-prefix=$HOME=~" "--remap-path-prefix=$PWD=zoneterm")
export CARGO_ENCODED_RUSTFLAGS
cargo build --locked --release --bin zoneterm
target=$(cargo metadata --locked --no-deps --format-version 1 |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
[ -n "$target" ] || { echo "Cargo did not report its target directory" >&2; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
output="$target/appimage"
mkdir -p "$output/tools"

# Download a file with a known SHA-256 checksum into `tools`, unless it is there.
fetch() {
    file="$output/tools/$1"
    if ! echo "$2  $file" | sha256sum --check --status 2>/dev/null; then
        curl --fail --silent --show-error --location --output "$file" "$3"
        echo "$2  $file" | sha256sum --check --quiet || {
            echo "$3 does not have the expected checksum" >&2
            rm -f "$file"
            exit 1
        }
    fi
}
github=https://github.com/AppImage
fetch appimagetool-1.9.1 ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 \
    $github/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage
# The static runtime mounts the image without the libfuse2 of the system.
runtime=20251108
fetch runtime-$runtime 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
    $github/type2-runtime/releases/download/$runtime/runtime-x86_64
fetch runtime-$runtime-LICENSE aa154fc9070614bbe7921f89db11efd1dba7a1f3a41685958110e2230f9c0ca1 \
    https://raw.githubusercontent.com/AppImage/type2-runtime/$runtime/LICENSE
chmod +x "$output/tools/appimagetool-1.9.1"

app="$output/ZoneTerm.AppDir"
rm -rf "$app"
share="$app/usr/share"
icons="$share/icons/hicolor"
licenses="$share/licenses/zoneterm"
# The program loads all of its libraries from the system. See docs/linux.md.
install -D "$target/release/zoneterm" "$app/usr/bin/zoneterm"
install linux/AppRun "$app/AppRun"
install -Dm644 linux/zoneterm.desktop "$share/applications/zoneterm.desktop"
install -Dm644 assets/zoneterm.svg "$icons/scalable/apps/zoneterm.svg"
install -Dm644 assets/zoneterm.png "$icons/256x256/apps/zoneterm.png"
# Desktops and appimagetool look for these three at the top.
ln -s usr/share/applications/zoneterm.desktop "$app/zoneterm.desktop"
ln -s usr/share/icons/hicolor/256x256/apps/zoneterm.png "$app/zoneterm.png"
ln -s zoneterm.png "$app/.DirIcon"
install -Dm644 LICENSE "$licenses/ZoneTerm.txt"
install -m644 assets/LICENSE-lobe-icons "$licenses/lobe-icons.txt"
install -m644 assets/LICENSE-pi "$licenses/pi-logo.txt"
install -m644 assets/LICENSE-opencode "$licenses/opencode-logo.txt"
install -m644 "$target"/release/licenses/* "$licenses/"
install -m644 vendor/alacritty_terminal/LICENSE-APACHE "$licenses/alacritty-terminal.txt"
install -m644 vendor/vte/LICENSE-MIT "$licenses/vte.txt"
install -m644 vendor/gpui_platform_linux/LICENSE-APACHE "$licenses/gpui_platform_linux.txt"
install -m644 "$output/tools/runtime-$runtime-LICENSE" "$licenses/appimage-runtime.txt"

image="$output/ZoneTerm-$version-x86_64.AppImage"
rm -f "$image"
# appimagetool is an AppImage too. Extracting it works without FUSE, as in a container. It leaves
# its files in the temporary directory.
TMPDIR="$output/tools" APPIMAGE_EXTRACT_AND_RUN=1 ARCH=x86_64 \
    "$output/tools/appimagetool-1.9.1" --no-appstream \
    --runtime-file "$output/tools/runtime-$runtime" "$app" "$image" >&2
echo "$image"
