# TODO

This file lists all open work and known problems. The other documents describe current behavior and its limits. Remove an item when it is done and update the documents that mention the limit.

## Lightweight file editing

Previews are read-only (`src/ui/preview.rs`), and n2n-server has no operation that writes files (`server/src/protocol.rs`). When work resumes, evaluate existing Rust and GPUI editor components before building a dedicated editing module. Code completion, debugging and language servers are outside the initial scope.

- [ ] Add an Edit button to text and code previews with syntax highlighting.
- [ ] Allow switching between Markdown source and rendered preview.
- [ ] Support undo, redo and saving with Ctrl+S.
- [ ] Prompt before closing or switching files with unsaved changes.
- [ ] Detect external changes, including edits by AI agents, before overwriting a file.
- [ ] Save to the host of the file (WSL, Windows, macOS or SSH) while preserving file permissions and line endings.

## Windows terminals

- [ ] Show the status of AI clients in PowerShell and the Command Prompt and restore their sessions. `Session::launch` in `src/session.rs` starts these shells without the integration, and `cli_state` in `src/workspace/clients.rs` reports the clients as unsupported.

## SSH hosts

- [ ] Support `ProxyJump` and `ProxyCommand`. `src/host/ssh/config.rs` refuses hosts that use them.
- [ ] Accept files dropped on SSH terminals. `src/workspace/drop_files.rs` refuses them.

## AI clients

- [ ] Integrate Pi, Antigravity and OpenCode in zsh. Their wrappers use Bash-only syntax, so `LaunchSpec::zsh` is off for them (`src/ai/adapters/*/launch.rs`).
- [ ] Show in Settings that automatic approval has no effect for these three clients when the login shell is zsh. The switch currently looks active (`src/ui/preferences/options.rs`).
- [ ] Decide whether resuming from **AI History** may add automatic approval to a session that was started manually. It uses the current setting (`src/workspace/lifecycle.rs`), while **Resume** in the tab does not add it (`src/workspace/restart.rs`).
- [ ] Check whether clients that run through `node` can hibernate. `server/src/process.rs` requires the foreground process to have the name of the client command and no child process. Not verified with real clients.

## macOS

- [ ] Sign the bundle with a Developer ID and notarize it. `macos/bundle.sh` signs it ad hoc, so it runs only on the Mac that built it.
- [ ] Sync settings, recent directories, pins and AI history between open windows. `src/workspace/sync.rs` is compiled only on Windows, and macOS has no file watcher.
- [ ] Support hibernation on Macs, local and over SSH. The check needs `/proc` (`server/src/process.rs`), and `check_session` in `src/host/server.rs` refuses it for Mac hosts.
- [ ] Sign Pi reports and send OpenCode reports without `/proc` (`src/ai/foreground.ts`), so that both get session IDs and restore in Bash. Then make the live modes `1`, `resume-tab` and `file-draft` in `src/workspace/window_test/live.rs` work on a Mac. They wait for a Pi session ID, and `1` also names `Ubuntu_26` directly.
- [ ] Set a UTF-8 locale for local shells. With the system Bash 3.2 as login shell, non-ASCII input is broken because no `LANG` is set (`src/session.rs`).
- [ ] Reap processes started with `nohup` or `setsid` when a terminal closes. Windows does this with a job object.
- [ ] Add a Unix counterpart to the tests in `src/session/exit_test.rs`, which run only on Windows.
- [ ] Check in the running app that Option+B and other Option keys act as Meta (`src/keys.rs`).
- [ ] Install a real AI client with `src/cli/install.sh` on a Mac. Only stand-ins for the downloads have been tested.
- [ ] Choose the right OpenCode build on Intel Macs. `src/ai/adapters/opencode/install.sh` looks for AVX2 in `/proc/cpuinfo`, which macOS lacks, so it always picks the `-baseline` build. Found by reading, not yet reproduced.
- [ ] Respect a custom Cargo target directory in `macos/bundle.sh`, which always uses `target/`.
