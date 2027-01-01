# AI clients

ZoneTerm works with Codex, Claude Code, Pi, Antigravity CLI (`agy`) and OpenCode. It shows what each client is doing, names its tab, resumes its session and can approve its requests. Each CLI uses its own login and configuration, which ZoneTerm leaves unchanged. For their keyboard shortcuts, see [cli-shortcuts.md](cli-shortcuts.md).

## Support by location

What works depends on the system and the login shell. An SSH host behaves like WSL if it runs Linux, and like macOS if it is a Mac. The Linux columns also apply to a Linux desktop.

| Client | Linux, Bash or zsh | macOS, zsh or Bash | Windows, PowerShell or Command Prompt |
| --- | --- | --- | --- |
| Codex, Claude Code, Antigravity | Full | Full | Full, no hibernation |
| Pi | Full | Status and auto-approval | Full, no hibernation |
| OpenCode | Full | Auto-approval and basic status | Full, no hibernation |

- **Full**: status events, session ID, restore, automatic approval and hibernation.
- **Basic status**: the icon, the title sent by the client and a status inferred from the terminal.

Other login shells, such as fish, have only the basic status. There, the auto-approval switch is off and disabled, and Settings shows **Not supported in this login shell yet**.

## Launch integration

Launch a client from the menu, or type its command in an interactive Bash or zsh login shell in WSL, on macOS or on an SSH host, or in a Windows terminal. ZoneTerm starts clients from the menu in PowerShell. ZoneTerm places adapter scripts in a private temporary directory for that terminal and removes them when it exits. Your shell startup files and AI configuration stay unchanged. When ZoneTerm launches a client, it checks the working directory before and after loading the login profile. If the selected folder is missing or the profile switches folders, the client does not start. Launches through an absolute path, `command`, another shell, or custom arguments may rely solely on terminal protocols and fallback detection.

In a Windows terminal, ZoneTerm puts a folder with programs named after the clients first on `PATH`, in PowerShell again after your profile. They start the client that your own `PATH` finds, or the one in `~/.local/bin` or `~/.opencode/bin`. An alias or function of the same name bypasses them. For a client that npm installed, they run its script directly instead of through the `.cmd` file.

