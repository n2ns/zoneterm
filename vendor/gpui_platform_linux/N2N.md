# Input methods on X11

This directory contains the library source, manifest and Apache license from the crates.io release
of gpui_platform_linux 0.3.0 (upstream commit 531fd5df2f7fb9c6f8406f885c5254dfa5755ba9). The
archive SHA-256 is `661f1ddbc3dd778f083f4bdffc931dfc13ad02c6d4c1b6b434c4b85dbcf12f51`.

In `src/linux/x11/client.rs`, requests about an input context wait until the XIM server has
created one. Upstream sends them as soon as the window gets the focus, also between the connection
to the server and its reply. Fcitx 5 then answers with an error that `zed-xim` cannot read, and
GPUI gives up XIM until the application restarts. That happened in about half of the starts.

To check a replacement, start ZoneTerm several times under `INPUT_METHOD=1 linux/desktop.sh xfwm`
(see [linux.md](../../docs/linux.md#testing-without-a-screen)) and type Pinyin each time.
