# Architecture

This document describes how the code is divided, where system-specific code belongs and how n2n-server works. [AGENTS.md](../AGENTS.md) holds the rules for changes, [development.md](development.md) the build and test commands, and [macos.md](macos.md) and [linux.md](linux.md) the state of the macOS and Linux versions.

## Crates

| Crate | Root | Role |
| --- | --- | --- |
| Application (`zoneterm`) | `src/main.rs` | The GPUI window. |
| Engine (`zoneterm-engine`) | `engine/` | Terminals, hosts, AI integration and the pane model. It does not depend on GPUI, so it can be tested without a window. |
| n2n-server | `server/` | The helper that runs inside WSL, on SSH hosts, on a Mac and on a Linux desktop. `engine/build.rs` builds it and embeds it compressed. |
| Shared code (`n2n-protocol`) | `protocol/` | What the engine and n2n-server share: the frames of the server, the terminal reports of the AI clients and their usage limits. |

The application depends on the engine, and the engine and n2n-server on the shared code, never the other way round.

`vendor/` holds patched copies of `alacritty_terminal`, `vte` and `gpui_platform_linux` and the ConPTY binaries. Each has an `N2N.md` with the local changes.

## Engine modules

| Path in `engine/src/` | Responsibility |
| --- | --- |
| `session.rs`, `session/` | One terminal: launch, connect, input queue, protocol replies, output updates, reading position, find, SSH terminals (`remote.rs`) |
| `host.rs`, `host/` | Where shells run: `wsl.rs`, `windows.rs`, `local.rs` (macOS and Linux), `ssh.rs` and `ssh/` (configuration, `known_hosts`, login, jump hosts and proxy commands), `server.rs` (n2n-server) and `usage.rs` (usage limits) |
| `platform.rs`, `platform/` | Operating system services without a window: clipboard, locale, paths, holding off idle sleep, file watching on Windows and Linux, on Linux inherited descriptors, and on Windows job objects and memory |
| `ai/` | Client registry, one adapter per client, launch scripts, event protocol, activity, identity and recovery |
| `foreground.sh`, `integration/` | Scripts that ZoneTerm puts into the user's shell |
| `cli.rs`, `cli/` | Finding and installing AI clients |
| `panes.rs`, `panes/`, `order.rs` | Pane membership, layout and navigation order |
| `dirs.rs`, `colors.rs`, `colors/`, `i18n.rs` | Folder listing, terminal palettes and contrast, localized text |

## Application modules

| Path in `src/` | Responsibility |
| --- | --- |
| `workspace.rs`, `workspace/` | Window construction, GPUI event handling and coordination between projects, terminals and views. `window_test/` holds the window tests. |
| `ui.rs`, `ui/` | View construction: title bar, sidebar, panes, menus, dialogs, settings pages. It keeps no state of its own. Colors are named in `theme/workbench.rs`, corners, text sizes and menu rows in `ui/style.rs`, and what the compact style changes in `ui/density.rs`. Views use these names, not their own numbers. |
| `screen.rs`, `screen/` | Capturing, caching and painting the terminal grid |
| `desktop.rs`, `desktop/` | Services bound to the window: notifications, and placement and IME on Windows, quit handling and the menu bar on macOS, clipboard reads on Linux |
| `settings.rs`, `settings/` | The settings model, fonts, launch defaults and merged writing |
| `tabs.rs`, `tabs/`, `root.rs`, `history.rs`, `placement.rs`, `placement/` | Tabs, workspace roots, AI history, window placement and per-window files |
| `shortcuts.rs`, `keys.rs` | Configurable actions and terminal key encoding |
| `theme/`, `directory_overrides.rs`, `glyph.rs` | Themes, per-folder settings and icons |
| `inbox.rs`, `notifications.rs` | The notification center and system notifications |

These modules form layers. `ui/` reads and calls `workspace/`, `workspace/` uses `tabs/`, `screen/` and `scroll.rs`, and all of them use the engine. A lower layer does not refer to a higher one, apart from the window tests. So the state behind a view belongs to `workspace/`, for example `overlays.rs`, `sidebar.rs`, `search/entries.rs` and `preferences/page.rs`, and so do the sizes that decide the number of terminal cells, in `geometry.rs`. What belongs to one terminal is in `tabs/`, such as its dropped images, its idle time and the client that ended in it.

### Window state and actions

Each window has one `Workspace`. Views read its state and call the same actions from menus, shortcuts and pointer handlers. The following modules own the decisions behind those actions.

