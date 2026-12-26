#!/bin/sh
# Cross-compile ZoneTerm for Windows in WSL. Run from the repository root with a Cargo command and
# its arguments, such as `build --release`.
set -eu
[ $# -gt 0 ] || { echo "usage: $0 <cargo command> [arguments]" >&2; exit 2; }
triple=x86_64-pc-windows-msvc
metadata=$(cargo metadata --locked --format-version 1 --filter-platform $triple)
target=$(printf '%s\n' "$metadata" | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
[ -n "$target" ] || { echo "Cargo did not report its target directory" >&2; exit 1; }
renderer=$(printf '%s\n' "$metadata" |
    grep -o '"manifest_path":"[^"]*/gpui_renderer_d3d11-[^"/]*/Cargo.toml"' | cut -d '"' -f 4)
source="${renderer%/Cargo.toml}/src/shaders.hlsl"
[ -f "$source" ] || { echo "GPUI's shaders.hlsl not found" >&2; exit 1; }

# GPUI compiles its shaders with fxc.exe, but only on Windows. Elsewhere a release build fails and a
# debug build gets empty shaders, unless GPUI_SHADERS_DIR names compiled ones. WSL can run fxc.exe.
# The directory is named after what the shaders depend on, so they are compiled again only when
# GPUI or this script changes.
id=$(cat "$0" "$source" | sha256sum | cut -c 1-16)
shaders="$target/xwin-shaders/$id"
if [ ! -d "$shaders" ]; then
    fxc=${GPUI_FXC_PATH:-$(printf '%s\n' \
        "/mnt/c/Program Files (x86)/Windows Kits/10/bin/"*/x64/fxc.exe | sort -V | tail -n 1)}
    [ -f "$fxc" ] || {
        echo "fxc.exe not found. Install the Windows SDK or set GPUI_FXC_PATH." >&2
        exit 1
    }
    new="$shaders.$$"
    trap 'rm -rf "$new"' EXIT
    mkdir -p "$new"
    # The names, profiles and flags are those of build.rs in gpui_renderer_d3d11, which stops if a
    # shader is missing.
    for module in quad opaque_quad shadow path_tile underline monochrome_sprite \
        subpixel_sprite polychrome_sprite; do
        for stage in vertex:vs fragment:ps; do
            log=$("$fxc" /nologo /T "${stage#*:}_4_1" /E "${module}_${stage%:*}" /O3 \
                /Fo "$(wslpath -w "$new")\\${module}_${stage#*:}.cso" \
                "$(wslpath -w "$source")" 2>&1) || { printf '%s\n' "$log" >&2; exit 1; }
        done
    done
    mv "$new" "$shaders"
    trap - EXIT
fi
export GPUI_SHADERS_DIR="$shaders"
command=$1
shift
exec cargo xwin "$command" --locked --target $triple "$@"
