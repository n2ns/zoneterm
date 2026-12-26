---
name: zoneterm-test
description: Select and run ZoneTerm Rust tests, real Windows and WSL regression checks, live AI validation and release smoke tests. Use for test planning, reproducing reported behavior and verifying a requested build.
---

# Build and verify ZoneTerm

For macOS, follow [native Mac and window tests](../zoneterm-macos-test/SKILL.md). For Linux desktops, also without a screen, follow [linux.md](../../../docs/linux.md#testing).

## Use fixed temporary paths and clean up

Use the same absolute launch path for each temporary test program every time, including retries, parallel work and later sessions. Windows Firewall can then reuse a path-based permission. Deleting a test executable after a run does not change where to rebuild it next time. Never rename, relocate or launch a second copy to work around a lock or a firewall prompt.

- On Windows use `%TEMP%\zoneterm-test` from the original user environment. Keep these paths fixed. Launch the program at the listed path even if the build system generates a different filename elsewhere.
  - Terminal app: `%TEMP%\zoneterm-test\zoneterm.exe`.
  - Rust test binaries: `%TEMP%\zoneterm-test\<package>-<target-kind>-<target-name>.exe`. Use Cargo's no-run build and copy the artifact to the stable path before execution.
  - Nexus test host: `%TEMP%\zoneterm-test\n2n-nexus-host.exe`. Build with `go build -tags testclock -o` and set `NEXUS_HOST_BIN` to this absolute path.
  - Go tests: `%TEMP%\zoneterm-test\<package>.test.exe` (e.g. `agents.test.exe`). Use `go test -c -o` per package and run from its package directory.
- For other helpers choose one stable program name per role in this root. Never use random, timestamped, PID, hash, build-mode or retry suffixes in launch paths. Use stable subdirectories for fixtures and profiles. In WSL use `${TMPDIR:-/tmp}/zoneterm-test-$UID`. The restart harness requires the fixed data directory below.
- Serialize runs sharing a path. Check for active use, unexpected files, ownership and links before reuse. Stop if the path is unsafe. Prefer loopback. Leave firewall settings to the user.
- In cleanup even after failure or cancellation, stop only processes started by this run and wait for exit. Verify resolved paths and ownership before removing only this run's temporary files, executables and directories. Preserve pre-existing build outputs and user data. Verify removal and report leftovers. For restart checks, clean up after the pair or an aborted run.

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

After checking the fixed paths above, create the private test root once per run. In the original user environment, run this helper from the repository root. Keep the same root and program names for retries. Use the cleanup rules above even when a command fails.

```powershell
function Invoke-N2NRustTest {
    param(
        [ValidateSet('zoneterm','zoneterm-engine','n2n-server')][string]$Package = 'zoneterm-engine',
        [ValidateSet('lib','bin')][string]$Kind = 'lib',
        [string[]]$TestArgs = @()
    )
    $root = Join-Path $env:TEMP 'zoneterm-test'
    if (!(Test-Path -LiteralPath $root -PathType Container) -or (Get-Item -LiteralPath $root).LinkType) {
        throw 'Prepare and verify the private test root first'
    }
    [string[]]$selection = if ($Kind -eq 'lib') { @('--lib') } else { @('--bin', $Package) }
    $artifacts = cargo test --locked --no-run --message-format=json-render-diagnostics -p $Package @selection |
        ForEach-Object { ConvertFrom-Json -InputObject $_ } |
        Where-Object { $_.reason -eq 'compiler-artifact' -and $_.profile.test -and $_.executable -and $_.target.kind -contains $Kind }
    if ($LASTEXITCODE -or @($artifacts).Count -ne 1) { throw 'Expected one test executable' }
    $exe = Join-Path $root "$Package-$Kind-$($artifacts.target.name).exe"
    Copy-Item -LiteralPath $artifacts.executable -Destination $exe -ErrorAction Stop
    if ($Package -ne 'n2n-server') {
        Copy-Item -LiteralPath 'vendor/conpty/conpty.dll','vendor/conpty/OpenConsole.exe' -Destination $root -ErrorAction Stop
    }
    & $exe @TestArgs | ForEach-Object { $_ }
    if ($LASTEXITCODE) { throw "Tests failed for $exe" }
}
```

Choose a target and pass the filter to the test executable. For example, use `Invoke-N2NRustTest -Package zoneterm -Kind bin -TestArgs 'screen::'`. Check that the filter ran at least one test.

| Change | Kind | Filter |
| --- | --- | --- |
| History, reflow, alternate screen | lib | `session::scrollback` |
| Reading position after a TUI redraw | lib | `session::viewport` |
| Pane membership, layout, drag destinations | lib | `panes::` |
| Pending PTY and output delivery | lib | `session::tests` |
| CLI discovery | lib | `cli::` |
| Client adapters, event parsing and session binding | lib | `ai::` |
| Activity detection | lib | `activity::` |
| Typography, row caching, painting | bin | `screen::` |
| Saved workspace | bin | `workspace::restore` |
| Monitor placement | bin | `placement::` |
| IME composition | bin | `workspace::input` |
| Key bindings | bin | `shortcuts::` |

For server installation in WSL, check `cargo clippy --locked -p n2n-server --target x86_64-unknown-linux-musl -- -D warnings` and run `Invoke-N2NRustTest -TestArgs 'host::server','--ignored','--test-threads=1'`.

Run `python3 tests/agy.py` and `python3 tests/claude.py` for wrapper changes from the checkout in WSL. For server library tests use `Invoke-N2NRustTest -Package n2n-server`. In WSL build with `cargo test --locked --no-run -p n2n-server --lib --message-format=json`, copy the reported test executable to `${TMPDIR:-/tmp}/zoneterm-test-$UID/n2n-server-lib-n2n_server` and run that copy. Report real CLI checks separately.

For shared changes broaden to `cargo fmt --check`, `cargo check --locked`, unfiltered runs of the relevant fixed binaries and `cargo clippy --locked --all-targets -- -D warnings` as appropriate. For documentation alone, check paths, formatting and links.

Rustfmt may skip modules declared by the adapter registry macro. From PowerShell, also run `rustfmt --edition 2024 --check (Get-ChildItem engine/src/ai/adapters/*/mod.rs).FullName` for adapter changes.

## Choose a Windows integration test

Run only the relevant ignored test, serially. The current fixtures use `Ubuntu_26`. The window and Codex tests expect a `_projects` directory in the home directory of that distribution. Check prerequisites before running. Avoid a blanket `--ignored` run because it includes real AI sessions.

- **Process cleanup** covers busy shells, shutdown during startup and process-wide handle counts.
  ```powershell
  Invoke-N2NRustTest -TestArgs 'closing_','--ignored','--test-threads=1'
  ```
- **Window behavior** requires a Windows desktop and GPU. Follow the [monitor rules](#keep-windows-on-the-users-saved-monitor) above. Check that `N2N_TEST_LIVE` is unset for ordinary focus, split, zoom and rendering coverage.
  ```powershell
  Invoke-N2NRustTest -Package zoneterm -Kind bin -TestArgs 'wsl_window_switch_and_render','--ignored','--test-threads=1'
  ```
- **Codex identity** requires an already configured CLI and trusted directory. It creates, names and resumes real sessions without sending a model prompt.
  ```powershell
  Invoke-N2NRustTest -TestArgs 'same_directory_codex_sessions_are_independent','--ignored','--test-threads=1'
  ```

When live Pi recovery and Codex handoff are in scope, set `N2N_TEST_LIVE=1` only for the window test process. This selects a different path in `src/workspace/window_test/live.rs`. It spends Pi quota on one prompt, tests hibernation and recovery, and leaves a Codex draft unsent. Run the ordinary window test separately if its coverage is needed.

For a four-pane restart, run the same window test in two separate processes. Set `N2N_TEST_RESTART_DIR` to a fresh, nonexistent direct child of the Windows temporary directory named `n2n-restart-terminal-test`. Use `N2N_TEST_LIVE=restart-save` to send one short message per client and save the layout. After the process exits, use `N2N_TEST_LIVE=restart-load` with the same directory. The pairs `codex-save`/`codex-load` and `opencode-save`/`opencode-load` do the same with two sessions of one client. This verifies pane identities, saved replies and isolated input without submitting another message, then removes the directory. Remove it yourself if the second process never runs. Keep these variables local to test commands.

## Verify the requested behavior in the running app

Build with `cargo build --release --locked`. Copy `zoneterm.exe`, `conpty.dll` and `OpenConsole.exe` from `target/release` into the verified fixed test root and launch the copy for manual tests. For manual tests of the executable, pass the [prepared profile](#keep-windows-on-the-users-saved-monitor) as `APPDATA` only to the child through `ProcessStartInfo` with `UseShellExecute = false`. WSL clients still use their existing accounts and configuration.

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

Report what actually ran, including skipped live checks. For benchmarks, follow the [performance comparison](../zoneterm-perf/SKILL.md#make-the-comparison-reproducible). When the user asks to see the latest build, close test windows and launch `& '.\target\release\zoneterm.exe'` from the normal user environment. Confirm the visible window belongs to the verified build.
