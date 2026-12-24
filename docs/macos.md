# macOS

N2N runs on macOS 11 or later with local shells and SSH hosts. Development and testing use a Mac with Apple silicon (M1 Pro). This document lists what differs from Windows, the known limits and how to build and test on a Mac. [TODO.md](../TODO.md#macos) tracks the open work.

## What works

- Local shells, SSH hosts, folder browsing, previews and dropped files.
- Codex and Claude Code with status, session ID and restore. The other clients depend on the login shell, see [ai-clients.md](ai-clients.md#support-by-location).
- The system menu bar, Cmd shortcuts, native full screen, the system language and fonts, and alerts in Notification Center.
- An ad hoc signed `N2N Terminal.app`, built by `macos/bundle.sh`.
- The window test, on both systems.

## Differences from Windows

- **Menus.** Windows draws its menus and caption buttons in the title bar. macOS puts the menus in the system menu bar and leaves room for the window buttons. Menu items show their shortcuts through key bindings in a context no element has, so the workspace key handler still receives every key. AppKit's own Enter Full Screen item is turned off, and so is its accent menu for held letter keys, which repeat in a terminal. Quit in the Dock menu and logging out end the application without running a menu command, so N2N adds `applicationShouldTerminate:` to GPUI's delegate and asks before it ends a working AI client.
- **Notifications.** `UNUserNotificationCenter` needs an app bundle: an unbundled binary stops with `bundleProxyForCurrentProcess is nil` (tested), and GPUI posts nothing outside one. Notification Center accepts the ad hoc signed bundle from `target`, but rejects one under `/tmp` (tested). macOS silences banners and the first permission request while the screen is shared, as it is over VNC. Allow N2N Terminal in System Settings → Notifications to see the alerts in Notification Center there (tested).
- **Full screen.** The title bar and sidebar stay, because the system slides its menu bar over the top edge.
- **Text.** GPUI draws text on macOS only with the `font-kit` feature of `gpui_platform`, which `Cargo.toml` enables.
- **System tools.** macOS ships Bash 3.2. N2N uses Perl only to install AI clients (`src/cli/install.sh`), for the lock and through `shasum`, and no Python.
- **Terminal type.** An app started from the Dock has no `TERM`. Local shells get `TERM=xterm-256color` and `COLORTERM=truecolor` (tested).

## Known limits

- **Locale.** An app started from Finder or the Dock has no `LANG`. N2N does not set one. A zsh login shell still gets `LANG=C.UTF-8` from the system `/etc/zprofile`, so Chinese input works in the default shell (tested). The system Bash 3.2 sets no locale, so a user whose login shell is Bash gets US-ASCII and broken non-ASCII input (tested). The session tests start `/bin/sh` without a profile and set `LANG` themselves.
- **Process cleanup.** Closing a terminal sends SIGHUP to its shell, which passes it to its jobs. One second later the PTY closes, which ends a shell that missed the signal. On macOS 26.7.3 this reaps the shell, its foreground program and a background job (tested). A process started with `nohup` or `setsid` survives. Unlike a job object, nothing reaps it.
- **Shared settings.** Changes in one window reach other open windows only after they restart.
- **Hibernation.** AI tabs are not hibernated, on the local Mac or on a Mac reached over SSH.
- **Option as Meta.** `src/keys.rs` sends Escape and the key for Option with a letter, so Option+B moves back a word. This is not tested in the running app, because the Mac's VNC server sends Alt as Cmd.
- **Distribution.** The bundle runs only on the Mac that built it. Distribution needs a Developer ID signature and notarization.

## Building and testing on the Mac

The Mac keeps a clone at `~/_projects/n2n-terminal`. Rust is installed with rustup in `~/.cargo`, at the same version as Windows, without changing the shell startup files, so commands add `~/.cargo/bin` to `PATH` themselves. GPUI compiles Metal shaders and needs Xcode's Metal Toolchain (`xcodebuild -downloadComponent MetalToolchain`). The build also compiles n2n-server for Linux, as on Windows, and needs `rustup target add x86_64-unknown-linux-musl` and [Zig](https://ziglang.org/) on `PATH`.

Bring the clone to the Windows checkout's commit with a `git bundle`, then copy the changed and untracked files over SSH. The clone sets `core.fileMode false`, because files copied from Windows appear executable.

```sh
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --lib -- --include-ignored --test-threads=1 --skip claude_test --skip codex_test
sudo -n launchctl asuser $(id -u) sudo -n -u "$USER" zsh -c 'cd ~/_projects/n2n-terminal && PATH=$HOME/.cargo/bin:$HOME/.local/bin:$PATH cargo run --locked --features window-test'
sh macos/bundle.sh --debug
```

Start the bundle with `open "target/debug/N2N Terminal.app"`. The first notification asks for permission. The window test needs an unlocked screen, because GPUI does not draw windows behind the lock screen (tested).

### How the tests differ from Windows

- **Window test.** macOS creates windows only on the main thread, where libtest never runs a test. The window test is therefore a binary built with the `window-test` feature, whose `main` runs the test instead of the application. It fails if the window closes before the last step. Start it in the logged-in desktop session.
- **Simulated input.** The window test simulates notification clicks through the Windows tray on Windows and through the Notification Center click handler on macOS. It closes the window with `WM_CLOSE` on Windows and `performClose:` on macOS. Where macOS uses the system menu bar, it calls the menu command instead of clicking a menu in the window.
- **Session and live tests.** They start `host::TEST_HOST`: `Ubuntu_26` on Windows and the local host on macOS. Run the live Claude tests in the logged-in desktop session, because Claude keeps its login in the keychain, which is locked over SSH.
- **Process cleanup.** The tests count job object processes on Windows. On macOS, `closing_busy_tab_reaps_its_shell_and_its_jobs` checks the shell, its foreground program and a background job with `kill -0`.
- **Windows only.** `src/session/exit_test.rs`, the `ime` modes and the tests for WSL paths and commands.
