# TODO

This file lists all open work and known problems. The other documents describe current behavior and its limits. Remove an item when it is done and update the documents that mention the limit.

## Windows terminals

- [ ] Check each real AI client in PowerShell and the Command Prompt: status, title, session ID, automatic approval on and off, resume in the same tab, restore at startup, Ctrl+C. So far only scripts stood in for them (`engine/src/session/windows_test.rs`).
- [ ] Install missing AI clients. Settings only offers **Recheck** there (`cli_state` in `src/workspace/clients.rs`).
- [ ] Hibernate AI sessions. `host::check_session` refuses it, because nothing checks the processes of the terminal.
- [ ] Show usage limits. `engine/src/host/usage.rs` asks no Windows host, because `server/src/usage.rs` runs clients through a Unix login shell.

## AI clients

- [ ] Check whether the npm version of Codex can hibernate. It starts through `codex.js`, and `server/src/process.rs` requires the foreground process to be named `codex` and to have no child process. Not verified with that version.

- [ ] Show the usage limits of further accounts. Only the account that the login shell uses is shown (`server/src/usage.rs`).
- [ ] Check the usage limits on a real SSH host and on a Mac. They have only been checked on Linux in WSL.
- [ ] Measure the worth of the plans that `server/src/usage/plans.rs` takes from ratios (Claude Max and Ultra, Google AI Ultra) and of the Claude and GPT models of Antigravity CLI, which are not recommended until then.
- [ ] Tell the accounts of Claude Code apart in its session records. With several accounts on a computer, the worth of a Claude plan is not measured, and the use of one account can hide use elsewhere of another (`server/src/usage/store.rs`).

## macOS

- [ ] Sign the bundle with a Developer ID and notarize it. `macos/bundle.sh` signs it ad hoc, so it runs only on the Mac that built it.
- [ ] Check in the running app that open windows take over changed settings, recent directories, pins and AI history, also the shortcuts in the menu bar (`src/workspace/sync.rs`).
- [ ] Check in the running app that Claude Code and Codex hibernate and resume, local and over SSH. Only stand-ins for the clients have been tested (`server/src/process.rs`).
- [ ] Sign Pi reports and send OpenCode reports without `/proc` (`engine/src/ai/foreground.ts`), so that both get session IDs and restore. Then make the live modes `1`, `resume-tab` and `file-draft` in `src/workspace/window_test/live.rs` work on a Mac. They wait for a Pi session ID, and `1` also names `Ubuntu_26` directly.
- [ ] Reap processes started with `nohup` or `setsid` when a terminal closes. Windows does this with a job object.
- [ ] Add a Unix counterpart to the tests in `engine/src/session/exit_test.rs`, which run only on Windows.
- [ ] Check in the running app that Option+B and other Option keys act as Meta (`src/keys.rs`).
- [ ] Install a real AI client with `engine/src/cli/install.sh` on a Mac. Only stand-ins for the downloads have been tested.
- [ ] Check on an Intel Mac that OpenCode is installed in the right build. `engine/src/ai/adapters/opencode/install.sh` asks `sysctl` for AVX2 there. Only a stand-in for `sysctl` has been tested.

## Linux desktop

- [ ] Test in full GNOME and KDE sessions with a real GPU and several real monitors. [Desktops without a screen](docs/linux.md#testing-without-a-screen) cover the window managers, input methods, notifications and scale factors, but render in software.
- [ ] Check the frames that reach the display. The window test reads the pixels of an [offscreen renderer](docs/linux.md#testing), and pictures from `linux/desktop.sh` are only checked by eye.
- [ ] Add deb and rpm packages, which declare the libraries they need. `linux/appimage.sh` builds only an AppImage. It is not signed and has no update information.
- [ ] Cancel the IME composition when the focus moves to another terminal (`src/workspace/input.rs`). GPUI has no call for it on Linux.
- [ ] Withdraw a notification once its terminal has been seen. GPUI ignores `dismiss` on Linux.
- [ ] Reap background jobs of dash and processes started with `nohup` or `setsid` when a terminal closes.
- [ ] Run ZoneTerm in an ARM64 desktop. Only the build and the tests without a window have run there. `linux/appimage.sh` builds no image for ARM64.
- [ ] Offer the ARM64 build of n2n-server to SSH hosts from every system. Only ZoneTerm on an ARM64 Linux desktop embeds it (`engine/build.rs`).
