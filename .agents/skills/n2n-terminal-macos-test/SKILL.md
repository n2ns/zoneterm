---
name: n2n-terminal-macos-test
description: Test N2N Terminal on a local or remote Mac, including Mac mini M4. Run native Rust tests, exercise GPUI in the logged-in desktop session and diagnose missing window results over SSH.
---

# Test N2N Terminal on macOS

## Select the source and checks

Confirm the requested Mac with `sysctl -n machdep.cpu.brand_string` and `sw_vers -productVersion`. Check the [Mac prerequisites](../../../docs/macos.md#building-and-testing-on-the-mac) and [client checks](../../../AGENTS.md#verification). Record the tested revision and any uncommitted changes included.

For a committed revision, a clean checkout at that revision or a verified `git archive` in a private Mac temporary directory works. Preserve existing edits on the Mac. When testing uncommitted work, include changed and new files and account for deletions. If testing an older revision without this skill, copy just [window.sh](scripts/window.sh) separately and invoke it from the source root.

Run the relevant checks from that root on the Mac. These commands leave live AI clients out of the test run.

```sh
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:$PATH"
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked -p n2n-terminal -- --test-threads=1
cargo test --locked -p n2n-server -- --test-threads=1
cargo test --locked -p n2n-terminal --lib -- --ignored --test-threads=1 --skip claude_test --skip codex_test
```

For workspace-wide checks use `cargo test --locked --workspace --no-fail-fast -- --test-threads=1`. Report this result separately. Cargo can unify dependency features across packages. If a server test fails only here, compare `cargo tree --locked --workspace -e features -i serde_json` with `cargo tree --locked -p n2n-server -e features -i serde_json` for JSON ordering issues. [build.rs](../../../build.rs) builds the embedded helper separately.

## Run native windows

Run one [case](../../../src/workspace/window_test/cases.rs) by name or omit the name for the suite. Run them serially. On a smaller display, `projects` exercises the adaptive viewport.

```sh
sh .agents/skills/n2n-terminal-macos-test/scripts/window.sh projects
sh .agents/skills/n2n-terminal-macos-test/scripts/window.sh
```

The script builds the debug `window-test` binary and runs it on the main thread in Aqua. From SSH it uses noninteractive `sudo` and `launchctl asuser` to enter the console user's session. It clears live and restart selectors, keeps the display awake for the run and checks both exit status and completion markers. A single case prints `N2N_WINDOW_CASE_COMPLETE`. The suite prints `(completed=true)` for each case. The ordinary tests use a private text clipboard and simulated notification clicks. [Live tests](../../../docs/development.md#live-ai-tests) require separate scope.

## Diagnose a missing result

- Compare `id -u` with `stat -f %u /dev/console`. For the same user, check `launchctl managername` inside the session used to run the test. An SSH shell can report `Background` while the desktop reports `Aqua`.
- Treat a lock flag from `ioreg` as a clue. Check the desktop session and attempt the requested case before concluding that drawing is blocked. If a case stalls, check its last step, display availability and current lock state. Ask for an unlock only when the desktop actually needs it. Do not change lock settings.
- Rerun a failing case alone. Report its source location, any missing completion marker and the result of the retry. Distinguish a build or session failure from a failed assertion. Finish by verifying that test processes exited and removing only this run's temporary files.
