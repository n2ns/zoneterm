# ZoneTerm

ZoneTerm is a native terminal for Windows, macOS and Linux that runs independent shells and AI CLIs. On Windows, WSL, PowerShell, the Command Prompt and SSH hosts provide the shells. On macOS and Linux, the local system and SSH hosts do.

## Documents

Each fact belongs in one document. Link to it from the others. When a change affects behavior, update the document that owns it.

| Document | Owns |
| --- | --- |
| [README.md](README.md) | Introduction, platforms, quick start and the index of documents. [README.zh-CN.md](README.zh-CN.md) is its Chinese translation. Change both together |
| [docs/user-guide.md](docs/user-guide.md) | Window, workspaces, panes, shortcuts, files, appearance and settings |
| [docs/ssh.md](docs/ssh.md) | SSH hosts from the user's view |
| [docs/ai-clients.md](docs/ai-clients.md) | AI client support by system, approval, status, sessions and hibernation |
| [docs/cli-shortcuts.md](docs/cli-shortcuts.md) | Shortcuts of the AI clients and conflicts with ZoneTerm |
| [docs/development.md](docs/development.md) | Build prerequisites, packages, checks, releases and test commands |
| [docs/architecture.md](docs/architecture.md) | Modules, platform code and n2n-server |
| [docs/macos.md](docs/macos.md) | macOS differences and limits, building and testing on a Mac |
| [docs/linux.md](docs/linux.md) | Linux desktop differences and limits, AppImage requirements, building and testing |
| [SECURITY.md](SECURITY.md) | Reporting vulnerabilities and what counts as one |
| [TODO.md](TODO.md) | All open work and known problems. Record them only here |
| `vendor/*/N2N.md` | Local changes to vendored code |

## Where changes belong

| Area | Entry points | Constraint |
| --- | --- | --- |
| Terminal engine | `engine/src/lib.rs`, `engine/src/session.rs`, `engine/src/host.rs` | Keep the engine independent of GPUI. Isolate Windows process ownership in `engine/src/platform/windows/job.rs`. |
| SSH hosts | `engine/src/host/ssh.rs`, `engine/src/host/ssh/`, `engine/src/session/remote.rs`, `src/workspace/ssh.rs`, `src/workspace/hosts.rs`, `src/root.rs` | `Host::Ssh` runs no command through `host::command`, but through n2n-server with `host::run_limited`. Work in the background must not log in. Never bypass a host key check or save a secret. |
| Windows shells | `engine/src/host/windows.rs`, `engine/src/session.rs`, `src/root.rs` | The host is `Host::Windows`, saved as `windows:local`. Paths are kept as `/D:/folder` and shown through `root::label` or `root::folder`. No server runs there. AI clients run through n2n-server as a wrapper (`engine/src/host/windows/clients.rs`, `server/src/windows.rs`). Keep `server/src/client.rs` in step with `engine/src/ai/adapters/*/wrapper.sh`. |
| Tabs and panes | `src/tabs.rs`, `engine/src/panes.rs`, `engine/src/order.rs` | Use the tab ID for identity. Display numbers are reusable. Update pane membership, split ratios and zoom through `Panes`. |
| Window and controls | `src/workspace.rs`, `src/workspace/`, `src/ui/` | Share workspace actions across menus, shortcuts and pointer handlers. Keep view construction in `src/ui/` and the state behind it in `src/workspace/`, which must not refer to `src/ui/`. |
| Rendering | `src/screen.rs`, `src/screen/`, `src/workspace/paint.rs` | Keep PTY dimensions, text metrics and the IME caret in sync. Preserve per-tab frame caching and coalesced updates. |
| AI integration | `engine/src/ai/adapters/mod.rs`, `engine/src/ai/identity.rs`, `engine/src/ai/recovery.rs`, `engine/src/foreground.sh` | Register each adapter once. Keep rules of a single client in its adapter, not in `engine/src/ai/activity.rs`. Define reports on the PTY in `protocol/src/reports.rs`. Bind events to the owning terminal and foreground client. Preserve the user's shell startup files and CLI configuration. |

## Behavior to preserve

