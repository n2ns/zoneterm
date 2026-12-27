# macOS

ZoneTerm runs on macOS 11 or later with local shells and SSH hosts. Testing covers Apple silicon Macs with M1 Pro and M4 chips. This document lists what differs from Windows, the known limits and how to build and test on a Mac. [TODO.md](../TODO.md#macos) tracks the open work.

## What works

- Local shells, SSH hosts, folder browsing, previews and dropped files.
- Codex and Claude Code with status, session ID and restore. The other clients depend on the login shell, see [ai-clients.md](ai-clients.md#support-by-location).
- The system menu bar, Cmd shortcuts, native full screen, the system language and fonts, and alerts in Notification Center.
- An ad hoc signed `ZoneTerm.app`, built by `macos/bundle.sh`.
- The window test, on both systems.

## Differences from Windows

- **Menus.** Windows draws its menus and caption buttons in the title bar. macOS puts the menus in the system menu bar and leaves room for the window buttons. Menu items show their shortcuts through key bindings in a context no element has, so the workspace key handler still receives every key. AppKit's own Enter Full Screen item is turned off, and so is its accent menu for held letter keys, which repeat in a terminal. Quit in the Dock menu and logging out end the application without running a menu command, so ZoneTerm adds `applicationShouldTerminate:` to GPUI's delegate and asks before it ends a working AI client.
- **Notifications.** `UNUserNotificationCenter` needs an app bundle: an unbundled binary stops with `bundleProxyForCurrentProcess is nil` (tested), and GPUI posts nothing outside one. Notification Center accepts the ad hoc signed bundle from `target`, but rejects one under `/tmp` (tested). macOS silences banners and the first permission request while the screen is shared, as it is over VNC. Allow ZoneTerm in System Settings → Notifications to see the alerts in Notification Center there (tested).
- **Full screen.** The title bar and sidebar stay, because the system slides its menu bar over the top edge.
- **Text.** GPUI draws text on macOS only with the `font-kit` feature of `gpui_platform`, which `Cargo.toml` enables.
- **System tools.** macOS ships Bash 3.2. ZoneTerm uses Perl only to install AI clients (`engine/src/cli/install.sh`), for the lock and through `shasum`, and no Python.
- **Environment.** An app started from the Dock has no `TERM` and no `LANG`. Local shells get `TERM=xterm-256color` and `COLORTERM=truecolor` (tested). Without `LANG`, `LC_ALL` and `LC_CTYPE` in the environment of ZoneTerm, they also get `LANG=C.UTF-8`, or `en_US.UTF-8` on systems that lack it (`engine/src/platform/macos/locale.rs`). `/etc/zprofile` sets the same value for zsh, but the system Bash would otherwise use US-ASCII and break non-ASCII input (tested).

## Known limits

- **Process cleanup.** Closing a terminal sends SIGHUP to its shell, which passes it to its jobs. One second later the PTY closes, which ends a shell that missed the signal. On macOS 26.7.3 this reaps the shell, its foreground program and a background job (tested). A process started with `nohup` or `setsid` survives. Unlike a job object, nothing reaps it.
- **Shared settings.** Open windows see the changes of others through a kqueue watch on the configuration directory (`engine/src/platform/macos/watch.rs`). They notice replaced files, as ZoneTerm and most editors write them, but not a file that is written in place. If the directory is removed or renamed, they see changes only after a restart.
- **Hibernation.** The checks for it are covered by automated tests. It is not tested in the running app with a real client.
- **Option as Meta.** `src/keys.rs` sends Escape and the key for Option with a letter, so Option+B moves back a word. This is not tested in the running app.
- **Distribution.** The bundle runs only on the Mac that built it. Distribution needs a Developer ID signature and notarization.

## Building and testing on the Mac

Install:

- Xcode with its Metal Toolchain (`xcodebuild -downloadComponent MetalToolchain`), which compiles GPUI's shaders.
- Stable Rust from [rustup](https://rustup.rs/), with the target `x86_64-unknown-linux-musl`, and `aarch64-apple-darwin` on an Intel Mac.
- [Zig](https://ziglang.org/) on `PATH`. The build compiles n2n-server for Linux with it, as on Windows.

```sh
rustup target add x86_64-unknown-linux-musl aarch64-apple-darwin
git clone https://github.com/n2ns/zoneterm.git
cd zoneterm
sh macos/bundle.sh
```

`macos/bundle.sh` builds `ZoneTerm.app` and signs it ad hoc. Add `--debug` for a debug build. To check a change, run:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked -p zoneterm-engine --lib -- --include-ignored --test-threads=1 --skip claude_test --skip codex_test
sh .agents/skills/zoneterm-macos-test/scripts/window.sh
sh macos/bundle.sh --debug
```

Start the bundle with `open "target/debug/ZoneTerm.app"`. The first notification asks for permission. The window test needs an unlocked screen. The [macOS test skill](../.agents/skills/zoneterm-macos-test/SKILL.md) explains how to run one case and check the desktop session over SSH.

### How the tests differ from Windows

- **Window test.** macOS creates windows only on the main thread, where libtest never runs a test. The window test is therefore a binary built with the `window-test` feature, whose `main` runs the test instead of the application. It fails if the window closes before the last step. Start it in the logged-in desktop session.
- **Simulated input.** The window test simulates notification clicks through the Windows tray on Windows and through the Notification Center click handler on macOS. It closes the window with `WM_CLOSE` on Windows and `performClose:` on macOS. Where macOS uses the system menu bar, it calls the menu command instead of clicking a menu in the window.
- **Session and live tests.** They start `host::TEST_HOST`: `Ubuntu_26` on Windows and the local host on macOS. Run the live Claude tests in the logged-in desktop session, because Claude keeps its login in the keychain, which is locked over SSH.
- **Process cleanup.** The tests count job object processes on Windows. On macOS, `closing_busy_tab_reaps_its_shell_and_its_jobs` checks the shell, its foreground program and a background job with `kill -0`.
- **Windows only.** `engine/src/session/exit_test.rs`, the `ime` modes and the tests for WSL paths and commands.
