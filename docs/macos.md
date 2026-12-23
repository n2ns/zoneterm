# macOS support plan

Status: phases 0 to 5 done. N2N builds on Windows, where shells run in WSL or on Windows itself, and on macOS, where the terminal engine runs local shells. On macOS, Claude and Codex report status and session IDs and restore by ID. The macOS app uses the system menu bar, Cmd shortcuts, the system language and fonts, and native full screen. `macos/bundle.sh` builds an ad hoc signed `N2N Terminal.app`, which posts AI alerts to Notification Center. The window test runs on both systems. This document lists what ties the code to Windows, the target structure and the order of the work. Phases 0 and 1 run on Windows. Every later phase needs a Mac; development and testing use an Apple Silicon (M1 Pro) machine, so the macOS target is `aarch64-apple-darwin`.

## Current platform ties

### Process and PTY

- `src/session.rs` starts each shell through `host::shell`, which on Windows runs `wsl.exe --distribution <distro> --cd <dir> --exec`. For the host `windows:local`, `src/host/windows.rs` starts PowerShell or the Command Prompt, whose prompts report the folder with OSC 9;9. Alacritty creates the ConPTY. On macOS, `src/host/local.rs` runs `/usr/bin/env` in the directory and Alacritty creates a Unix PTY.
- `src/platform/windows/job.rs` places each shell in a Windows job object, so closing a terminal reaps only its own processes.
- `vendor/conpty` bundles `conpty.dll` and `OpenConsole.exe`. `build.rs` copies them next to the executable and handles only x86_64 Windows.
- The Alacritty patch makes several Windows-only changes, recorded in `vendor/alacritty_terminal/N2N.md`. These changes cover ConPTY handle ownership, IOCP draining and the 250 ms exit drain. Its grid, history, find and wide-character changes are platform independent. The VTE patch is platform independent.

### WSL as the shell host

- The host name (`HostContext::name`, the WSL distribution on Windows) identifies the host throughout the workspace. It keys `settings::recent_dirs`, `settings::pinned_dirs`, `History::load` and `Snapshot::load` (`src/workspace/startup.rs`).
- `src/host.rs` exposes and `src/host/wsl.rs` implements the following:
  - finding the default distribution;
  - choosing the start directory;
  - building interactive and background commands;
  - limiting the command line length.
- `src/dirs.rs` lists folders with `host::list_directory`. `src/host/windows.rs` lists and reads Windows folders directly. In WSL it runs GNU `find -printf`. On macOS, whose BSD `find` has no `-printf`, n2n-server's `list-directory` helper command prints the same records (tested). On macOS N2N installs n2n-server in `~/.n2n-server` as it does in WSL.
- `src/workspace/preview_content.rs` reads a previewed file with `host::read_file`. In WSL, n2n-server (`server/`, installed in `~/.n2n-server`) pins the file with `O_PATH` and reads it through `/proc/self/fd`. On macOS the file is on this machine, so N2N reads it directly: it checks that the path is a regular file, opens it without blocking and checks the opened file again (tested).
- `src/cli.rs` finds AI launchers with a login-shell probe. `host::time_limit` bounds it with `/usr/bin/timeout` inside WSL. macOS has no `timeout`, so n2n-server's `time-limit` helper command (`server/src/tools.rs`) does the same: it runs the command in a new process group and kills the group at the deadline.
- `host::check_session` sends the check to n2n-server, which verifies resume records with `server/src/session.rs`, in WSL and on macOS alike (tested). On macOS a check with a launcher in a local shell fails without asking the server (tested). A check that gets no reply within 6 seconds fails, and the next one starts another server (tested). Launch shells run the same binary for its helper commands, such as the OpenCode config overlay, through `host::helper_path`, which names the installed copy, so a moved N2N leaves them working (tested).
- `src/ui/drop_files/paths.rs` converts dropped Windows paths with `wslpath` and accepts only `\\wsl$` and `\\wsl.localhost` paths for the current distribution. On macOS it inserts the local paths unchanged (tested).
- `src/tabs.rs` treats a title ending in `wsl.exe` as a default title, not a session title.

### SSH hosts