- The product name is defined only in `protocol/src/name.rs`. Rust code takes it from `app_name!`, `app_id!`, `APP_NAME` or `APP_ID`, and `protocol/tests/name.rs` fails when code spells it out. Package files such as `app.rc`, `windows/setup.iss`, `linux/` and `macos/` state it themselves.
- Group tabs by host and starting directory, with the workspaces of one host together. Show hosts everywhere through `Hosts::locations`. A workspace root names both, so read it only through `src/root.rs`. All hosts share one window. Compare hosts as `Host` values, never by name. Use the host of the terminal or root at hand, not the current one. A shell's current `cwd` drives inherited launches. Opening a directory creates a new terminal. Restore only verified per-tab AI sessions by exact ID when enabled. Otherwise start a shell. Never replay commands.
- Send user input through `Session::input` and protocol replies through `Session::reply`. Input returns to the bottom. Background output, replies, pane switches and resizing should preserve the reader's position.
- Keep process startup and blocking I/O off the GPUI thread. Release grid locks before expensive rendering. Closing a terminal must only reap its own processes.
- Keep AI adapters local to each launch. Never infer a Codex thread from a directory or timestamp. Leave ambiguous IDs unset and clear stale bindings on exit. Manual titles take precedence.
- Write documentation in English, except the Chinese README. Use `tr!` or `tr_fmt!` from `engine/src/i18n.rs` for UI text, Chinese first and English second. System language defaults to English outside Chinese locales.
- Keep platform code where [docs/architecture.md](docs/architecture.md#platform-code) lists it. Add Windows API calls, `wsl.exe` commands, `/proc` reads and Bash-only shell code only to those files, or to `host/`, `platform/`, `desktop/`, `integration/` and `server/`. Keep shared logic free of them. `server/` is n2n-server, which runs inside WSL, on macOS and Linux desktops, on SSH hosts with x86-64 Linux or macOS, and as the wrapper of AI clients on Windows itself. It speaks the frame format in `protocol/src/frames.rs`. Its library holds the resume record checks and helper commands. Keep its dependencies to ones that build statically for Linux musl.
- Define configurable actions in `src/shortcuts.rs` and encode terminal keys in `src/keys.rs`. Keep plain Tab available to the shell. Show shortcut hints only in the top menus, the search box, the sidebar layout menu and settings.

## Project skills

Choose by task. Follow additional links only for the parts of the change that need them.

| Skill | Use for |
| --- | --- |
| [zoneterm-dev](.agents/skills/zoneterm-dev/SKILL.md) | Terminal engine, WSL lifecycle and cross-module state |
| [zoneterm-ui](.agents/skills/zoneterm-ui/SKILL.md) | GPUI interaction, layout, typography and localization |
| [zoneterm-ai](.agents/skills/zoneterm-ai/SKILL.md) | CLI adapters, identity, status and recovery |
| [zoneterm-perf](.agents/skills/zoneterm-perf/SKILL.md) | Profiling, rendering cost, latency and memory |
| [zoneterm-test](.agents/skills/zoneterm-test/SKILL.md) | Build commands, focused checks and live regression tests |
| [zoneterm-macos-test](.agents/skills/zoneterm-macos-test/SKILL.md) | Native Mac tests and GPUI window checks from the desktop or over SSH |
| [zoneterm-package](.agents/skills/zoneterm-package/SKILL.md) | Windows installers, macOS app bundles, Linux AppImages and local package verification |

## Verification

Run `cargo xtask check` before pushing a change. It checks only the system it runs on. GitHub checks every system after each push to `main` and for a release candidate tag. After a push, look at the result and fix what fails. See [Checks](docs/development.md#checks) and [Releases](docs/development.md#releases). Run Cargo from the repository root with the lockfile. Before project test runs, close old clients from this checkout and verify their exit. Leave other WSL sessions alone. For build prerequisites, see [docs/development.md](docs/development.md). For macOS builds and tests, see [docs/macos.md](docs/macos.md#building-and-testing-on-the-mac), and for Linux desktops [docs/linux.md](docs/linux.md#building).

For ZoneTerm UI tests on Windows, prefer native automation where permitted. Use Windows UI Automation to locate the intended control or notification, Win32 `SendInput` for mouse and keyboard input, and Rust integration tests to verify focus, session state and text. Use Computer Use for visual checks and exploratory interaction. When testing a system notification click, verify that Windows delivered `NIN_BALLOONUSERCLICK`. Report simulated callbacks separately.

The Cargo patches carry local behavior. Before changing a patched dependency, read [the Alacritty](vendor/alacritty_terminal/N2N.md), [the VTE](vendor/vte/N2N.md) or [the GPUI Linux patch notes](vendor/gpui_platform_linux/N2N.md) and exercise the affected paths.
