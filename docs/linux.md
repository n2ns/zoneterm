# Linux desktop

ZoneTerm runs on x86-64 and ARM64 Linux desktops under Wayland and X11, with local shells and SSH hosts. This document lists what differs from the other systems, the known limits and how to build and test. [TODO.md](../TODO.md#linux-desktop) tracks the open work.

The port is new. It was tested on Ubuntu 24.04 in a virtual machine, with software rendering, in [desktops without a screen](#testing-without-a-screen): GNOME Shell 46, KWin 5.27 and Xfce's window manager. No test ran on a physical GPU or in a full desktop session yet. On ARM64, only the build and the tests without a window have run.

## Differences

- **Local shells.** They work as on macOS: `engine/src/host/local.rs` runs `/usr/bin/env` in the directory, and Alacritty creates a Unix PTY. The n2n-server is the one that WSL uses, so `/proc` is available.
- **Title bar.** ZoneTerm draws its menus and window buttons, moves the window from the title bar and resizes it from the borders (`src/ui/window_controls.rs`), because GPUI ignores window control areas on Linux. If the window manager keeps its own title bar, ZoneTerm leaves out its buttons. That happens on X11 without a compositor or without `_GTK_FRAME_EXTENTS`.
- **Clipboard.** Only the connection of the window can read it, so terminals that ask for the clipboard with OSC 52 get it through the GPUI thread (`engine/src/platform/linux/clipboard.rs`). On Wayland the window must have the focus.
- **Notifications.** GPUI posts them over D-Bus. They need a notification server.
- **Keeping the computer awake.** ZoneTerm asks the desktop over D-Bus, through `org.gnome.SessionManager` or else `org.freedesktop.PowerManagement`, and takes an `idle` lock from logind only when neither accepts the request (`engine/src/platform/linux/awake.rs`), because KDE keeps the display on during such a lock. A desktop that accepts the request does not hold off an `IdleAction` that you configured in logind yourself. Without such a desktop, only the `IdleAction` of logind is held off, not an idle tool such as swayidle that suspends by itself. GNOME can also ask for confirmation or refuse when you suspend the computer yourself. Only stand-ins for the desktop services have been tested.
- **Input methods.** GPUI talks to Fcitx and IBus through XIM on X11 and through the compositor on Wayland. Fcitx does not report a composition through XIM by default, so ZoneTerm sends the caret position whenever it changes (`src/workspace/paint.rs`). GPUI carries [a patch](../vendor/gpui_platform_linux/N2N.md) that keeps the connection to Fcitx.
- **Language.** ZoneTerm follows `LANGUAGE`, `LC_ALL`, `LC_MESSAGES` and `LANG` as gettext does. Local shells get `LANG=C.UTF-8` if ZoneTerm itself has no locale.
- **Fonts.** The defaults are the first installed ones of a list for GNOME, KDE and Ubuntu (`src/settings/fonts.rs`). Chinese text needs a CJK font such as Noto Sans CJK.

## Limits

- **Graphics.** GPUI draws with Vulkan or OpenGL. Without a GPU driver it needs a software one such as Mesa's lavapipe.
- **Notification clicks in GNOME.** On Wayland, a click raises the window only if the application menu has an entry for ZoneTerm (`zoneterm.desktop`, see [AppImage](#appimage)). Without one, GNOME sends no activation token. The click then opens the terminal, but GNOME only says that ZoneTerm is ready.
- **Fractional scaling in Plasma 5.** GPUI draws with the next whole scale factor, and KWin scales the picture down.
- **Process cleanup.** Closing a terminal sends SIGHUP to its shell. Bash and zsh pass it to their background jobs. dash, the `/bin/sh` of Debian and Ubuntu, does not, so its background jobs survive (tested). So does a process started with `nohup` or `setsid`.
- **Shared settings.** Open windows see the changes of others through inotify (`engine/src/platform/linux/watch.rs`). If the configuration directory is removed or renamed, or the system has no inotify instance or watch left, they see them only after a restart.
- **SSH.** Reading the SSH configuration needs the OpenSSH client on `PATH`.

## Building

Use the stable Rust `x86_64-unknown-linux-gnu` toolchain, the `x86_64-unknown-linux-musl` and `aarch64-apple-darwin` targets, [Zig](https://ziglang.org/) on `PATH` and a C compiler. The two targets and Zig build n2n-server, as [on Windows](development.md#build-on-windows). On ARM64, use the `aarch64-unknown-linux-gnu` toolchain and add the target `aarch64-unknown-linux-musl`. On Ubuntu:

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libfreetype-dev libxkbcommon-dev libxkbcommon-x11-dev
rustup target add x86_64-unknown-linux-musl aarch64-apple-darwin
cargo build --release --locked
```

Run `target/release/zoneterm`, or [build an AppImage](development.md#linux-appimage) on x86-64.

## AppImage

Make `ZoneTerm-<version>-x86_64.AppImage` executable and run it. It needs no installation, root or libfuse2, but these from the system:

- **glibc 2.35 or later**, as in Ubuntu 22.04, Debian 12 and Fedora 36.
- **libxcb, libxkbcommon and libxkbcommon-x11.** ZoneTerm does not start without them, on Wayland either. GNOME, KDE, Cinnamon, MATE, LXQt and i3 bring all three. Xfce, Sway and Weston may lack the last one, `libxkbcommon-x11-0` on Debian and Ubuntu. The image contains none of them, because the two xkbcommon libraries must have the same version, and those of the build system would require a newer glibc.
- **Fonts and a graphics driver**, with the Vulkan loader or EGL. On Wayland also libwayland-client and libwayland-cursor.
- **FUSE with `fusermount3` or `fusermount`.** Without them, as in a container, start the image with `--appimage-extract-and-run`. That leaves about 70 MB in the temporary directory, which the next start uses again.

The image does not add itself to the application menu. For an entry, and for the icon on Wayland, extract `usr/share/applications/zoneterm.desktop` and `usr/share/icons` with `--appimage-extract`, copy them to `~/.local/share`, and put the image or a link to it on `PATH` as `zoneterm`.

Shells in ZoneTerm do not inherit the variables of the AppImage runtime (`linux/AppRun`) or its open files (`engine/src/platform/linux/descriptors.rs`), so the image can be unmounted once ZoneTerm exits.

## Testing

The test commands are in [development.md](development.md#tests). `USER` and `SHELL` must be set, as in any login session, and the tests of `known_hosts` need `ssh-keygen`.

The test of the requests that keep the computer awake serves stand-ins for the desktop services, so run it on a bus of its own:

```sh
dbus-run-session -- cargo test --locked -p zoneterm-engine --lib awake -- --ignored
```

All cases of the [window test](development.md#window-test) pass in GNOME, in KDE and on X11 under xfwm4 with Mesa's lavapipe, in GNOME also at a scale factor of 1.5 and in KDE with two monitors. In KDE they also pass at 1.5. Under Weston the `navigation` case fails: after full screen, Weston leaves the size to the window, and GPUI keeps the large one. The test needs:

- A display of at least 1920x1200 and a window manager that supports full screen. On X11, set `GPUI_X11_SCALE_FACTOR` to test another scale factor on a larger display.
- `~/_projects` with at least one directory in it.
- The fonts DejaVu Sans, DejaVu Sans Mono and one with Chinese characters.

GPUI does not implement `render_to_image` on Linux. The test therefore wraps the GPUI platform (`src/workspace/window_test/offscreen.rs`). The windows are real for size, focus, full screen and shortcuts, but their scenes go to GPUI's headless renderer, whose pixels the test reads. The window stays blank on the screen, so the test does not check that a frame reaches the display. It also does not send the close request of a window manager.

### Testing without a screen

`linux/desktop.sh` runs a command in GNOME, KDE or xfwm4 on a virtual display, with settings of its own, and ends the desktop with the command. It renders in software and needs no login session, so it works in a container and over SSH:

```sh
bash linux/desktop.sh gnome cargo test --locked --bin zoneterm wsl_window_switch_and_render -- --ignored --test-threads=1 --nocapture
INPUT_METHOD=1 bash linux/desktop.sh kde target/debug/zoneterm
```

The head of the script lists its options. To press keys and take pictures, use `xdotool` and `import` with `DISPLAY=$HOST_DISPLAY`, also for Wayland. On Ubuntu 24.04 it needs:

```sh
sudo apt install --no-install-recommends mesa-vulkan-drivers xvfb xdotool imagemagick dbus-daemon \
    gnome-shell gjs dconf-gsettings-backend ibus ibus-libpinyin \
    kwin-wayland kwin-wayland-backend-x11 xfwm4 dunst fcitx5 fcitx5-pinyin \
    fonts-dejavu-core fonts-noto-cjk
```

In a container that lacks `CAP_SYS_RESOURCE`, KWin starts only after `sudo setcap -r /usr/bin/kwin_wayland`. GNOME Shell shows notifications itself. On X11, start `dunst` in the command. The KDE desktop has no Plasma shell, so it shows none.
