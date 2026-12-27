# Changes to GPUI on Linux

This directory contains the library source, manifest and Apache license from the crates.io release
of gpui_platform_linux 0.3.0 (upstream commit 531fd5df2f7fb9c6f8406f885c5254dfa5755ba9). The
archive SHA-256 is `661f1ddbc3dd778f083f4bdffc931dfc13ad02c6d4c1b6b434c4b85dbcf12f51`.

## Input methods on X11

In `src/linux/x11/client.rs`, requests about an input context wait until the XIM server has
created one. Upstream sends them as soon as the window gets the focus, also between the connection
to the server and its reply. Fcitx 5 then answers with an error that `zed-xim` cannot read, and
GPUI gives up XIM until the application restarts. That happened in about half of the starts.

To check a replacement, start ZoneTerm several times under `INPUT_METHOD=1 linux/desktop.sh xfwm`
(see [linux.md](../../docs/linux.md#testing-without-a-screen)) and type Pinyin each time.

## Notification clicks on Wayland

Before a desktop reports a click on a notification, it sends an activation token, which lets one
window take the focus. Upstream ignores it, so GNOME does not raise the window.
`src/linux/system_notifications.rs` keeps the token, and `activate` in `src/linux/wayland/window.rs`
uses it within 5 seconds. GNOME sends the token only to the D-Bus connection that posted the
notification. `notify-rust` offers no access to that connection, so the file calls the
notification service through `zbus` instead, and `Cargo.toml` names that crate.

To check a replacement, install a desktop entry whose name is the application ID, cover the window
with another one under `linux/desktop.sh gnome`, and click a notification.

## Display sizes on Wayland

`src/linux/wayland/client.rs` asks for the logical position and size of each display through
`xdg-output`. Upstream divides the pixels by the scale of `wl_output`, which is the next whole
factor when the real one is fractional. At 1.5, displays then seem smaller than they are, and
ZoneTerm restored large windows at a smaller size.

To check a replacement, run the window test under `SCALE=1.5 linux/desktop.sh gnome`. Its
`navigation` case compares the display with a full-screen window.
