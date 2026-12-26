---
name: zoneterm-dev
description: Implement ZoneTerm engine and architecture changes involving WSL startup, ConPTY I/O, scrollback, shutdown or saved workspace state. Use for cross-module ownership decisions and terminal lifecycle bugs.
---

# Terminal engine and workspace state

Trace one terminal through the affected boundary below. Keep state with its owner and pass the smallest update across the boundary.

## Launch and close

1. Check the distribution and Linux directory passed through `engine/src/host.rs` (implemented in `engine/src/host/wsl.rs`, and in `engine/src/host/windows.rs` for PowerShell and the Command Prompt). Preserve argument boundaries for spaces and Unicode. Background queries use `command`, while interactive sessions build on `shell`.
2. Follow `Session::start` and `connect` in `engine/src/session.rs`. Input may arrive while the endpoint is starting. Apply the latest pending size before flushing queued input. A closed endpoint must never become ready again.
3. For a failed connection, check both the error update and the wake that delivers it. For an early close, trace the per-session job and ConPTY destruction order. ConPTY can wait for blocked output while its writer is alive.

## Output and scrollback

Check whether bytes reached the grid before changing redraw code. Distinguish ordinary history reflow from a TUI clearing and replaying the screen. Only the latter needs the temporary text anchor in `engine/src/session/viewport.rs`. Explicit navigation invalidates that anchor.

## Restore a workspace

Follow `Snapshot::prepare` in `src/workspace/restore.rs`. Validate the whole layout before launching shells and remap references consistently when IDs change. If a launch fails, keep the tabs that opened and avoid installing a partial pane mapping. Window bounds and monitor selection belong to `src/placement.rs`.

Select the affected [regression checks](../zoneterm-test/SKILL.md) for startup, resize, exit or restore.
