#!/bin/bash
# Run a command in a desktop of its own on an invisible X display, for tests on a machine without
# a graphical session. See docs/linux.md.
# usage: linux/desktop.sh gnome|kde|xfwm command...
# SCALE sets the scale factor, OUTPUTS=2 adds a second monitor (kde only), and INPUT_METHOD=1
# starts Chinese Pinyin: IBus in GNOME, Fcitx 5 in the others. In the command, HOST_DISPLAY is the
# X display that xdotool and import can use to press keys and take pictures, also with Wayland.
set -eu
usage() {
    sed -n 's/^# usage: /usage: /p' "$0" >&2
    exit 2
}
[ $# -ge 2 ] || usage
if [ -z "${ZONETERM_DESKTOP_DIR:-}" ]; then
    case $1 in gnome | kde | xfwm) ;; *) usage ;; esac
    dir=$(mktemp -d)
    trap 'rm -rf "$dir"' EXIT
    trap 'exit 130' INT TERM
    mkdir -m 700 "$dir/run"
    # Nothing from the settings of the user, or for them. The session bus starts with these too,
    # because the services that it starts inherit them.
    unset WAYLAND_DISPLAY DISPLAY XMODIFIERS
    # A container may set neither, but a login session does.
    export USER="${USER:-$(id -un)}" SHELL="${SHELL:-/bin/bash}"
    status=0
    ZONETERM_DESKTOP_DIR=$dir XDG_RUNTIME_DIR=$dir/run XDG_CONFIG_HOME=$dir/config \
        XDG_DATA_HOME=$dir/data XDG_CACHE_HOME=$dir/cache XDG_STATE_HOME=$dir/state \
        LIBGL_ALWAYS_SOFTWARE=1 dbus-run-session -- bash "$0" "$@" || status=$?
    exit $status
fi

dir=$ZONETERM_DESKTOP_DIR
desktop=$1
shift
scale=${SCALE:-1}
# The desktop keeps 1920x1200 logical pixels, which the window test needs.
width=$(awk "BEGIN { printf \"%d\", 1920 * $scale }")
height=$(awk "BEGIN { printf \"%d\", 1200 * $scale }")
started=()
finish() {
    # A compositor that ignores the signal would keep a processor busy.
    kill "${started[@]}" 2>/dev/null || true
    sleep 0.5
    kill -9 "${started[@]}" 2>/dev/null || true
}
trap finish EXIT
trap 'exit 130' INT TERM
start() {
    "$@" >>"$dir/log" 2>&1 &
    started+=($!)
}
wait_for() {
    for _ in $(seq 150); do
        if "$@" >/dev/null 2>&1; then return; fi
        sleep 0.1
    done
    echo "The desktop did not start: $*" >&2
    tail -n 20 "$dir/log" >&2
    exit 1
}

# Xvfb writes the number of the free display that it found.
Xvfb -displayfd 3 -screen 0 "$((width * ${OUTPUTS:-1}))x${height}x24" 3>"$dir/display" \
    >>"$dir/log" 2>&1 &
started+=($!)
wait_for test -s "$dir/display"
DISPLAY=:$(cat "$dir/display")
export DISPLAY HOST_DISPLAY=$DISPLAY

if [ -n "${INPUT_METHOD:-}" ]; then
    mkdir -p "$dir/config/fcitx5"
    printf '%s\n' '[Groups/0]' Name=Default 'Default Layout=us' DefaultIM=pinyin \
        '[Groups/0/Items/0]' Name=pinyin Layout= '[GroupOrder]' 0=Default \
        >"$dir/config/fcitx5/profile"
fi

socket=zoneterm-test
case $desktop in
gnome)
    # GNOME Shell needs a system bus, but none of its services.
    start dbus-daemon --session --nofork --address="unix:path=$dir/run/system"
    wait_for test -S "$dir/run/system"
    if [ -n "${INPUT_METHOD:-}" ]; then
        gsettings set org.gnome.desktop.input-sources sources "[('ibus', 'libpinyin')]"
    fi
    # Otherwise a notification says that the screen cannot be locked.
    gsettings set org.gnome.desktop.lockdown disable-lock-screen true
    # Without this, GNOME offers no fractional scale factors.
    gsettings set org.gnome.mutter experimental-features "['scale-monitor-framebuffer']"
    export XDG_CURRENT_DESKTOP=GNOME
    DBUS_SYSTEM_BUS_ADDRESS=unix:path=$dir/run/system MUTTER_DEBUG_DUMMY_MODE_SPECS=${width}x$height \
        MUTTER_DEBUG_DUMMY_MONITOR_SCALES=$scale \
        start gnome-shell --nested --wayland --wayland-display=$socket
    ;;
kde)
    export XDG_CURRENT_DESKTOP=KDE
    KWIN_COMPOSE=Q start kwin_wayland ${INPUT_METHOD:+--inputmethod /usr/bin/fcitx5} \
        --x11-display "$DISPLAY" --width 1920 --height 1200 --scale "$scale" \
        --output-count "${OUTPUTS:-1}" --socket $socket --no-lockscreen
    ;;
xfwm)
    start xfwm4
    [ "$scale" = 1 ] || export GPUI_X11_SCALE_FACTOR=$scale
    if [ -n "${INPUT_METHOD:-}" ]; then
        export XMODIFIERS=@im=fcitx
        start fcitx5
    fi
    ;;
esac
if [ "$desktop" != xfwm ]; then
    wait_for test -S "$dir/run/$socket"
    export WAYLAND_DISPLAY=$socket
fi
sleep 3
if [ "$desktop" = gnome ]; then
    # Leave the overview, which keeps the focus from new windows.
    xdotool key Escape
    sleep 1
fi
[ "$desktop" = xfwm ] || unset DISPLAY

"$@" &
command=$!
started=("$command" "${started[@]}")
status=0
wait "$command" || status=$?
exit $status
