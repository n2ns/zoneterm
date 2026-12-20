---
name: n2n-terminal-test
description: Select and run N2N Terminal Rust tests, real Windows and WSL regression checks, live AI validation and release smoke tests. Use for test planning, reproducing reported behavior and verifying a requested build.
---

# Build and verify N2N Terminal

## Keep windows on the user's saved monitor

Keep the original Windows `APPDATA` in the parent shell. After closing the old client normally, read its latest placement from `%APPDATA%\N2N Terminal\window.json`. Follow the saved monitor even when it is secondary. Display numbers and left/right positions can change.

| Launch | Placement and isolation |
| --- | --- |
| Cargo window test, including all live and restart modes | Inherit the original `APPDATA`. The [window harness](../../../src/workspace/window_test.rs) isolates settings and layouts itself. [test_display](../../../src/placement.rs) reads the real placement and uses a fixed test size. An empty profile silently falls back to the primary screen and can still pass the harness assertion. |
| Manual test of the Release executable | Use a fresh, isolated child profile. Before the first launch, seed its `N2N Terminal\window.json` with only the saved placement. For concurrent instances, seed the corresponding `window-2.json`, etc. Reuse the profile without reseeding during restart checks. Keep personal settings, terminal layouts and AI history out of the test profile. |
| Final launch for the user | Start the verified Release executable in the original environment with no test overrides. Let it restore the user's own placement and layout. |

Verify the actual display of the launched process by its window handle, for example with `[System.Windows.Forms.Screen]::FromHandle($process.MainWindowHandle)` after loading System.Windows.Forms. Check again after resize or maximize. If a saved display is missing or mismatched, diagnose the profile and display mapping before repeating visible tests. Report any fallback explicitly.

## Select focused checks