- `src/host/ssh.rs` connects with russh on both systems. `src/platform/*/paths.rs` names the `ssh` program that reads the configuration and the agent: the `openssh-ssh-agent` pipe on Windows, or `SSH_AUTH_SOCK` on macOS.
- `src/host/ssh/process.rs` runs n2n-server on the SSH host through `src/host/server.rs`. The first request asks the host for its system with `uname -sm`, and N2N sends the build for it. Both systems embed the x86-64 Linux build and one for Macs: the Windows build the one for Apple silicon, the macOS build the one for its own architecture. From a Mac, browsing, previews, client detection and restoring Claude and Codex work on a Linux host (tested). From Windows, browsing, client detection and restoring Claude work on a Mac with Apple silicon (tested).
- `build.rs` links the Mac build on Windows with Rust's own lld. Zig supplies `libSystem.tbd`, the only part of the macOS SDK it needs.
- `src/workspace/hosts.rs` keeps the state of each host in a window. `src/root.rs` names a folder together with its host.

### Desktop integration

| File | Windows dependency |
| --- | --- |
| `src/notifications.rs`, `src/desktop/*/notifications.rs` | Tray balloon notifications and their click callback (`NIN_BALLOONUSERCLICK`). macOS posts through GPUI to Notification Center, and each tag names the run, the window and the session to open |
| `src/placement.rs`, `src/desktop/windows/placement.rs`, `src/main.rs` | Restore bounds and monitor placement through the native window handle |
| `src/workspace/input.rs`, `src/desktop/windows/ime.rs` | IME composition cancel, which `src/desktop/macos.rs` does on macOS, and the Ctrl+Tab modifier hook |
| `src/platform/windows/clipboard.rs`, `src/platform/macos/clipboard.rs` | `CF_UNICODETEXT` read for OSC 52, or the general `NSPasteboard` on macOS |
| `src/workspace/hibernate.rs`, `src/platform/windows/memory.rs` | `HeapOptimizeResources` after startup |
| `src/i18n.rs`, `src/platform/*/locale.rs` | `GetUserDefaultUILanguage`, or the first preferred language on macOS |
| `src/settings.rs`, `src/platform/*/paths.rs` | Configuration under `%APPDATA%\N2N Terminal`, or `~/Library/Application Support/N2N Terminal` on macOS |
| `src/workspace/sync.rs`, `src/platform/windows/watch.rs` | Shared settings sync between instances through directory change notifications. It is already compiled only on Windows |
| `src/settings/fonts.rs` | Windows uses Consolas for terminals, Cascadia Mono for previews, Segoe UI and Microsoft YaHei UI. macOS uses SF Mono Terminal (falling back to SF Mono, then Menlo), Menlo for previews, the system UI font and PingFang SC. Without the `font-kit` feature of `gpui_platform`, which `Cargo.toml` enables on macOS, GPUI draws no text there |
| `src/shortcuts.rs` | Default bindings use Ctrl. On macOS they use Cmd and leave Ctrl to the shell. Cmd+Q, Cmd+H and Cmd+M stay with the application menu |
| `src/ui/titlebar.rs`, `src/ui/app_menu.rs`, `src/desktop/macos.rs` | Windows draws its menus and caption buttons in the title bar. macOS puts the menus in the system menu bar and leaves room for the window buttons. Menu items show their shortcuts through key bindings in a context no element has, so the workspace key handler still receives every key. AppKit's own Enter Full Screen item is turned off, and so is its accent menu for held letter keys, which repeat in a terminal. Quit in the Dock menu and logging out end the application without running a menu command, so N2N adds `applicationShouldTerminate:` to GPUI's delegate and asks before it ends a working AI client |
| `src/workspace/chrome.rs` | Full screen on Windows hides the title bar and sidebar until the pointer reaches an edge. On macOS they stay, because the system slides its menu bar over the top edge |
| `app.rc`, `assets/n2n-terminal.ico` | Windows icon, version and resources. On macOS, `macos/bundle.sh` builds the `.app` from `macos/Info.plist` and `assets/n2n-terminal.icns` |

### Shell integration

