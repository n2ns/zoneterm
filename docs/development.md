# Development

This document covers building, packaging and testing ZoneTerm. For a Mac, also read [macos.md](macos.md#building-and-testing-on-the-mac), and for a Linux desktop [linux.md](linux.md#building). [architecture.md](architecture.md) explains the code.

## Build on Windows

Use [rustup](https://rustup.rs/) with the `x86_64-pc-windows-msvc` host, which installs the Rust version and targets in `rust-toolchain.toml` on first use, [Zig](https://ziglang.org/) on `PATH` (`winget install zig.zig`), Visual Studio C++ Build Tools, and the Windows SDK. The build compiles `server/` for Linux and for Macs with Apple silicon, with Zig for its bundled SQLite and Rust's own linker, and for Windows, and embeds all three in `zoneterm.exe`. The first build requires network access to fetch the dependencies pinned in the lockfile. The build copies `conpty.dll` and `OpenConsole.exe` from `vendor/conpty` next to `zoneterm.exe`. Keep them with the executable. See [the ConPTY notes](../vendor/conpty/N2N.md).

```powershell
cargo build --release --locked
```

[Checks](#checks) describes how to test a change.

A release build also collects the licenses of the Rust packages, the Rust library, musl and the syntax definitions in `licenses` next to the executable.

## Build in WSL

`windows/xwin.sh` cross-compiles the Windows version in WSL, without a copy of the repository on Windows. It passes its arguments to [cargo-xwin](https://github.com/rust-cross/cargo-xwin):

```sh
sh windows/xwin.sh build --release
sh windows/xwin.sh clippy --all-targets -- -D warnings
sh windows/xwin.sh test --no-run
```

The programs are in `target/x86_64-pc-windows-msvc`. Run them, including the tests, from a folder on a Windows drive. Build the installer [on Windows](#windows-installer).

In WSL it needs Zig on `PATH`, `clang-cl`, `lld-link` and `llvm-rc` (`sudo apt install clang lld llvm`), and:

```sh
rustup target add x86_64-pc-windows-msvc
cargo install --locked cargo-xwin
```

The first build downloads the Windows headers and libraries. On Windows, the script needs `fxc.exe` from the Windows SDK, which it runs from WSL to compile GPUI's shaders. `GPUI_FXC_PATH` names another copy. The shaders are kept in `target/xwin-shaders` until GPUI or the script changes.

Use the script instead of `cargo xwin`. Without the shaders, a release build fails, and a debug build succeeds but cannot draw its window.

## Commit hook

Commits and pull requests carry no Claude attribution. `.claude/settings.json` turns it off in Claude Code, and `.githooks/commit-msg` rejects commits whose message, author or committer credits Claude. Git does not enable hooks on clone. To enable this one, copy it into the clone, and again after it changes:

```sh
cp .githooks/commit-msg "$(git rev-parse --git-common-dir)/hooks/"
```

**Do not set `core.hooksPath` to `.githooks`.** Git would then run any hook in the files that are checked out, so checking out the branch of a pull request could run its code. If an earlier setup did this in your clone, undo it with `git config --unset core.hooksPath`.

Claude project threads in the cloud start from a new clone. The setup script of their environment copies the hook to a directory outside the clone:

```sh
if [ -f zoneterm/.githooks/commit-msg ]; then
  mkdir -p /usr/local/share/git-hooks
  cp zoneterm/.githooks/commit-msg /usr/local/share/git-hooks/
  git config --system core.hooksPath /usr/local/share/git-hooks
fi
```

## Packages

### Windows installer

With the build prerequisites above and Inno Setup 6 installed, run
`& .\windows\build-installer.ps1` in PowerShell. The script prints the path to
`target\installer\ZoneTerm-<version>-x64-Setup.exe` under the default Cargo target directory.
Run the installer as the intended user. It installs the app and ConPTY helpers in
`%LOCALAPPDATA%\Programs\ZoneTerm` by default, creates a Start menu shortcut
and, unless deselected, a desktop shortcut, and registers an uninstaller in Windows Settings. WSL and AI clients are installed separately.

### macOS bundle

On a Mac, `sh macos/bundle.sh` builds `target/release/ZoneTerm.app`, and `--debug` builds the debug version. With a custom Cargo target directory, the bundle is created there. It needs macOS 11 or later. It is signed ad hoc and runs only on the Mac that built it.

### Linux AppImage

On x86-64 Linux with the [build prerequisites](linux.md#building) and `curl`, run `sh linux/appimage.sh`. It prints the path to `target/appimage/ZoneTerm-<version>-x86_64.AppImage` under the default Cargo target directory. The first run downloads [appimagetool](https://github.com/AppImage/appimagetool) and the [static runtime](https://github.com/AppImage/type2-runtime) from GitHub to `target/appimage/tools`. The script pins their versions and checksums and stops if a checksum differs. Building needs neither root nor FUSE.

The image contains the program, a desktop entry, icons and licenses, but no libraries. [linux.md](linux.md#appimage) lists what it needs from the system. The desktop entry `linux/zoneterm.desktop` must keep the name of the `app_id` in `src/main.rs`, or desktops cannot match the window to its icon.

A build on a system with a newer glibc can raise the version that the image requires. Print it with:

```sh
objdump -T target/release/zoneterm | grep -v '  w  ' | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -n 1
```

Weak symbols do not count, because the program runs without them.

## Checks

Before pushing a change to `main`, run:

```sh
cargo xtask check
```

It checks only the system it runs on: formatting, Clippy and the tests that need no WSL, window or AI client. On Linux it needs [Node.js](https://nodejs.org/) for the test of the signatures in the client extensions, and Bash and zsh for the [wrapper tests](#wrapper-tests). It runs `rustfmt` on the AI adapters itself, because `cargo fmt` does not find modules that a macro declares. `xtask/src/main.rs` lists the commands. It stops at the first one that fails.

`cargo xtask check --full` also runs the ignored tests of the engine, one at a time, except those that use model quota. On Windows they need a WSL distribution named `Ubuntu_26`, and run from `%TEMP%\zoneterm-test`, so that Windows Firewall asks about them only once. On Linux they need `dbus-run-session`. The [window test](#window-test) is separate, because it needs a desktop.

`rust-toolchain.toml` sets the version of Rust, its components and the targets, which rustup installs on first use. To update Rust, change the version there and run the checks.

### On GitHub

`.github/workflows/check.yml` runs the same checks on every platform after each push to `main` that changes more than documents. On Windows, the slowest to build, `cargo xtask lint` and `cargo xtask test` share them on two machines. A newer push cancels the run of an older one. To check a single platform, open **Actions > Check > Run workflow** on GitHub and choose it, or run:

```sh
gh workflow run check.yml --ref main -f platform=windows
```

The platforms are `linux` (the default, on x86-64 and ARM64), `windows`, `macos` and `all`. GitHub cancels a job that gets no machine within 15 minutes, which happens to macOS when Macs are scarce. `.github/workflows/rerun.yml` then starts the jobs of a push or a tag again, up to seven times. If a runner fails for another reason outside the code, use **Re-run failed jobs** instead of a new run.

## Releases

Pushing a tag that starts with `v` runs `.github/workflows/release.yml`. The version in the tag must be the one in `Cargo.toml`.

1. Set the version in `Cargo.toml` and push it to `main`.
2. Tag that commit `v<version>-rc.1` and push the tag. The workflow checks every platform, builds the Windows installer and the AppImage, and publishes them as a prerelease. If a step fails, it publishes nothing.
3. Try the files of the prerelease.
4. Tag the same commit `v<version>` and push the tag. The workflow publishes the files of its latest release candidate as the release, without building or testing again.

If a candidate fails because of the code, fix it on `main`, run the check of the failed platform there, and tag the next candidate. Leave the old tag. If the final tag finds no candidate on its commit, push one there, and re-run the failed job when the candidate is published. The macOS bundle is not released, because it [runs only on the Mac that built it](macos.md).

## Tests

`cargo test --locked` runs the tests that need no WSL, window or AI client, except those of n2n-server (`-p n2n-server`). The others are ignored by default. The [test skill](../.agents/skills/zoneterm-test/SKILL.md) describes how to select them, where to run the binaries and how to clean up.

**Do not run all ignored tests at once.** `cargo test --locked -- --ignored` also starts real Claude and Codex sessions that send prompts and use model quota. Use `cargo xtask check --full` for those of the engine, and the command below for the window test.

On Windows, the ignored tests need a WSL distribution named `Ubuntu_26`. The window, Claude and Codex tests also need a `~/_projects` directory in it. For the live tests, the clients must already trust it.

### Window test

Run the ordinary window suite with `N2N_TEST_LIVE` unset. On Windows use
`cargo test --release --locked --bin zoneterm wsl_window_switch_and_render -- --ignored --test-threads=1 --nocapture`.
On Linux use the same command. [linux.md](linux.md#testing) lists what it needs there.
On macOS use `cargo run --release --locked --features window-test` from the desktop session.
Each case runs in a fresh process. The parent reports all failures after the last case.
Set `N2N_WINDOW_CASE` to one of `launch`, `dialogs`, `navigation`, `settings`, `drag`, `alerts`, `projects`,
`grid`, `focus`, `clipboard`, `glyphs`, `activity`, `pointer`, `editing` or `exit` to run only that case.
Unset it to restore full coverage. The ordinary suite uses a private text clipboard
and controlled foreground processes. It does not exercise native clipboard integration
or send prompts to AI services. Do not combine `N2N_WINDOW_CASE` with `N2N_TEST_LIVE`.

The window test requires an unlocked desktop and a GPU, or software Vulkan on Linux. It checks terminal isolation, echo, colors, titles, splits, focus, zoom, and exit behavior.

### Live AI tests

Set `N2N_TEST_LIVE` for the window test to use real AI clients. All modes except `file-draft` and `ime` can use model quota.

| Value | What it tests |
| --- | --- |
| `1` | Windows only. Sends one short prompt to Pi and loads only the explicitly specified Pi status extension. The test advances the idle timer to check hibernation, session recovery from history, handoff to a Codex draft, and layout restoration. Codex leaves the draft unsent. |
| `launch-default` | Launching a client as the default terminal type |
| `resume-tab` | Not on macOS. Resuming a client in the same tab |
| `file-draft` | Not on macOS. Inserting a file from Explorer into a real Pi draft without submitting it |
| `four` | One short prompt to each of Codex, Claude, Pi and agy in four panes, independent replies and status, and the times of Ctrl+Tab switching. All four clients must be logged in and trust the test directory. |
| `restart-save`, `restart-load` | Restoring four clients in a second process |
| `codex-save`, `codex-load` | The same with two Codex sessions |
| `opencode-save`, `opencode-load` | The same with two OpenCode sessions |
| `ime` | Windows only. Microsoft Pinyin in two WSL shells and four AI drafts, without submitting prompts |
| `ime-stream` | Windows only. Pinyin drafts while all four clients stream output |

The save and load modes run in two processes and need `N2N_TEST_RESTART_DIR`: a directory directly in the temporary directory whose name starts with `n2n-restart-`. It must not exist before the save run. The live modes use a separate ZoneTerm configuration directory and create real CLI conversations.

For the `ime` modes, use a dedicated, unlocked desktop with Simplified Chinese Microsoft Pinyin active, and leave the mouse and keyboard idle. They move the pointer and send virtual keys to the foreground window, and expect the standard first candidates for the test words.

### Wrapper tests

On Linux and macOS, `cargo test --locked -p n2n-server` also compares the launch rules for Windows terminals (`server/src/client.rs`) with the client wrappers for Bash and zsh, which must both be installed. If only one side changes, it fails and names the client and the arguments. Neither side runs in a Windows terminal there.

`cargo run --release --locked -p n2n-server usage-backtest` tests the prediction of task costs on the session records of this computer, always with the same result for the same records. It predicts each task from the ones that had ended before it and compares three models by their quantile loss, with 95% intervals.

Run `python3 tests/foreground.py` in WSL to check the working directory and argument handling of the launch script with an isolated shell.

After changing a client wrapper, run `python3 tests/agy.py` and `python3 tests/claude.py` in WSL. They run the wrappers in Bash and zsh, which must both be installed, and use the n2n-server that ZoneTerm installed in the distribution, or the one named in `N2N_TEST_HELPER`.
