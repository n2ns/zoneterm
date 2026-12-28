---
name: zoneterm-ai
description: Implement or diagnose ZoneTerm integrations for Codex, Claude Code, Pi, agy and OpenCode. Use for CLI discovery, launch policy, foreground identity, AI status, session titles, handoff and recovery.
---

# AI CLI integration

Register a client once in `engine/src/ai/adapters/mod.rs`. The macro in `engine/src/ai/registry.rs` generates the client list and static dispatch. Each adapter owns its launch options, resume arguments and status rules. The saved-record verifiers are in `server/src/session.rs`, and events from client hooks pass through `server/src/event.rs`. Declare its store overrides once in `LaunchSpec.store_env`. Both verification and the login shell use that list. Add the command to `CLIENTS` in `protocol/src/reports.rs`, which tests in the engine and n2n-server compare with their own code. Keep the registry order stable for settings and menus.

Separate a missing launcher from a missing event. Check the login-shell probe in `engine/src/cli.rs` for the former. For the latter, trace `engine/src/ai/launch.rs` and `engine/src/foreground.sh`. Keep the compiled bridge in the child environment and user data in positional arguments. A direct executable path can bypass the Bash or zsh wrapper. Bash and zsh run the same wrappers, so test changes in both. PowerShell and the Command Prompt run `server/src/client.rs` instead, which has the same rules. `server/src/client/shell_test.rs` compares the two. [ai-clients.md](../../../docs/ai-clients.md#support-by-location) lists what works on each system.

## Locate the signal

| Client | First evidence to inspect |
| --- | --- |
| Codex | OSC 7501 reports status. For identity, trace the foreground lock owner in `server/src/monitor.rs` and validated resume signals in `engine/src/ai/adapters/codex/identity.rs`. Keep the PTY token out of arguments and logs. |
| Claude Code | Check the temporary plugin in `engine/src/ai/adapters/claude/hooks.json` and event forwarding in `server/src/event.rs`. `engine/src/ai/adapters/claude/rules.rs` turns approvals, prompts and dialogs into a status. |
| Pi | Follow the extension in `engine/src/ai/adapters/pi/pi.ts`. Distinguish an explicit session name from the current branch's first eligible user message. |
| agy | Inspect `engine/src/ai/adapters/agy/agy.sh` for custom status and title commands. When forwarding a user's title command, preserve its input, output and exit status. |
| OpenCode | Follow the signed plugin in `engine/src/ai/adapters/opencode/tui.ts` and the configuration overlay in `server/src/opencode.rs`. Its aggregate OSC 7501 status can include other tabs and is ignored. |

## Resolve competing events

- Follow private OSC dispatch in the VTE parser through Alacritty to `engine/src/session.rs` and `engine/src/ai/protocol.rs`. Keep foreground titles and native events in stream order across partial reads and synchronized frames.
- Follow `native_event` in `engine/src/ai/activity.rs` for the active turn. Check the client and session ID on late events, especially after resume or switching CLIs in one shell. For fallback detection, inspect the live grid footer even when the user is reading history.
- Distinguish approval, cancellation, failure, retry and completion. Silence and a shell command ending do not prove success. A draft can arrive before the previous turn's final event.

## Protect user intent

Keep `LaunchPolicy` scoped to newly created terminals and preserve explicit CLI permission options. For hibernation, recheck the candidate after asynchronous work in `src/workspace/hibernate.rs`. For handoff, leave the destination draft unsent until the user submits it.

Use the [test guide](../zoneterm-test/SKILL.md) to distinguish parser coverage, wrapper fixtures and real client behavior.