- `src/foreground.sh` defines the client wrappers for Bash and zsh. Bash imports them as `BASH_FUNC_…` variables. zsh starts with a per-terminal `ZDOTDIR` whose `.zshenv` (`src/integration/zshenv.zsh`) defines them, restores the user's `ZDOTDIR` and then reads the user's own `.zshenv`, so zsh goes on to read the user's `.zprofile`, `.zshrc` and `.zlogin`. A restore runs only a wrapper that `functions_source` places in that file. A system `/etc/zshenv` that sets `ZDOTDIR` itself runs before that file and bypasses it, so such a shell gets no wrappers. Only adapters with `LaunchSpec::zsh` have a zsh wrapper: Claude and Codex. The Pi, Antigravity and OpenCode wrappers still use Bash-only syntax.
- `src/foreground.sh` starts the foreground monitor (`server/src/monitor.rs`), and client hooks run the event adapter (`server/src/event.rs`), both through `host::helper_path`: the installed n2n-server, in WSL and on macOS. For SSH hosts, `host::ssh_helper_path` names the build for that host. They read process details through `server/src/proc.rs`, which reads `/proc` on Linux and calls `proc_info` and `sysctl` on macOS.
- Codex threads are bound by the device and inode of the thread writer lock file. Linux matches the flock write leases in `/proc/locks`. macOS has no list of flock owners and matches the files the foreground Codex has open, which is weaker. Codex's own OSC 7577 report is not enough on macOS, because Codex sends it only after the first saved turn and never in the default auto-approve (YOLO) mode.
- `server/src/process.rs` (in n2n-server) and `src/ai/foreground.ts` still read `/proc`. In local shells on macOS, the hibernation check fails closed before reaching n2n-server, so idle AI tabs are not hibernated. Without `/proc`, OpenCode sends no reports, and those of Pi are not signed.
- The same helper signs the reports with SHA-256 and merges the Antigravity settings (`server/src/agy.rs`).

### Tests

- The window test dispatches keys, the mouse and file drops inside the process through GPUI, on both systems. macOS creates windows only on the main thread, where libtest never runs a test, so the Mac runs it as a binary built with the `window-test` feature: `cargo run --locked --features window-test`. Its `main` runs the window test instead of the application, and test-only hooks build under `any(test, feature = "window-test")`. The run fails if the window closes before the last step. Start it in the logged-in desktop session. `src/workspace/window_test/ime.rs` and `ime_stream.rs` call Win32 directly and run only on Windows.
- The session and live tests start `host::TEST_HOST`: `Ubuntu_26` on Windows and the local host on macOS. `src/session/claude_test.rs` and `src/session/codex_test.rs` drive the real CLIs in `~/_projects`, which both clients must already trust. Each status test sends one short prompt. On macOS, run them in the logged-in desktop session, because Claude keeps its login in the keychain, which is locked over SSH. `joined_resume_guard_in_wsl_bash` and `lists_wsl_root` run only on Windows.
- Process cleanup tests count job object processes on Windows. On macOS, `closing_busy_tab_reaps_its_shell_and_its_jobs` checks the shell, its foreground program and a background job with `kill -0`.
- The window test simulates notification clicks through the Windows tray on Windows and through the Notification Center click handler on macOS. It closes the window with `WM_CLOSE` on Windows and `performClose:` on macOS. Where macOS uses the system menu bar, it calls the menu command instead of clicking a menu in the window.

## Target structure

```
src/
  host.rs        where shells run: launch command, default host, start directory,
                 background query, path conversion, folder listing
  host/
    wsl.rs       Windows: WSL commands, later also wslpath and \\wsl$ handling
    windows.rs   Windows: PowerShell and the Command Prompt, Windows folders and drives
    local.rs     macOS: local commands through /usr/bin/env in the requested directory
    server.rs    both: n2n-server install, requests and helper path
    ssh.rs       both: terminals and commands on SSH servers
  platform.rs    engine crate: operating system services without GPUI
  platform/
    windows/     job, clipboard, locale, memory, file watch
    macos/       config dir, pasteboard, locale, later file watch
  desktop.rs     application crate: services bound to the GPUI window
  desktop/
    windows/     notifications, placement, IME
    macos/       menu bar defaults, later notifications
  integration/   scripts injected into the shell
    zshenv.zsh      defines the client wrappers in zsh
```

Rules:

1. Select each implementation at compile time with `#[cfg(target_os = …)]` and identical function signatures. One binary serves one system, so trait objects add nothing.
2. Code outside `host/` names the shell host `host`, not `distro`. On Windows its value is the distribution name, so saved settings, history and layouts keep their keys.
3. The engine (the library crate rooted at `src/lib.rs`) stays independent of GPUI and reaches the system only through `host` and `platform`. The application reaches window-bound services through `desktop`.
4. The GPUI views stay shared. Platform differences there are limited to default fonts, default shortcuts (Cmd on macOS, Option as Meta) and title bar style.
5. Only `platform/windows/`, `desktop/windows/`, `host/` and the Windows window-test harness use `windows-sys`, and only `host/wsl.rs` calls `wsl.exe`. `host/server.rs` runs n2n-server through the host command on both systems. The library and the application share one `src` directory, so window-bound code cannot also be called `platform`.

## Open problems on macOS

These have not been tested on a Mac unless stated.

- **System tools.** macOS ships Bash 3.2. N2N uses its Perl only to install AI clients, for the lock and through `shasum`, and no Python.
- **Locale.** An app started from Finder or the Dock has no `LANG`. N2N does not set one. A zsh login shell still gets `LANG=C.UTF-8` from the system `/etc/zprofile`, so Chinese input works in the default shell (tested). The system Bash 3.2 sets no locale, so a user whose login shell is Bash gets US-ASCII and broken non-ASCII input (tested). The session tests start `/bin/sh` without a profile and set `LANG` themselves.
- **PTY exit handling.** The Windows-only parts of the Alacritty patch do not apply. The exit, ordering and handle tests in `src/session/exit_test.rs` need a Unix counterpart.
- **Process cleanup.** Alacritty starts each shell in a new session and sends it SIGHUP when the terminal closes. The shell passes the hangup to its jobs. On macOS 26.7.3 this reaps the shell, its foreground program and a background job (tested). A process started with `nohup` or `setsid` survives. Unlike a job object, nothing reaps it.
- **CLI installation.** `src/cli/install.sh` uses Perl and `shasum` on macOS, which has no `flock` and in older versions no `sha256sum`. The installer test runs there with stand-ins for the downloads (tested). No real client has been installed that way.
- **Shared settings sync.** Windows wakes other windows of the same profile through directory change notifications. macOS has no watcher yet, so the sync and its writer methods are compiled only on Windows and in tests.
- **Notifications.** `UNUserNotificationCenter` needs an app bundle: an unbundled binary stops with `bundleProxyForCurrentProcess is nil` (tested), and GPUI posts nothing outside one. Notification Center accepts the ad hoc signed bundle from `target`, but rejects one under `/tmp` (tested). macOS silences banners and the first permission request while the screen is shared, as it is over VNC. Allow N2N Terminal in System Settings → Notifications to see the alerts in Notification Center there (tested).
- **Option as Meta.** `src/keys.rs` sends Escape and the key for Option with a letter, so Option+B moves back a word. This is not tested in the running app, because the Mac's VNC server sends Alt as Cmd.
- **Terminal type.** An app started from the Dock has no `TERM`. Local shells get `TERM=xterm-256color` and `COLORTERM=truecolor` (tested).
- **Packaging.** The bundle is signed ad hoc and runs on the Mac that built it. Distribution needs a Developer ID signature and notarization.

## Phases

| Phase | Work | Verification |
| --- | --- | --- |
| 0 (done) | Rename `distro` to the host name and move `src/wsl.rs` to `src/host/wsl.rs`. No change in behavior | On Windows: `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test --locked`, the window test and the live session suite |
| 1 (done) | Move every `windows-sys` use into `platform/windows/` and `desktop/windows/` | Same checks; `windows_sys` and `wsl.exe` appear only in the allowed modules |
| 2 (done) | Build on macOS: `host/local.rs`, process group cleanup, macOS config dir | `cargo build` on a Mac; session tests pass against the local shell |
| 3 (done) | Shell integration: `proc_darwin` and zsh wrappers, Claude first, then Codex | Real Claude and Codex runs on a Mac: hooks load, status, session ID and restore |
| 4 (done) | Desktop integration: menu bar, clipboard and OSC 52, IME, placement, full screen, language, fonts and shortcuts | Each checked in the running app on a Mac |
| 5 (done) | macOS window test, packaging, and notifications with their click | Window test passes on a Mac (tested); a signed `.app` launches and its notification click opens the terminal (tested) |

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
