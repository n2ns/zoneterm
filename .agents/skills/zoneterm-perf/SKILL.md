---
name: zoneterm-perf
description: Profile and optimize ZoneTerm CPU, private memory, rendering work, grid lock contention and input or switching latency. Use for performance regressions, high-output workloads and comparisons between builds.
---

# Performance investigation

## Make the comparison reproducible

Use [the build and test workflow](../zoneterm-test/SKILL.md) for setup. Compare release builds one at a time on the same monitor, with matching DPI, window size, fonts, pane count, history depth and output rate. Record the build, warm-up and sampling interval. Separate idle switching, sustained output and the first activation of a cold tab.

- For CPU, divide process CPU time by elapsed time and state whether the result is normalized across logical processors. Keep Windows client and WSL workloads separate.
- For memory, compare private bytes and working set separately at the same lifecycle points. Include the post-idle reading when investigating retained memory.
- For switching, identify the start and end events. A handler returning, a frame painting and visible input echo measure different delays. Give sample counts and report the median and tail when enough observations exist.

## Locate the cost

| Symptom | Trace |
| --- | --- |
| Slow switches or output bursts | Compare `State::record` and `Session::take_update` in `engine/src/session.rs` with `OutputFrame` in `src/workspace/updates.rs`. Hidden plain shells coalesce wakeups while parsing continues. Keep AI status and exit signals timely. |
| High multi-pane CPU | In `src/screen.rs`, count captures, rows laid out and paints separately. An unchanged row can skip layout and still be painted. Check cache invalidation across focus, DPI, palette and font changes. |
| Stalls under continuous writes | Inspect the compatible-frame reuse path in `paint`. It defers once on contention, then acquires the grid fairly. Repeated deferral can starve display updates. |
| Rising memory | In `src/workspace/hibernate.rs` and `src/tabs/idle.rs`, distinguish frame eviction and cancellable history compaction from replacing an AI process through hibernation. Compare like-for-like live terminal counts. |

Repeat the original workload after each change. Check history retention, output tail, active input and status delivery where affected. Report regressions alongside gains. Reducing history or suspending active sessions changes the workload.