Use PowerShell on Windows. For the [pre-test client check](../../../AGENTS.md#verification), verify executable paths and windows before closing clients. Respect close prompts. Documentation checks alone require no client shutdown.

Choose the relevant command. Check that the filter ran at least one test.

| Change | Command |
| --- | --- |
| History, reflow, alternate screen | `cargo test --locked --lib session::scrollback` |
| Reading position after a TUI redraw | `cargo test --locked --lib session::viewport` |
| Pane membership, layout, drag destinations | `cargo test --locked --lib panes::` |
| Pending PTY and output delivery | `cargo test --locked --lib session::tests` |
| CLI discovery | `cargo test --locked --lib cli::` |
| Client adapters, event parsing and session binding | `cargo test --locked --lib ai::` |
| Activity detection | `cargo test --locked --lib activity::` |
| Typography, row caching, painting | `cargo test --locked --bin n2n-terminal screen::` |
| Saved workspace | `cargo test --locked --bin n2n-terminal workspace::restore` |
| Monitor placement | `cargo test --locked --bin n2n-terminal placement::` |
| IME composition | `cargo test --locked --bin n2n-terminal workspace::input` |
| Key bindings | `cargo test --locked --bin n2n-terminal shortcuts::` |
| n2n-server and its install in WSL | `cargo clippy --locked -p n2n-server --target x86_64-unknown-linux-musl -- -D warnings` and `cargo test --locked --lib host::server -- --ignored` |
| n2n-server and its install on the Mac | `cargo test --locked --lib host::server -- --ignored --test-threads=1` on the Mac |

Run `python3 tests/agy.py` and `python3 tests/claude.py` for wrapper changes, from the checkout in WSL. These are isolated fixtures. Record validation and the OpenCode overlay are covered by `cargo test --locked -p n2n-server --lib`, on Windows, the Mac and, for the Linux build, inside WSL. Report real CLI checks separately.

For shared changes, broaden to `cargo fmt --check`, `cargo check --locked`, `cargo test --locked` and `cargo clippy --locked --all-targets -- -D warnings` as appropriate. For documentation alone, check paths, formatting and links.

Rustfmt may skip modules declared by the adapter registry macro. From PowerShell, also run `rustfmt --edition 2024 --check (Get-ChildItem src/ai/adapters/*/mod.rs).FullName` for adapter changes.

## Choose a Windows integration test

Run only the relevant ignored test, serially. The current fixtures use `Ubuntu_26`. The window and Codex tests expect `/home/user/_projects` in that distribution. Check prerequisites before running. Avoid a blanket `--ignored` run because it includes real AI sessions.

- **Process cleanup** covers busy shells, shutdown during startup and process-wide handle counts.
  ```powershell
  cargo test --locked --lib closing_ -- --ignored --test-threads=1
  ```
- **Window behavior** requires a Windows desktop and GPU. Follow the [monitor rules](#keep-windows-on-the-users-saved-monitor) above. Check that `N2N_TEST_LIVE` is unset for ordinary focus, split, zoom and rendering coverage.
  ```powershell
  cargo test --locked --bin n2n-terminal wsl_window_switch_and_render -- --ignored --test-threads=1
  ```
- **Codex identity** requires an already configured CLI and trusted directory. It creates, names and resumes real sessions without sending a model prompt.
  ```powershell
  cargo test --locked --lib same_directory_codex_sessions_are_independent -- --ignored --test-threads=1
  ```

When live Pi recovery and Codex handoff are in scope, set `N2N_TEST_LIVE=1` only for the window test process. This selects a different path in `src/workspace/window_test/live.rs`. It spends Pi quota on one prompt, tests hibernation and recovery, and leaves a Codex draft unsent. Run the ordinary window test separately if its coverage is needed.

For a four-pane restart, run the same window test in two separate processes. Set `N2N_TEST_RESTART_DIR` to a fresh, nonexistent direct child of the Windows temporary directory named `n2n-restart-<GUID>`. Use `N2N_TEST_LIVE=restart-save` to send one short message per client and save the layout. After the process exits, use `N2N_TEST_LIVE=restart-load` with the same directory. This verifies pane identities, saved replies and isolated input without submitting another message. Keep these variables local to test commands.

## Verify the requested behavior in the running app

Build with `cargo build --release --locked`. For manual tests of the executable, pass the [prepared profile](#keep-windows-on-the-users-saved-monitor) as `APPDATA` only to the child through `ProcessStartInfo` with `UseShellExecute = false`. WSL clients still use their existing accounts and configuration.

For a specific directory, pass the distribution and Linux path as separate arguments. This skips layout restoration but still saves the layout on close. To test restoration, set up the layout and monitor placement in the isolated run, close normally, then relaunch the same distribution without a starting directory using the same temporary `APPDATA`.

### Focus and input

Switch by mouse and Ctrl+Tab using the default bindings. Type a distinct unsent draft in each terminal and return to the first. Confirm input reaches only the selected PTY. Repeat with a collapsed sidebar when that path is affected.

### AI isolation

For a real four-client check, launch `codex`, `claude`, `pi` and `agy` in separate terminals in the same directory. Compare the tab and expanded or collapsed sidebar against each foreground CLI. Apply the focus check, then exit one CLI and check that only its icon reverts. Report unavailable clients separately.

### Scrollback and sizing

During numbered mixed-width output, scroll up and record a distinctive visible line. Switch panes, change font size and drag a divider. Compare the same content after reflow. A numeric offset can change while the content stays fixed. Check whether the CLI owns scrolling in an alternate screen.

### Shutdown

Track the test's own shell and foreground process IDs before closing a tab and then the window. Verify those processes exit and unrelated sessions stay alive.

## Hand off the result

Report what actually ran, including skipped live checks. For benchmarks, follow the [performance comparison](../n2n-terminal-perf/SKILL.md#make-the-comparison-reproducible). When the user asks to see the latest build, close test windows and launch `& '.\target\release\n2n-terminal.exe'` from the normal user environment. Confirm the visible window belongs to the verified build.
