# N2N Terminal

N2N is a native Windows terminal for independent WSL shells, PowerShell, the Command Prompt, SSH hosts and AI CLIs. Build on Windows with stable Rust (MSVC), Visual Studio C++ Build Tools and the Windows SDK. WSL or Windows itself hosts the shells. N2N also runs on macOS with local shells and SSH hosts, see [docs/macos.md](docs/macos.md). See [README.md](README.md) for user-facing behavior and build prerequisites.

## Where changes belong

| Area | Entry points | Constraint |
| --- | --- | --- |
| Terminal engine | `src/lib.rs`, `src/session.rs`, `src/host.rs` | Keep the engine independent of GPUI. Isolate Windows process ownership in `src/platform/windows/job.rs`. |
| SSH hosts | `src/host/ssh.rs`, `src/host/ssh/`, `src/session/remote.rs`, `src/workspace/ssh.rs`, `src/workspace/hosts.rs`, `src/root.rs` | A host named `ssh:<alias>` runs no command through `host::command`, but through n2n-server with `host::run_helper`. Work in the background must not log in. Never bypass a host key check or save a secret. |
| Windows shells | `src/host/windows.rs`, `src/session.rs`, `src/root.rs` | The host is named `windows:local`. Paths are kept as `/D:/folder` and shown through `root::label` or `root::folder`. No n2n-server runs there, so AI status and restore are unavailable. |
| Tabs and panes | `src/tabs.rs`, `src/panes.rs`, `src/order.rs` | Use the tab ID for identity. Display numbers are reusable. Update pane membership, split ratios and zoom through `Panes`. |
| Window and controls | `src/workspace.rs`, `src/workspace/`, `src/ui/` | Share workspace actions across menus, shortcuts and pointer handlers. Keep view construction in the UI layer. |
| Rendering | `src/screen.rs`, `src/screen/`, `src/workspace/paint.rs` | Keep PTY dimensions, text metrics and the IME caret in sync. Preserve per-tab frame caching and coalesced updates. |
| AI integration | `src/ai/adapters/mod.rs`, `src/ai/identity.rs`, `src/ai/recovery.rs`, `src/foreground.sh` | Register each adapter once. Bind events to the owning terminal and foreground client. Preserve the user's shell startup files and CLI configuration. |

## Behavior to preserve

- Group tabs by host and starting directory, with the workspaces of one host together. Show hosts everywhere through `Hosts::locations`. A workspace root names both, so read it only through `src/root.rs`. All hosts share one window. Use the host of the terminal or root at hand, not the current one. A shell's current `cwd` drives inherited launches. Opening a directory creates a new terminal. Restore only verified per-tab AI sessions by exact ID when enabled. Otherwise start a shell. Never replay commands.
- Send user input through `Session::input` and protocol replies through `Session::reply`. Input returns to the bottom. Background output, replies, pane switches and resizing should preserve the reader's position.
- Keep process startup and blocking I/O off the GPUI thread. Release grid locks before expensive rendering. Closing a terminal must only reap its own processes.
- Keep AI adapters local to each launch. Never infer a Codex thread from a directory or timestamp. Leave ambiguous IDs unset and clear stale bindings on exit. Manual titles take precedence.
- Write documentation and code comments in English. Use `tr!` or `tr_fmt!` from `src/i18n.rs` for UI text, Chinese first and English second. System language defaults to English outside Chinese locales.
- Keep platform code where [docs/macos.md](docs/macos.md#current-platform-ties) lists it. Add Windows API calls, `wsl.exe` commands, `/proc` reads and Bash-only shell code only to those files, or to `host/`, `platform/`, `desktop/`, `integration/` and `server/`. Keep shared logic free of them. `server/` is n2n-server, which runs inside WSL, on macOS and on SSH hosts with x86-64 Linux or macOS. It speaks the frame format in `server/src/protocol.rs`. Its library holds the resume record checks and helper commands. Keep its dependencies to ones that build statically for Linux musl.
- Define configurable actions in `src/shortcuts.rs` and encode terminal keys in `src/keys.rs`. Keep plain Tab available to the shell. Show shortcut hints only in the top menus, the sidebar layout menu and settings.

## Project skills

Choose by task. Follow additional links only for the parts of the change that need them.

| Skill | Use for |
| --- | --- |
| [n2n-terminal-dev](.agents/skills/n2n-terminal-dev/SKILL.md) | Terminal engine, WSL lifecycle and cross-module state |
| [n2n-terminal-ui](.agents/skills/n2n-terminal-ui/SKILL.md) | GPUI interaction, layout, typography and localization |
| [n2n-terminal-ai](.agents/skills/n2n-terminal-ai/SKILL.md) | CLI adapters, identity, status and recovery |
| [n2n-terminal-perf](.agents/skills/n2n-terminal-perf/SKILL.md) | Profiling, rendering cost, latency and memory |
| [n2n-terminal-test](.agents/skills/n2n-terminal-test/SKILL.md) | Build commands, focused checks and live regression tests |
| [n2n-terminal-package](.agents/skills/n2n-terminal-package/SKILL.md) | Windows installers, macOS app bundles and local package verification |

## Verification

Run Cargo from the repository root with the lockfile. Before project test runs, close old clients from this checkout and verify their exit. Leave other WSL sessions alone. For macOS builds and tests, see [docs/macos.md](docs/macos.md#building-and-testing-on-the-mac).

For N2N Terminal UI tests on Windows, prefer native automation where permitted. Use Windows UI Automation to locate the intended control or notification, Win32 `SendInput` for mouse and keyboard input, and Rust integration tests to verify focus, session state and text. Use Computer Use for visual checks and exploratory interaction. When testing a system notification click, verify that Windows delivered `NIN_BALLOONUSERCLICK`. Report simulated callbacks separately.

Both Cargo patches carry local behavior. Before changing either dependency, read [the Alacritty patch notes](vendor/alacritty_terminal/N2N.md) or [the VTE patch notes](vendor/vte/N2N.md) and exercise the affected terminal paths.