OpenCode integration targets [OpenCode CLI V2](https://opencode.ai/docs/cli/) (tested with `@opencode/cli` 2.6.4). For a standard local launch ZoneTerm uses `--standalone` and adds its plugin through a process-local CLI configuration overlay. ZoneTerm hides OpenCode's shared tab strip unless a tab preference is configured. Existing plugin entries are retained. If the overlay cannot be merged safely, ZoneTerm skips the plugin and session tracking is unavailable. Startup recovery checks the exact `ses_` key in the default local database before using `--session`. It excludes child sessions, remote workspaces and archived records.

## Automatic approval

At the first start, ZoneTerm asks whether AI clients may act without asking, and opens no terminal before the answer. The answer applies to every client without a saved choice. Choices saved by an earlier version are kept, and ZoneTerm asks only about the other clients. If you close the dialog, automatic approval stays off and ZoneTerm asks again at the next start.

**Settings → AI Agents → Auto-approve** has a separate switch for each CLI. When a CLI is missing, its switch is disabled and shown as off. Select **Install** to run the official installer in WSL, on macOS or on the SSH host. On this PC, install the client yourself and select **Recheck**. Pi uses the standalone release and OpenCode receives a local binary through its installer. Both archives are checked against the publisher's SHA-256 checksums. ZoneTerm checks for the executable again before enabling the switch. The saved preference survives a missing CLI or failed installation. Each terminal retains the policy it started with, including after hibernation. After changing it, start the AI client in a new terminal. Turning a switch off leaves approval decisions to the CLI's own rules. ZoneTerm leaves CLI configuration files unchanged. It applies to plain launches and simple resume or continue commands. Other arguments generally run the CLI unchanged. An explicit Claude `--settings` argument also takes precedence over ZoneTerm's auto-approval switch.

**Use automatic approval only in trusted directories and sessions.** Codex bypasses approvals and sandboxing. Claude Code and agy skip tool permission prompts. OpenCode uses `--auto` and respects explicit denials. Clients may execute commands, delete files, or access content outside the workspace without asking. Explicit permission modes take precedence. Operating system permissions, account sign-in requirements, and organization policies still apply.

Pi has no universal auto-approval flag. ZoneTerm's temporary extension handles confirmation and selection dialogs marked `blockedKind: "permission"`, choosing a recognizable one-time approval, and the official `permission-gate` example. Ordinary questions and unrecognized third-party dialogs still require a manual response.

## Status

AI sessions show status icons in the sidebar and on tabs. A gray dot means idle and a green dot means working. An orange warning triangle means the client needs input, a blue check means the turn is complete and a red circled cross means it failed. A moon marks a sleeping session.

Each terminal processes its own events. ZoneTerm uses status events from the client when available. Otherwise, it infers status from the terminal title, bell, keyboard input, and current terminal grid. The OSC 633 command-end marker from shell integration clears the foreground AI state. Detection can vary with CLI versions, launch arguments, and terminal multiplexers.

| CLI | Event source |
| --- | --- |
| Codex | [OSC 7501](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/tui/src/terminal_program_status.rs) reports running, blocked, completed, and failed states. ZoneTerm checks [thread write locks](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/rollout/src/writer_lock.rs#L45-L83) against the foreground PID and can validate the thread UUID from [OSC 7577](https://github.com/openai/codex/pull/66383). |
| Claude Code | ZoneTerm uses `--plugin-dir` to attach temporary [hooks](https://code.claude.com/docs/en/hooks) for this launch. They report prompt submissions, permission requests, stops, failures, and other events. |
| Pi | ZoneTerm loads a temporary [extension](https://docs.pi.dev/latest/extensions) with `--extension`. It uses `agent_settled` to detect completion and displays the Pi session name when available. For unnamed sessions, it takes up to 48 characters from the first line of the first eligible user message on the current branch. Use `/name` to rename the session. |
| agy | On a normal launch or when resuming by ID, ZoneTerm reads the current session's `conversation_title` from [status line JSON](https://antigravity.google/docs/cli/statusline/). If you have a custom `statusLine`, ZoneTerm uses the `title` channel. If you customized both, ZoneTerm passes temporary settings through an anonymous pipe for this launch. It forwards the original input to your window title command and preserves the command's output and exit code. The agy configuration file stays unchanged. |
| OpenCode | A temporary V2 TUI plugin observes the selected session, title, busy state, pending input and outcome. Only signed reports from this terminal can bind a session. The aggregate OSC 7501 status can include other tabs and is ignored. |

### Codex session IDs

On Codex versions that support `--no-daemon`, each terminal runs its own Codex instance when you launch `codex`, `codex resume`, or `codex fork` from the menu or an interactive shell that ZoneTerm supports. These terminals may be absent from the shared service's live list. `command codex` preserves the original launch behavior, which can prevent ID detection.

ZoneTerm matches only thread locks held by this terminal's foreground process. On macOS and in Windows terminals, where it cannot list the owners of locks, it matches the lock files that process has open. It never guesses from directory names or timestamps. An existing trusted Codex hook can forward `SessionStart` or `UserPromptSubmit` JSON to `"$N2N_DIR/event" codex` in the same terminal, except in a Windows terminal. ZoneTerm does not install Codex hooks or trust them automatically. If several threads hold locks and no reliable signal identifies one, ZoneTerm leaves the ID blank. It clears the binding when the client exits and never executes commands embedded in resume messages.

## Titles and icons

Manual names take precedence in the sidebar and tabs. If no manual name is set, ZoneTerm uses a Pi, agy or OpenCode title that matches the current terminal and session ID. Otherwise, it uses the title sent by the terminal application (OSC 0 or 2). Automatic titles may appear only after the first turn. A short Pi title can include part of your prompt and is saved in the local AI history index. Keep sensitive information out of the first line.

Each sidebar and tab icon follows the foreground application in its own terminal. On a location with n2n-server, each terminal starts a monitor from it that exits with the shell. It checks the foreground process group and the shell's current directory every 350 milliseconds. It checks the program name less often while a recognized AI process group stays the same. In a Windows terminal, the program that starts a client reports it, and the prompt reports the directory. Once ZoneTerm detects a directory change, new terminals, right-hand splits, and the directory picker use the new path.

Codex, Claude Code, Pi, Antigravity CLI (`agy`) and OpenCode each have a distinct icon. The shell icon `>_` returns when the application exits or you switch back to the shell. Until the application sends a title, ZoneTerm displays its name. Manual names always take precedence. Detection may fail if you run the program indirectly through a multiplexer such as tmux. No shell configuration changes are required.

## Tasks and notifications

**AI Activity** below Explorer groups agents across workspaces. Select a row to focus its terminal. The timer shows how long a client has been running or waiting. Pi and Claude Code can include a short first-line reply preview in a signed completion event. ZoneTerm keeps the preview in memory and excludes it from saved layouts, history and notifications. Other clients show their session title. Sleeping sessions have their own group. A collapsed workspace shows one status icon, prioritizing waiting, failed, running, completed and idle clients in that order.

The title bar shows counts for working, completed and failed turns. Click a count to choose a terminal. The **Needs input** button appears at the right while a client is waiting. Click it to focus the only waiting terminal or choose from a list ordered by wait time. The title bar shows labels for **Needs input** and **Failed** when space permits. Hover over an icon to see the status and count. When a signed Claude Code permission request includes an explicit AskUserQuestion prompt, ZoneTerm shows the first line of its first question in memory only. Otherwise the list shows the terminal title. The bell at the right end of the status bar opens the latest 100 notifications for this window.

| Action | How |
| --- | --- |
| Visit completed AI tasks | Press F8 to cycle through completed turns across workspaces in this window, newest first. Visiting a task does not clear its completion status. |
| Visit AI tasks awaiting input | Press F9 or use the arrow in **AI Activity** to cycle through clients waiting for input in this window, longest wait first. Failed turns have a separate list. |

System notifications are off by default. Enable **Settings → AI Agents → Windows notifications** (**System notifications** on macOS and Linux) for banners when a background AI finishes, waits for approval, or fails. You can mute banners by directory with the bell icons in the notification center. The in-app notification center keeps recording events even when banners are off.

## Sessions

### Resume in the same tab

After a detected AI client exits, use **Resume** or **New chat** in the terminal. Dismissing the prompt keeps the actions in the tab menu as **Resume AI Session** and **New AI Session**. Resume requires a trusted session ID and checks the saved session before launching. If the session is already open, ZoneTerm selects that terminal. A new launch uses the original directory and leaves the shell and any unsent input intact. Exiting the client returns to that shell. Repeated resumes keep the client's approval restrictions even if the underlying shell allows automatic approval.

### Restore on startup

**Settings → AI Agents → Restore AI sessions on startup** is on by default. ZoneTerm saves the client, exact session ID and approval choice with each eligible tab. It checks the CLI's local records in the original directory on that host before resuming Codex, Claude Code, Pi, agy or OpenCode. Visible panes resume first. Hidden tabs wait until you show them. Turning the option off opens plain shells on the next launch.

Missing clients, invalid or duplicate references and unverified records fall back to a shell. If an SSH host cannot be reached, ZoneTerm keeps the session for the next login. If the records cannot be read in time in another location, it checks once more, then keeps the session and offers **Retry**. Custom storage paths may prevent verification. ZoneTerm never guesses the most recent conversation in a directory. It does not save chat text in the layout, replay shell commands, submit prompts or restore running processes, unsent drafts or terminal scrollback. A stricter approval choice takes precedence. For a client started manually from the shell, ZoneTerm does not add automatic approval on resume.

### AI history

**File → AI History** lists the sessions that ZoneTerm has identified in the current location, including closed ones, grouped by project. Search by title, path, CLI, or ID. ZoneTerm switches to an existing terminal if possible. Otherwise, it asks the corresponding CLI to resume the session by ID. The `ai-history.json` index stores only the location, workspace root, working directory, title, client, session ID and approval choice. Conversation content stays out of the index. Resuming a session depends on the CLI's own saved records and uses automatic approval only if ZoneTerm last ran the session with it and the setting is still on. Sessions saved by version 0.4.0 or earlier resume without it.

**Settings → AI Agents → AI history size** limits the index to 500, 1000 (the default) or 5000 sessions for each location, or removes the limit. When the index is above the limit, its next change removes the sessions that were used least recently. Sessions of open and hibernated terminals and those in saved layouts stay. Removed sessions no longer appear in AI History, but the CLI's own records remain.

### Hibernation

**Settings → AI Agents → Hibernate AI** is off by default. When enabled, only hidden AI terminals launched directly by ZoneTerm qualify. Each must have received an explicit completion event and remained idle for at least 30 minutes. ZoneTerm verifies the local session record, launcher process, foreground application, and child processes through n2n-server. It keeps the terminal running if it finds unsent input or a tool subprocess, or if verification fails. Select a tab marked with a moon to resume the session. Hibernation discards the original terminal scrollback. Programs started manually from a shell are exempt, and so are all clients in Windows terminals.

## Usage limits

The [lines in the title bar](user-guide.md#usage-limits) show the limits of Claude Code, Codex and Antigravity CLI on macOS, Linux, WSL and connected SSH hosts. Pi and OpenCode have none.

## Hand off text to another client

Select text and choose **Edit → Hand Off Selection to AI** to preview it. Choose and launch the target client, then confirm to place the text in its input field. ZoneTerm checks that the same client and conversation are still ready for bracketed paste when you confirm. You press Enter yourself after either a drop or a handoff.