- `workspace/projects.rs` owns project order. Each project keeps its own pane layout, selected terminal and directory, and switching only changes which one is current. `Hosts` keeps the directory where the first terminal on a host starts. `Workspace::active` and `Workspace::directory` read the current project. `workspace/project_actions.rs` updates the sidebar and overlays. `TerminalFocus` in `workspace/selection.rs` tracks which terminal received focus.
- `workspace/input/routing.rs` chooses the recipient of a key, paste or IME composition. `Layer` in `workspace/overlays.rs` lists the menus and dialogs in the order in which they take keys, so a new one needs a layer there. `workspace/input/keyboard.rs` and `workspace/input.rs` deliver the event.
- In `workspace/launch.rs`, `HostContext` resolves the launch default and applies history restrictions. `Tabs` registers the session or defers startup. `workspace/restore/ai.rs` limits automatic resumes to the permissions saved with the layout and verifies the conversation before launch.
- `tabs/updates.rs` applies a PTY report to one tab and returns the next action. `workspace/updates.rs` handles shell return, closure, notifications and repaint scheduling.
- `SettingsState` in `workspace/preferences/state.rs` owns the settings, writer and save errors. Each host tracks pending directory edits in `workspace/preferences/directories.rs`. On Windows and Linux, `workspace/sync.rs` checks revisions before applying changes from another window.

## Hosts and workspace roots

`Host` in `engine/src/host/name.rs` is the place where a shell runs. Everything outside `host/` holds this enum. Only what is saved and the command line use its name: the WSL distribution name, `windows:local`, `ssh:<alias>`, or `macOS` or `Linux` for the local system. The name keys recent and pinned directories, AI history and saved layouts, so it must stay stable. `engine/src/host.rs` chooses how to reach a host, for commands, folder listings, file reads and dropped files. `src/root.rs` combines a host and a folder into a workspace root. `src/workspace/hosts.rs` keeps the state of each host in a window. `Hosts::current` is the host of the current workspace.

- **WSL.** `engine/src/host/wsl.rs` is the only file that starts `wsl.exe`. It finds the default distribution, builds interactive and background commands, lists folders with GNU `find` and Git, and limits the command line length.
- **Windows.** `engine/src/host/windows.rs` starts PowerShell or the Command Prompt, whose prompts report the folder with OSC 9;9, and lists and reads Windows folders directly. Paths are kept as `/D:/folder`. No server runs there, but `engine/src/host/windows/clients.rs` installs n2n-server to run AI clients.
- **macOS and Linux.** `engine/src/host/local.rs` runs `/usr/bin/env` in the directory, and Alacritty creates a Unix PTY. Previews are read directly.
- **SSH.** `engine/src/host/ssh.rs` connects with russh. A jump host is a connection like any other, shared by the hosts behind it. `config::route` resolves all jump hosts before the first login and refuses loops, so logins that wait for each other's jump host cannot deadlock. `engine/src/platform/*/paths.rs` names the installed `ssh`, which only reads the configuration, and the agent: the `openssh-ssh-agent` pipe on Windows, or `SSH_AUTH_SOCK` on macOS and Linux.

## Platform code

Each implementation is selected at compile time with `#[cfg]` and the same function signatures, without trait objects. System-specific code belongs in `host/`, `platform/`, `desktop/`, `integration/` and `server/`. These files outside them also hold some:

| File | What is specific |
| --- | --- |
| `engine/src/session.rs`, `src/main.rs` | Process ownership, environment of local shells, window creation and quitting |
| `src/tabs.rs` | Shell program names that do not count as titles |
| `src/settings/fonts.rs` | Default fonts |
| `src/shortcuts.rs` | Cmd instead of Ctrl on macOS, which leaves Ctrl to the shell |
| `src/ui/titlebar.rs`, `src/ui/window_controls.rs`, `src/ui/app_menu.rs` | Menus and window buttons in the title bar on Windows and Linux, moving and resizing the window on Linux, what the commands of the macOS menu bar do |
| `src/workspace/input/keyboard.rs` | Shortcut handling before the macOS application menu |
| `src/workspace/preferences.rs` | When to rebuild the macOS menu bar, and Windows system path settings |
| `src/workspace/launch.rs` | Shell availability messages for WSL and local shells |
| `src/workspace/chrome.rs` | Full screen with edge reveal on Windows and Linux |
| `src/workspace/input.rs`, `src/workspace/paint.rs` | Windows IME, and telling the input method where the caret is on Linux |
| `src/workspace/sync.rs` | Shared settings between windows, which each system watches in its own way (`engine/src/platform/*/watch.rs`), and the macOS menu bar that shows them |
| `src/workspace/hibernate.rs` | `HeapOptimizeResources` on Windows |
| `engine/src/foreground.sh`, `engine/src/ai/foreground.ts` | Bash and zsh setup, `/proc` reads for Pi and OpenCode |
| `engine/src/cli.rs`, `src/workspace/clients.rs` | Finding AI clients in PowerShell, and only when needed |
| `engine/src/ai/adapters/opencode/install.sh` | AVX2 check through `/proc/cpuinfo` on Linux and `sysctl` on macOS |
| `build.rs`, `engine/build.rs`, `app.rc`, `macos/`, `windows/` | Resources, icons and packages |
| `xtask/` | The [checks](development.md#checks) that run here and on GitHub |

Only `platform/windows/`, `desktop/windows/`, `host/` and Windows-only tests use `windows-sys`.

### Processes

On Windows, `engine/src/platform/windows/job.rs` places each shell in a job object, so closing a terminal ends only its own processes. On macOS and Linux, Alacritty starts each shell in a new session and sends it SIGHUP when the terminal closes. The bundled ConPTY and the reasons for the Alacritty changes are described in [the ConPTY notes](../vendor/conpty/N2N.md) and [the Alacritty patch notes](../vendor/alacritty_terminal/N2N.md).

## Shell and AI integration

`engine/src/foreground.sh` defines the client wrappers for Bash and zsh. Bash imports them as `BASH_FUNC_…` variables. zsh starts with a per-terminal `ZDOTDIR` whose `.zshenv` (`engine/src/integration/zshenv.zsh`) defines them, restores the user's `ZDOTDIR` and then reads the user's own `.zshenv`, so zsh goes on to read the user's `.zprofile`, `.zshrc` and `.zlogin`. A restore runs only a wrapper that `functions_source` places in that file. A system `/etc/zshenv` that sets `ZDOTDIR` itself runs before that file and bypasses it, so such a shell gets no wrappers. Both shells run the same wrapper of each client, so keep its syntax to what they share.

PowerShell and the Command Prompt have no functions that both could import. `engine/src/host/windows/clients.rs` installs n2n-server for Windows with links to it that are named after the clients (`claude.exe`), and puts their folder first on `PATH`. So a typed client runs `server/src/windows.rs`, which acts by the name it was started with. `server/src/client.rs` adds the options that the wrapper of the same client in `engine/src/ai/adapters/*/wrapper.sh` adds elsewhere, so change both together. The wrapper reports the client before and after it runs, and no monitor is needed. Its process ID, in `N2N_GROUP`, stands for the process group in the reports of hooks and extensions, and a client started below it is left alone. A hook has no console, or a hidden one, and attaches to that of the wrapper to report. A client from the menu runs through `launch` or `restore` after the PowerShell profile. If the wrapper itself was ended, the next prompt, which reports the folder with OSC 9;9, clears the client. Each terminal has a private directory in `%TEMP%`, named in `N2N_DIR`, with the signing key, the approval choices and the adapter files. The engine deletes it when the terminal ends.

`protocol/src/reports.rs` defines the private OSC records on the PTY: their numbers, the event names, the client names and the signature. The engine and n2n-server use it. The extensions of Pi and OpenCode sign with their own copy in `engine/src/ai/foreground.ts`, which a test compares with the shared examples.

`engine/src/ai/activity.rs` keeps the turn and the conversation of the foreground client by the same rules for every client. What only one client needs is an implementation of `Rules` (`engine/src/ai/status.rs`) in its adapter, with its own state. Only Claude has one, for its tool approvals, prompts and dialogs (`engine/src/ai/adapters/claude/rules.rs`).

`engine/src/foreground.sh` starts the foreground monitor (`server/src/monitor.rs`), and client hooks run the event adapter (`server/src/event.rs`), both through `host::helper_path`: the installed n2n-server, in WSL and on the local system. For SSH hosts, `host::ssh_helper_path` names the build for that host. The hibernation check (`server/src/process.rs`) recognizes the launcher's `zoneterm` marker and client command, including launches that return to a parked shell. It accepts the client by its process name. macOS names a process after the target of a link, so the first argument counts there too. Over SSH the directory, session ID and bridge script travel through the terminal after the ready signal. The monitor, the event adapter and the hibernation check read process details through `server/src/proc.rs`, which reads `/proc` on Linux and calls `proc_info` and `sysctl` on macOS.

Codex threads are bound by the device and inode of the thread writer lock file. Linux matches the flock write leases in `/proc/locks`. macOS has no list of flock owners and matches the files the foreground Codex has open, which is weaker. The wrapper on Windows does the same as on macOS. Codex's own OSC 7577 report is not enough on macOS, because Codex sends it only after the first saved turn and never in the default auto-approve (YOLO) mode.

`engine/src/ai/foreground.ts` reads `/proc`, or `N2N_GROUP` on Windows. On a Mac, OpenCode therefore sends no reports and those of Pi are not signed, so ZoneTerm takes no session ID from them. `engine/src/cli.rs` finds AI clients with a login-shell probe, limited in time by `/usr/bin/timeout` in WSL and by n2n-server on macOS and Linux. On Windows it runs `n2n-server clients` in PowerShell, only when the clients are first needed.

## n2n-server

n2n-server reads files, checks saved AI sessions, asks AI clients for their usage limits and provides the helper commands that the launch scripts and client hooks run.

- **Systems.** A Windows or Linux build of ZoneTerm embeds it for x86-64 Linux and for Macs with Apple silicon, and one for ARM64 Linux also for that system. A Windows build also embeds it for Windows itself. A macOS build embeds it for x86-64 Linux and for its own architecture. For an SSH host, ZoneTerm asks for the system with `uname -sm` each time it starts the server. `engine/build.rs` links the Mac build there with Rust's own lld, and Zig supplies `libSystem.tbd`.
- **Location.** `~/.n2n-server/<id>/n2n-server`. The ID is a hash of the binary, so each build has its own copy. Installing a build removes other copies that no process runs and that are older than 10 minutes. The host needs `gzip`. On Windows the folder is in `%USERPROFILE%`, with the links in `bin`.
- **Lifetime.** ZoneTerm runs one server for each host. In WSL and on the local system it stops after a minute without a request, so it does not keep the distribution running. Over SSH it runs while ZoneTerm is connected.
- **Frames.** `protocol/src/frames.rs` defines them for both sides. A frame is a little-endian `u32` length, a `u32` request ID, one byte for the operation or status, and the payload, at most 64 MiB. The operations are `READ_FILE`, `CHECK_SESSION`, `RUN_HELPER`, `WRITE_FILE`, and `START_DROP` and `APPEND_DROP` for files dropped on an SSH terminal, which arrive in parts of 1 MiB. A write carries the digest of the content that it expects to replace, and the server refuses it if the file has changed. `protocol/src/files.rs` does the writing, also for files of this machine that need no server.
- **Helper commands.** `opencode-config`, `report`, `monitor`, `event`, `agy-settings`, `agy-auto`, `time-limit`, `list-directory`, `usage`, `usage-costs` and `usage-backtest`, dispatched in `server/src/lib.rs`. `usage` (`server/src/usage.rs`) starts one client through the login shell if the shared record of its limits is too old and no wait after a failure is running, stops it again and answers in the form of `protocol/src/usage.rs`. `usage-costs` answers what tasks in a directory cost. It reads the session records of the clients step by step (`server/src/usage/history.rs`) and predicts from them (`server/src/usage/model.rs`). `server/src/usage/plans.rs` holds the dated table of plans and API prices, to be updated with releases. On Windows they are `event`, `clients`, `check-session`, `launch` and `restore`, dispatched in `server/src/windows.rs`.
- **Reading files.** On Linux it pins the file with `O_PATH` and reads it through `/proc/self/fd`.

## Saved files

n2n-server keeps the usage of the AI clients on each host in `~/.local/state/zoneterm/usage`, which all windows share: one file for each client, `agy-status.json` and `history.json`. A lock file for each serializes the queries, so only one window asks (`server/src/usage/store.rs`). `history.json` grows to some megabytes, so it is written at most every half hour, and what was added since then is read again. Deleting the directory only makes it read everything again.

The configuration directory is `%APPDATA%\N2N Terminal`, `~/Library/Application Support/N2N Terminal` on macOS, or `$XDG_CONFIG_HOME/zoneterm` (`~/.config` by default) on Linux. It holds `settings.json`, `recent.json`, `pinned.json`, `ai-history.json` and `usage.json`, the usage limits that a popup has told about. Windows of the application share `known-hosts.lock` to serialize changes to OpenSSH host key files. Each running window reserves a number through an `instance-N.lock` file and uses its own `window[-N].json` and `layouts[-N].json` (`src/placement/slot.rs`).
