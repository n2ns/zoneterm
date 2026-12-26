# TODO

This file lists all open work and known problems. The other documents describe current behavior and its limits. Remove an item when it is done and update the documents that mention the limit.

## Lightweight file editing

Previews are read-only (`src/ui/preview.rs`), and n2n-server has no operation that writes files (`protocol/src/frames.rs`). When work resumes, evaluate existing Rust and GPUI editor components before building a dedicated editing module. Code completion, debugging and language servers are outside the initial scope.

- [ ] Add an Edit button to text and code previews with syntax highlighting.
- [ ] Allow switching between Markdown source and rendered preview.
- [ ] Support undo, redo and saving with Ctrl+S.
- [ ] Prompt before closing or switching files with unsaved changes.
- [ ] Detect external changes, including edits by AI agents, before overwriting a file.
- [ ] Save to the host of the file (WSL, Windows, macOS or SSH) while preserving file permissions and line endings.

## Windows terminals

- [ ] Show the status of AI clients in PowerShell and the Command Prompt and restore their sessions. `Session::launch` in `engine/src/session.rs` starts these shells without the integration, and `cli_state` in `src/workspace/clients.rs` reports the clients as unsupported.

## SSH hosts

- [ ] Support `ProxyJump` and `ProxyCommand`. `engine/src/host/ssh/config.rs` refuses hosts that use them.
- [ ] Accept files dropped on SSH terminals. `src/workspace/drop_files.rs` refuses them.

## AI clients

- [ ] Integrate Pi, Antigravity and OpenCode in zsh. Their wrappers use Bash-only syntax, so `LaunchSpec::zsh` is off for them (`engine/src/ai/adapters/*/launch.rs`).
- [ ] Check whether the npm version of Codex can hibernate. It starts through `codex.js`, and `server/src/process.rs` requires the foreground process to be named `codex` and to have no child process. Not verified with that version.

## macOS

- [ ] Sign the bundle with a Developer ID and notarize it. `macos/bundle.sh` signs it ad hoc, so it runs only on the Mac that built it.
- [ ] Sync settings, recent directories, pins and AI history between open windows. `src/workspace/sync.rs` is compiled only on Windows and Linux, and macOS has no file watcher.
- [ ] Support hibernation on Macs, local and over SSH. The check needs `/proc` (`server/src/process.rs`), and `check_session` in `engine/src/host/server.rs` refuses it for Mac hosts.
- [ ] Sign Pi reports and send OpenCode reports without `/proc` (`engine/src/ai/foreground.ts`), so that both get session IDs and restore in Bash. Then make the live modes `1`, `resume-tab` and `file-draft` in `src/workspace/window_test/live.rs` work on a Mac. They wait for a Pi session ID, and `1` also names `Ubuntu_26` directly.
- [ ] Reap processes started with `nohup` or `setsid` when a terminal closes. Windows does this with a job object.
- [ ] Add a Unix counterpart to the tests in `engine/src/session/exit_test.rs`, which run only on Windows.
- [ ] Check in the running app that Option+B and other Option keys act as Meta (`src/keys.rs`).
- [ ] Install a real AI client with `engine/src/cli/install.sh` on a Mac. Only stand-ins for the downloads have been tested.
- [ ] Check on an Intel Mac that OpenCode is installed in the right build. `engine/src/ai/adapters/opencode/install.sh` asks `sysctl` for AVX2 there. Only a stand-in for `sysctl` has been tested.

## Linux desktop

- [ ] Test in full GNOME and KDE sessions with a real GPU and several real monitors. [Desktops without a screen](docs/linux.md#testing-without-a-screen) cover the window managers, input methods, notifications and scale factors, but render in software.
- [ ] Check the frames that reach the display. The window test reads the pixels of an [offscreen renderer](docs/linux.md#testing), and pictures from `linux/desktop.sh` are only checked by eye.
- [ ] Raise the window when a notification is clicked in GNOME. GPUI ignores the `ActivationToken` signal, and has no call that takes a token.
- [ ] Restore large windows at fractional scale factors on Wayland. `src/placement.rs` limits them to the display size, which GPUI reports for the next whole factor.
- [ ] Add deb and rpm packages, which declare the libraries they need. `linux/appimage.sh` builds only an AppImage. It is not signed and has no update information.
- [ ] Cancel the IME composition when the focus moves to another terminal (`src/workspace/input.rs`). GPUI has no call for it on Linux.
- [ ] Withdraw a notification once its terminal has been seen. GPUI ignores `dismiss` on Linux.
- [ ] Reap background jobs of dash and processes started with `nohup` or `setsid` when a terminal closes.
- [ ] Support ARM64. `engine/build.rs` refuses it, because n2n-server is built for x86-64 Linux only.

## Workspace tests

- [ ] Make Claude tool event matching independent of JSON field order in `server/src/event.rs`. On macOS, `cargo test --locked --workspace` enables `serde_json/preserve_order` through `gpui_platform_apple` and fails `claude_tool_keys_match_without_disclosing_arguments`. The same test passes with `-p n2n-server`.
