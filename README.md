# N2N Terminal

N2N Terminal is a Windows terminal for running PowerShell, the Command Prompt, WSL shells and terminals on SSH hosts in one window. It uses Rust, GPUI, and `alacritty_terminal`. Each WSL session starts its own `wsl.exe` process through the ConPTY bundled in `vendor/conpty`, which passes OSC replies such as clipboard and color reports to applications. Each workspace has a root directory and its own tabs, selected terminal and pane layout. The main area supports side-by-side panes, stacked panes, and a 2×2 grid.

## Getting started

Run `n2n-terminal.exe` to open WSL's default distribution, or Windows itself if WSL has none. It starts in the directory you last used in that distribution, or in your home directory if that directory no longer exists or you have none yet. To choose a different location, pass the distribution name followed by the Linux starting directory.

```powershell
& '.\target\release\n2n-terminal.exe' 'Ubuntu_26' '/home/user/_projects'
```

To start in a Windows folder, pass `windows:local` and the folder:

```powershell
& '.\target\release\n2n-terminal.exe' 'windows:local' 'D:\projects'
```

### Choose where a terminal runs

This PC (Windows), WSL and each SSH host are locations. They have the same names and icons everywhere in the window:

- **Start page.** Without an open terminal, the window shows a card for each location. Click **New Terminal** and choose the directory to start in. The folder picker opens at the last used one. An SSH host you are not connected to shows **Connect** instead. Beside the cards, or below them in a narrow window, are up to eight recent directories of all locations, pinned ones first. Click one to open a terminal in it. Point at a directory and click its **×** to remove it from the list. The **×** on the card of an SSH host removes the host with its directories from the page. Your SSH configuration and `known_hosts` stay as they are, and **Connect to SSH Host** brings the host back.
- **Sidebar.** Workspaces are grouped by location once you use more than one. A dot beside an SSH host shows whether it is connected.
- **+ menu.** The upper part starts a terminal in the workspace. The lower part starts one in another location, in a directory that you choose first, or connects to an SSH host.

The start page lists SSH hosts that you have used before and that are still in your SSH configuration. N2N logs in to a host only when you open it.

### Windows terminals

A terminal on this PC runs PowerShell, in version 7 if `pwsh.exe` is on `PATH`, or the Command Prompt. The **+** menu offers both. N2N asks which one to start until you choose a default in **Settings → General → New Terminal**. N2N follows `cd` in both shells, and the directory picker, **Explorer** and file preview work with Windows folders. Saved layouts start the same shells again. AI clients started in a Windows terminal run as ordinary programs: N2N does not show their status or restore their sessions yet. Closing the terminal ends the programs in it. Programs it opened in a window of their own, such as an editor, keep running.

The search box shows the active terminal's current directory, including changes made with `cd`. Click the box to search terminals and directories. Click the copy button at its right edge to copy the full path, even when the beginning is hidden. The arrows before it cycle through workspaces in sidebar order, restoring each workspace's selected terminal and pane layout.

### Open a directory

Click **+** in the **Workspace** header or choose **File → Open Folder** to browse directories in the current location. To browse another one, click its name at the left of the address bar. For SSH hosts, see [Connect to an SSH host](#connect-to-an-ssh-host).

- The left pane lists the 12 most recently opened directories in this location. Click one to navigate to it.
- Click a directory once to enter it. Press **Backspace** to go up one level. Use the up and down arrows to select a directory and the right arrow to enter it.
- Names use case-insensitive natural sorting, so `project2` precedes `Project10`. Dot directories are hidden by default. The eye button and **Settings → General → Show hidden files and folders** share the same preference. Folders that Git ignores are hidden too, until you turn on **Show files and folders ignored by Git**. Inside an ignored folder everything is listed.
- Drag the lower-right corner to resize the picker. The list of SSH hosts and the AI handoff share its size and can be resized the same way. N2N remembers the size across restarts and temporarily fits it to smaller windows.
- Press **Enter** to open the selected directory, or the current directory if nothing is selected. N2N switches to the existing workspace for that path or opens a new one with the default terminal type below. Other workspaces keep running.
- Press **Esc** to cancel without creating a terminal.

In **Settings → General → New Terminal**, choose **Always ask**, a shell, or a detected AI client. Each workspace can follow the global choice or override it. The choice applies to new workspaces, new panes, directories chosen in search or the recent folders, terminal **+** buttons, **File → New Terminal** and Ctrl+N (Cmd+N on macOS). Right-click a terminal **+** to choose once. If the preferred CLI is unavailable, the picker opens without changing your preference. The Workspace header **+** still opens the directory picker.

Click **+** beside a workspace directory to open a shell or start Codex, Claude Code, Pi, Antigravity (`agy`), or OpenCode (`opencode`) in that directory. Canceling the menu leaves the active workspace unchanged. When the AI client exits, you return to the shell. Running `cd` changes the directory inherited by Ctrl+N and new splits. The terminal stays in the same workspace.

You can also run an installed CLI such as `claude` or `codex` in the selected terminal. Each CLI uses its existing WSL login and configuration.

**Settings → General → Windows system command integration** is on by default. With WSL interop enabled, N2N appends missing directories to `PATH` in this order: `/mnt/c/Windows`, `/mnt/c/Windows/System32` and `/mnt/c/Windows/System32/WindowsPowerShell/v1.0`. Paths that resolve to the same directory count as present.

N2N checks once after Bash or zsh loads its startup files, before the first prompt or a direct AI launch or restore. Bash in POSIX mode keeps its own `ENV` file. Interactive zsh uses `sched` so global and user startup files see the user's `ZDOTDIR`. Shells without integration hooks and minimal zsh builds without `sched` get the extra directories before startup files run, so those files can override the change.

N2N leaves prompt commands and hooks untouched. Changing `PATH` at the prompt keeps your changes. N2N's AI wrappers also check their own local `PATH` when invoked. Existing terminals, WSL settings and shell startup files stay unchanged.

### Connect to an SSH host

Choose **File → Connect to SSH Host** to list the hosts in `~/.ssh/config`, including files it includes. Names on one `Host` line that has a `HostName` share an entry, and code hosting sites such as `github.com` are left out. Pick one to connect, then choose a folder on it. The folder opens as a workspace in the same window, next to those of WSL and other hosts. The status bar shows the location of the selected workspace.

In the folder picker, click the name at the left of the address bar to list every location. Pick one to browse it. A connected host needs no other login. Pick **Connect to SSH Host…** to connect to another host.

You can also pass `ssh:` and the host name to the program. It connects and asks for a folder, unless you add an absolute path:

```powershell
& '.\target\release\n2n-terminal.exe' 'ssh:my-server' '/srv/app'
```

N2N connects by itself and runs the installed `ssh -G` only to read the configuration for the host. It uses the host name, port, user, identity files, agent, `known_hosts`, `StrictHostKeyChecking`, `HashKnownHosts` and `RevokedHostKeys` settings. A list of revoked keys must be a text file, because N2N does not read the binary format of `ssh-keygen -k`. `ProxyJump` and `ProxyCommand` are not supported yet.

- **First connection.** N2N shows the fingerprint of the server's key. Compare it with the one from the host's administrator before you trust it. N2N then records the key in `known_hosts`.
- **Changed key.** A reinstalled server has a new key. N2N shows the old and the new fingerprint, and you decide whether to update the key or cancel. No password is sent before that. **Update Key and Connect** replaces the old key of this host in `known_hosts`, keeps the records of other hosts and goes on with the login. N2N refuses a changed key if it is revoked, if `StrictHostKeyChecking` is `yes`, or if the old key is in a file of the system, which N2N does not edit.
- **Login.** N2N tries the SSH agent and your identity files, then asks for a password or a verification code when the server wants one. Each question names its host. It keeps passwords in memory until the window closes and never saves them. Questions that the server asks itself, such as a verification code, come again with every login.
- **Lost connection.** The last output stays readable. Click **Reconnect** in any disconnected terminal to log in once and start a new shell in each disconnected terminal of that host. Other hosts are not affected. When session restore is on, a terminal whose AI client was running resumes the same session instead. N2N does not run earlier commands again.

- **Next start.** The saved layout includes SSH workspaces. N2N logs in to a host when you first show one of its terminals, not before.

On hosts that run x86-64 Linux and on Macs with Apple silicon, N2N also browses folders, previews files, follows `cd`, detects and installs AI clients, shows their status and restores their sessions, as with WSL. The status and restore of Pi, Antigravity and OpenCode need Bash as the login shell. In zsh, which is the default on a Mac, they work for Claude and Codex only. For this, N2N copies a helper of about 4 MB to `~/.n2n-server` on the host at the first login. The helper runs as your user and only while N2N is connected. If the host has another system, or the copy fails, terminals open as plain shells without these features, in the home directory or a folder you used before. The copy may take two minutes, which needs an upload speed of about 16 KB/s. On a slower link, a terminal with a saved AI session stays disconnected.

The AI settings, including automatic approval, apply to SSH hosts too. Dropped files work only with local shells for now.

### Keyboard shortcuts

Open **Settings → Shortcuts** to search by Chinese or English action name, current shortcut, or default shortcut. Click a binding or **Unbound**, then press the new key combination to save it. Press **Esc** to cancel recording.

On Windows, Ctrl+O and Ctrl+P go to the foreground terminal by default. You can assign shortcuts to **Open Folder** and **Search Terminals and Folders** in Settings.

You can use F1–F12 alone, Ctrl or Alt with one other key, or Shift with a function or navigation key. If a shortcut conflicts with an existing binding, N2N keeps the original binding. You can clear individual shortcuts or restore their defaults. You can reassign **Full Screen**, but you must keep a shortcut for exiting full screen.

Select **Reset all** and then **Confirm reset** to reset every shortcut, including actions hidden by the search filter. Other settings stay unchanged. N2N handles bound keys first and passes Tab on its own to the terminal.

### Terminal and workspace controls

| Action | Default shortcut or mouse control |
| --- | --- |
| Create a terminal in the current working directory | Press Ctrl+N or choose **File → New Terminal**. N2N reuses the lowest available number and inserts the terminal in numerical order within its directory. In a manually reordered group, it appends the terminal to the end. Pinned items stay at the top. |
| Switch sidebar views | New profiles start with a narrow activity bar. Select **Workspace**, **Explorer** or **AI Activity** to open a panel. Select the active icon again to collapse it. The panels and Settings share one saved width. **Pane Layout** and **Settings** stay at the bottom of the bar. |
| Browse the workspace | **Explorer** lists folders first, then files. Click a folder to expand or collapse it. Click **+** in the header or beside a folder to start the selected terminal type in that directory. The other header controls go up, refresh or collapse all branches. **Show hidden files and folders** also controls dot files in this view, and **Show files and folders ignored by Git** the ignored ones. |
| Preview a file | Click a file in **Explorer** to fill the pane area with a read-only preview. Terminals keep running. Drag the scrollbar on the right to move through a long file. Press Esc or click **×** to return to the same layout. |
| Reference a file | Right-click a file and choose **Send to Active Terminal**. This closes the preview and inserts its absolute path into the current draft. Press Enter yourself when ready. |
| List all terminals | Click the terminal count at the bottom right to see terminals grouped by workspace, even when the sidebar is collapsed. Click a terminal to switch to it. |
| Search terminals and directories | Click the search box at the top or choose **View → Search Terminals and Folders**. Search by terminal name, CLI name, or path. Use the up and down arrows to select a result. Press Enter to switch to a terminal or create one in the selected directory. Press Esc to cancel. |
| Toggle full screen | Press F11 to fill the current display with terminal tabs and panes. The title bar, sidebar and Windows taskbar disappear. The status bar stays visible. Move the pointer to the top edge for the title bar or the left edge for the expanded sidebar. Both appear over the terminals and hide when the pointer leaves. Press F11 again or choose **View → Exit Full Screen** to restore the previous window and sidebar state. |
| Collapse a directory | Click the arrow next to its name. Each directory keeps its collapsed state when you toggle the sidebar. Its terminals continue running. Switching to a terminal in the group expands it automatically. |
| Switch workspaces | Click a workspace name, or use Ctrl+1 through Ctrl+9 in sidebar order. Selecting a terminal in another workspace switches layouts and focuses that terminal. Background shells keep processing output without painting hidden panes. |
| Start a terminal at the root | Click **+** on the workspace row in the expanded sidebar. |
| Reopen a terminal | Closing the last tab leaves an empty workspace. Selecting its name keeps it empty. Use the folder's **+** to launch at its root or press Ctrl+N to open a terminal at the last working directory. The start page also lists up to eight recent folders with pinned ones first. |
| Close a workspace | Hover over its row and click **×**. Confirm to close all terminals in that workspace, including pinned tabs. Empty workspaces close immediately. |
| Split a pane | Click the split icon to move the selected tab to the right half of its pane, keeping the other tabs on the left. If the pane has only one tab, a new terminal of the default type opens on the right in its working directory. Use **… → New Terminal to the Right** or **New Terminal Below** to always start a new terminal. Drag the divider to resize just that pair. |
| Show tab actions | Click **…** at the right of the pane for the selected tab, or right-click a specific tab. Narrow panes move controls into this menu. |
| Arrange panes | Use the layout button just above Settings at the bottom of the sidebar or the **View** menu to choose side-by-side panes, stacked panes, or a 2×2 grid. N2N opens terminals in the current directory as needed to reach two or four visible panes. They all use the default terminal type, and **Always ask** asks once. With more than four panes, the grid adds rows of two. Drag a divider to adjust width or height. Double-click a tab to maximize or restore its pane. |
| Change appearance | Click the gear on the activity bar or choose **File → Settings**. Settings categories replace the current sidebar panel. Use Back, Esc or the gear to return to the previous view with its width and visibility preserved. Click **Workspace** or **Explorer** to return directly to that view. Full screen resumes auto-hide when you leave Settings. |
| Choose a project theme | In **Settings → General → Theme scope**, choose **Workspace** to configure the workspace root. Choose **App** to style the title bar, menus, sidebar, status bar and settings independently. |
| Change fonts | Open **Settings → Fonts**. Choose the family and size for the interface (10–20 px), sidebars (10–24 px), tab labels (10–24 px), and terminal text (9–40 px) independently. New profiles start at 16, 16, 15 and 18 px respectively. Existing font choices and sizes are preserved. **Reset** restores only the selected row. The sidebar choice applies to the workspace, settings navigation, and the recent folders in the folder picker. |
| Adjust terminal line height | In **Settings → Fonts**, use the line height controls below the terminal font. The two-line preview shows the spacing. Choose 100% for the original grid height or increase it in 5% steps up to 140%. The default is 105%. |
| Change the file preview font | In **Settings → Fonts → File preview**, choose a family and size (9–40 px, default Cascadia Mono at 16 px) for text, code, JSON, inline code and Markdown code blocks. |
| Change the Markdown font | In **Settings → Fonts → Markdown body**, choose a family and size (9–40 px, default Segoe UI at 16 px) for prose and lists. Headings scale with the body text. |
| Change interface language | Under **Settings → General → Language**, choose **Follow system** (default), **简体中文**, or **English**. The system option uses Simplified Chinese for any Chinese Windows display language and English otherwise. Changes apply immediately. Explicit choices persist across launches. Terminal output, AI conversations, and custom names stay unchanged. |
| Change terminal colors | In **Settings → General → Theme scope**, choose **Terminals** to set the default. To change just one terminal, right-click its tab or sidebar entry and choose **Terminal Theme…**. Each terminal's theme applies to its tab and contents. Each split's toolbar follows the tab selected in that split. |
| Zoom terminal text | Hold Ctrl and scroll the mouse wheel inside a terminal to change the font size in all terminals. |
| Browse directories | Click **+** in the **Workspace** header or choose **File → Open Folder**. |
| Switch terminals | Ctrl+Tab cycles through terminals in the current workspace. The shell or AI client receives Tab and Shift+Tab. |
| Add a tab to a pane | Click **+** at the top right of the pane to use the selected terminal type. Each pane remembers its selected tab. |
| Move a tab | Drag a tab to a tab bar to reorder it or merge it into another pane. Drag it onto the terminal content to split it out or move a pane. A green border previews the destination. Press Esc to cancel. |
| Change focus | Click a terminal in the sidebar to focus its pane. Other panes keep their selected tabs. |
| Maximize or restore a pane | In a split layout, double-click a tab or the empty space in its tab bar to maximize that pane. Double-click again to restore the original layout. The four corners button also toggles this view. |
| Collapse a pane | Choose **… → Collapse Pane** to merge its tabs into an adjacent pane. All terminals keep running. |
| Pin a tab | Right-click a tab or a sidebar entry and choose **Pin Tab**. Pinned tabs stay at the top in this window and survive **Close Other Unpinned Terminals**. |
| Rename or reorder terminals | Double-click a terminal name in the sidebar or right-click and choose **Rename**. Ctrl+U clears the field. Confirm an empty name to restore the automatic title. Drag terminals within a directory to reorder them. |
| Open a URL | Ctrl+click an HTTP or HTTPS link in terminal output to open it in your default browser. |
| Paste | Right-click a terminal or press Shift+Insert. The rename field also accepts Ctrl+V. Right-click also pastes while the terminal application captures mouse input, so the application does not receive it. |
| Select text | Drag to select text, double-click to select a word, or triple-click to select a line. Releasing the mouse copies the selection to the clipboard. When the terminal application captures mouse input, it handles selection and copying itself. Hold Shift to select in N2N instead, which does not copy. |
| Clipboard from applications | Applications can copy to and read the Windows clipboard with OSC 52. Any program running in a terminal can read the clipboard this way, except on SSH hosts, where programs can only copy to it. |
| Browse scrollback | Use the mouse wheel, Shift+PageUp, or Shift+PageDown, or drag the scrollbar on the right. |
| Find in a terminal | Press Ctrl+F to search the active terminal and its scrollback. Use **Aa** for case sensitivity and `.*` for regular expressions. Up moves to the previous match. Down or Enter moves to the next one. Esc closes the bar. N2N highlights up to 50,000 recent matches. Reassign or clear the shortcut in Settings to send Ctrl+F to the shell. |
| Visit completed AI tasks | Press F8 to cycle through completed turns across workspaces in this window, newest first. Visiting a task does not clear its completion status. |
| Visit AI tasks awaiting input | Press F9 or use the arrow in **AI Activity** to cycle through clients waiting for input in this window, longest wait first. Failed turns have a separate list. |
| Close a terminal | Click **×** in the pane toolbar to close its selected tab, or middle-click any tab or sidebar entry. Closing the last tab of a local split gives its space back to its sibling. N2N asks for confirmation before closing a terminal or window with an AI client that is working or waiting for approval. Press Esc to cancel. |

In split layouts, the green highlight marks the pane receiving input. Background sessions keep running. Only AI sessions show status dots in the sidebar and on tabs. Gray means idle, green means working, orange means waiting for input, blue means the current turn is complete, and red means the turn failed.

## AI clients

### Automatic approval

**Settings → AI Agents → Auto-approve** has a separate switch for each CLI. When a CLI is missing, its switch is disabled and shown as off. Select **Install** to run the official installer in WSL, on macOS or on the SSH host. Pi uses the standalone release and OpenCode receives a local binary through its installer. Both archives are checked against the publisher's SHA-256 checksums. N2N checks for the executable again before enabling the switch. The saved preference defaults to on and survives a missing CLI or failed installation. Each terminal retains the policy it started with, including after hibernation. After changing it, start the AI client in a new terminal. Turning a switch off leaves approval decisions to the CLI's own rules. N2N leaves CLI configuration files unchanged. An explicit Claude `--settings` argument also takes precedence over N2N's auto-approval switch.

**Use automatic approval only in trusted directories and sessions.** Codex bypasses approvals and sandboxing. Claude Code and agy skip tool permission prompts. OpenCode uses `--auto` and respects explicit denials. Clients may execute commands, delete files, or access content outside the workspace without asking. Explicit permission modes take precedence. Operating system permissions, account sign-in requirements, and organization policies still apply.

Pi has no universal auto-approval flag. N2N's temporary extension handles confirmation dialogs marked `blockedKind: "permission"`, recognizable one-time approval options, and the official `permission-gate` example. Ordinary questions and unrecognized third-party dialogs still require a manual response.

### Status detection

Each terminal processes its own events. N2N uses status events from the client when available. Otherwise, it infers status from the terminal title, bell, keyboard input, and current terminal grid. The OSC 633 command-end marker from shell integration clears the foreground AI state. Detection can vary with CLI versions, launch arguments, and terminal multiplexers.

| CLI | Event source |
| --- | --- |
| Codex | [OSC 7501](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/tui/src/terminal_program_status.rs) reports running, blocked, completed, and failed states. N2N checks [thread write locks](https://github.com/openai/codex/blob/rust-v0.178.0/codex-rs/rollout/src/writer_lock.rs#L45-L83) against the foreground PID and can validate the thread UUID from [OSC 7577](https://github.com/openai/codex/pull/66383). |
| Claude Code | N2N uses `--plugin-dir` to attach temporary [hooks](https://code.claude.com/docs/en/hooks) for this launch. They report prompt submissions, permission requests, stops, failures, and other events. |
| Pi | N2N loads a temporary [extension](https://docs.pi.dev/latest/extensions) with `--extension`. It uses `agent_settled` to detect completion and displays the Pi session name when available. For unnamed sessions, it takes up to 48 characters from the first line of the first eligible user message on the current branch. Use `/name` to rename the session. |
| agy | On a normal launch or when resuming by ID, N2N reads the current session's `conversation_title` from [status line JSON](https://antigravity.google/docs/cli/statusline/). If you have a custom `statusLine`, N2N uses the `title` channel. If you customized both, N2N passes temporary settings through an anonymous pipe for this launch. It forwards the original input to your window title command and preserves the command's output and exit code. The agy configuration file stays unchanged. |
| OpenCode | A temporary V2 TUI plugin observes the selected session, title, busy state, pending input and outcome. Only signed reports from this terminal can bind a session. The aggregate OSC 7501 status can include other tabs and is ignored. |

### Codex session IDs

On Codex versions that support `--no-daemon`, each terminal runs its own Codex instance when you launch `codex`, `codex resume`, or `codex fork` from the menu or interactive Bash. These terminals may be absent from the shared service's live list. In Bash, `command codex` preserves the original launch behavior, which can prevent ID detection.

N2N matches only thread locks held by this terminal's foreground process. It never guesses from directory names or timestamps. An existing trusted Codex hook can forward `SessionStart` or `UserPromptSubmit` JSON to `"$N2N_DIR/event" codex` in the same terminal. N2N does not install Codex hooks or trust them automatically. If several threads hold locks and no reliable signal identifies one, N2N leaves the ID blank. It clears the binding when the client exits and never executes commands embedded in resume messages.

### Launch integration

OpenCode integration targets [OpenCode CLI V2](https://opencode.ai/docs/cli/) (tested with `@opencode/cli` 2.6.4). For a standard local launch N2N uses `--standalone` and adds its plugin through a process-local CLI configuration overlay. N2N hides OpenCode's shared tab strip unless a tab preference is configured. Existing plugin entries are retained. If the overlay cannot be merged safely, N2N skips the plugin and session tracking is unavailable. Startup recovery checks the exact `ses_` key in the default local database before using `--session`. It excludes child sessions, remote workspaces and archived records.

Run a command in interactive Bash in WSL or launch the client from the menu. N2N places adapter scripts in a private temporary directory for that terminal. The monitor removes them when it exits. Your shell startup files and AI configuration stay unchanged. Launches through an absolute path, `command`, another shell, or custom arguments may rely solely on terminal protocols and fallback detection.

### Resume in the same tab

After a detected AI client exits, use **Resume** or **New chat** in the terminal. Dismissing the prompt keeps the actions in the tab menu. Resume requires a trusted session ID and checks the saved session before launching. If the session is already open, N2N selects that terminal. A new launch uses the original directory and leaves the shell and any unsent input intact. Exiting the client returns to that shell.

### Tasks and notifications

**AI Activity** below Explorer groups agents across workspaces. Select a row to focus its terminal. The timer shows how long a client has been running or waiting. Pi and Claude Code can include a short first-line reply preview in a signed completion event. N2N keeps the preview in memory and excludes it from saved layouts, history and notifications. Other clients show their session title. A collapsed workspace shows one dot, prioritizing waiting, failed, running, completed and idle clients in that order.

The title bar shows counts for working, completed and failed turns. Click a count to choose a terminal. The **Needs input** button appears at the right while a client is waiting. Click it to focus the only waiting terminal or choose from a list ordered by wait time. Narrow windows show just the status dot and count. When a signed Claude Code permission request includes an explicit AskUserQuestion prompt, N2N shows the first line of its first question in memory only. Otherwise the list shows the terminal title. The bell at the right end of the status bar opens the latest 100 notifications for this window.

Windows notifications are off by default. Enable **Settings → AI Agents → Windows notifications** for banners when a background AI finishes, waits for approval, or fails. You can mute banners by directory. The in-app notification center keeps recording events even when banners are off.

### Files and handoffs

Explorer reads files on demand through n2n-server, a small Linux helper that N2N installs in `~/.n2n-server` in the distribution on first use. It runs while N2N sends requests and stops after a minute without one, so it does not keep the distribution running. It previews UTF-8 text and code up to 2 MiB, 50,000 lines and 8,192 bytes per line. PNG, JPEG, GIF and WebP previews show the first frame, up to 8 MiB and 4,096 pixels on each axis.

Line numbers are on by default for text, source code and formatted JSON. Use the numbered list button next to **Close Preview** or **Settings → Fonts → File preview → Show line numbers**. Both controls change the same saved preference. Rendered Markdown and images have no line numbers.

JSON previews use two-space indentation and color matching braces and brackets by nesting depth. Formatting preserves key order, duplicate keys and number literals without changing the file. The line limits apply after formatting, so compact JSON can fit even when the original line exceeds 8,192 bytes. Invalid JSON or output exceeding the preview limits falls back to plain text when the original fits.

Source files and Markdown code blocks share Syntect highlighting and the two-face syntax collection. Matching parentheses, brackets and braces use the same color at each nesting depth. The preview skips delimiters in recognized strings and comments. PowerShell uses shell rules and JSX uses TSX rules when dedicated grammars are unavailable. Unrecognized or excessively complex files fall back to plain text.

GPUI Base renders Markdown (`.md` and `.markdown`) left-aligned with responsive margins. The first two of six heading levels have a horizontal rule. Ordered and unordered lists support nesting, and task lists are read-only. Text and code wrap to fit the window. Wide tables scroll horizontally within the preview. Supported fenced code blocks up to 16 KiB with lines up to 2,048 bytes receive syntax highlighting shortly after the document opens. Other blocks remain readable as plain code. Links are styled but inactive, and the preview does not load embedded resources.

**Send to Active Terminal** quotes shell paths and inserts an `@path` reference for AI clients. Each CLI decides how to interpret pasted references. Some require selecting a completion to attach a file. N2N sends neither the contents nor a newline.

Drag Windows files or folders onto a terminal to insert their paths: WSL paths in a WSL terminal, Windows paths in a Windows terminal. N2N also recognizes WSL share paths for the current distribution. It keeps up to four image thumbnails. Clicking a thumbnail removes only the preview.

Select text and choose **Edit → Hand Off Selection to AI** to preview it. Choose and launch the target client, then confirm to place the text in its input field. You press Enter yourself after either a drop or a handoff.

### Session history and hibernation

**File → AI History** lists active sessions that N2N has identified, grouped by project. Search by title, path, CLI, or ID. N2N switches to an existing terminal if possible. Otherwise, it asks the corresponding CLI to resume the session by ID. The `ai-history.json` index stores only the distribution, workspace root, working directory, title, client, and session ID. Conversation content stays out of the index. Resuming a session depends on the CLI's own saved records.

**Settings → AI Agents → Hibernate AI** is off by default. When enabled, only hidden AI terminals launched directly by N2N qualify. Each must have received an explicit completion event and remained idle for at least 30 minutes. N2N verifies the local session record, launcher process, foreground application, and child processes through n2n-server in WSL. It keeps the terminal running if it finds unsent input or a tool subprocess, or if verification fails. Select a tab marked with a moon to resume the session. Hibernation discards the original terminal scrollback. Programs started manually from a shell are exempt.

### Titles and icons

Manual names take precedence in the sidebar and tabs. If no manual name is set, N2N uses a Pi, agy or OpenCode title that matches the current terminal and session ID. Otherwise, it uses the title sent by the terminal application (OSC 0 or 2). Automatic titles may appear only after the first turn. A short Pi title can include part of your prompt and is saved in the local AI history index. Keep sensitive information out of the first line.

Each sidebar and tab icon follows the foreground application in its own terminal. Each terminal starts a monitor from n2n-server that exits with the shell. It checks the foreground process group and the shell's current directory every 350 milliseconds. It checks the program name less often while a recognized AI process group stays the same. Once it detects a directory change, new terminals, right-hand splits, and the directory picker use the new path.

Codex, Claude Code, Pi, and Antigravity CLI (`agy`) each have a distinct icon. The shell icon `>_` returns when the application exits or you switch back to the shell. Until the application sends a title, N2N displays its name. Manual names always take precedence. Detection may fail if you run the program indirectly through a multiplexer such as tmux. No shell configuration changes are required.

## Settings and persistence

N2N stores appearance settings in `settings.json`, recent directories in `recent.json`, and pinned directories in `pinned.json` under `%APPDATA%\N2N Terminal`. It tracks directories separately for each location.

N2N saves settings in the background and merges independent changes from other windows. Open windows pick up settings automatically. Recent directories, pins, and AI history update across windows using the same WSL distribution or SSH host. Running shells and AI processes remain independent. Auto-approval changes apply to new terminals only. If an existing settings file is invalid or unreadable at startup, the window disables auto-approval and leaves that file untouched. Correct the file or restore access, and the window picks up the settings.

**App** supports Light, Dark, System, Zed One Dark, Zed One Light, Dark+, Light+, Dark Modern, Light Modern, Kimbie Dark, Solarized Dark and Solarized Light. Both Zed-inspired presets include matching terminal palettes. Terminal themes also include Dracula and the original One Dark. The former terminal color scheme becomes the terminal default. Application-defined true colors and OSC palette overrides still take precedence within the grid.

N2N adjusts low-contrast text for display only. Body text and selected tabs target 5.5:1, dim text 3.5:1, inactive tabs 4:1, and tab controls and pane dividers 3:1. ANSI red and yellow foregrounds (including bright variants) use a 4.5:1 alert target even when dimmed. RGB colors carry no message type, so they follow the text style. If the background makes the target impossible, N2N chooses black or white for maximum contrast.

Stored colors and palette replies stay unchanged. Selections, block cursors, box drawing, block art, Braille patterns and Powerline separators retain their original colors.

Themes resolve in order from **This tab** to **Workspace**, **Terminals**, and finally **App**. **Inherit folder** clears a tab override. Folder rules match the workspace root within a WSL distribution, so running `cd` keeps the same theme. **Inherit parent** removes the current rule and uses the nearest ancestor's theme. **Use terminal default** bypasses parent overrides. **Follow app** links the terminal default to the application theme. Switching tabs never changes the application theme. A tab override stays with that terminal when moved or restored from a saved layout.

Each window supports up to 128 terminals across all workspaces. Each instance reserves the lowest available window number until it exits. The first uses `window.json` and `layouts.json`. Additional instances use matching pairs such as `window-2.json` and `layouts-2.json`. Reopening a free number restores its own placement and layout.

When you move or resize the window, N2N saves the monitor, position, restored size, and maximized state to `window.json`. On the next launch, it restores the window on that monitor. If the monitor is disconnected, the window opens centered on the primary display.

You can review terminal output after the shell exits. Closing the window releases its processes and saves the layout in `layouts.json`. If you launch N2N without a starting directory, it restores the active workspace and each workspace's tabs, working directories, split ratios, zoom, and focus. Empty workspaces remain empty. Older layouts are grouped by root directory when loaded. The terminal supports 16 ANSI colors, 256 colors, RGB true color, and Chinese IME preedit text.

**Settings → AI Agents → Restore AI sessions on startup** is on by default. N2N saves the client, exact session ID and approval choice with each eligible tab. It checks the CLI's local records in the original WSL directory before resuming Codex, Claude Code, Pi, agy or OpenCode. Visible panes resume first. Hidden tabs wait until you show them. Turning the option off opens plain shells on the next launch.

Missing clients, invalid or duplicate references and unverified records fall back to a shell. Custom storage paths may prevent verification. N2N never guesses the most recent conversation in a directory. It does not save chat text in the layout, replay shell commands, submit prompts or restore running processes, unsent drafts or terminal scrollback. A stricter approval choice takes precedence. For a client started manually from the shell, N2N does not add automatic approval on resume.

## Icons and licenses

N2N Terminal is licensed under the [Apache License 2.0](LICENSE). The code and binaries in `vendor/` keep their own licenses. A release build collects the licenses of the Rust packages, the Rust library and musl in `licenses` next to the executable, and the installer and the macOS bundle include them.

The OpenAI, Claude, and Antigravity logos come from [LobeHub Icons](https://github.com/lobehub/lobe-icons), package `@lobehub/icons-static-svg` version 1.107.0. See [LICENSE-lobe-icons](assets/LICENSE-lobe-icons). Pi uses its [official three-color logo](https://pi.dev/logo-auto.svg). OpenCode uses the transparent logos from its [brand page](https://opencode.ai/brand). Both projects use the MIT License, see [LICENSE-pi](assets/LICENSE-pi) and [LICENSE-opencode](assets/LICENSE-opencode). The executable embeds the Windows application icon and session icons.

Product names and logos are trademarks of their respective owners. N2N Terminal is not affiliated with, endorsed by or sponsored by them.

## Local development

Use the stable Rust `x86_64-pc-windows-msvc` toolchain (tested locally with Rust 1.100.1) with the `x86_64-unknown-linux-musl` and `aarch64-apple-darwin` targets (`rustup target add x86_64-unknown-linux-musl aarch64-apple-darwin`), [Zig](https://ziglang.org/) on `PATH` (`winget install zig.zig`), Visual Studio C++ Build Tools, and the Windows SDK. The build compiles `server/` for Linux and for Macs with Apple silicon, with Zig for its bundled SQLite and Rust's own linker, and embeds both in `n2n-terminal.exe`. The first build requires network access to fetch the dependencies pinned in the lockfile. The build copies `conpty.dll` and `OpenConsole.exe` from `vendor/conpty` next to `n2n-terminal.exe`. Keep them with the executable. See [the ConPTY notes](vendor/conpty/N2N.md).

```powershell
cargo build --release --locked
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

### Windows installer

With the build prerequisites above and Inno Setup 6 installed, run
`& .\windows\build-installer.ps1` in PowerShell. The script prints the path to
`target\installer\N2N-Terminal-<version>-x64-Setup.exe` under the default Cargo target directory.
Run the installer as the intended user. It installs the app and ConPTY helpers in
`%LOCALAPPDATA%\Programs\N2N Terminal` by default, creates a Start menu shortcut,
and registers an uninstaller in Windows Settings. WSL and AI clients are installed separately.

### Integration tests

Run the ordinary window suite with `N2N_TEST_LIVE` unset. On Windows use
`cargo test --release --locked --bin n2n-terminal wsl_window_switch_and_render -- --ignored --test-threads=1 --nocapture`.
On macOS use `cargo run --release --locked --features window-test` from the desktop session.
Each case runs in a fresh process. The parent reports all failures after the last case.
Set `N2N_WINDOW_CASE` to one of `launch`, `dialogs`, `navigation`, `settings`, `drag`, `alerts`, `projects`,
`grid`, `focus`, `clipboard`, `glyphs`, `activity`, `pointer` or `exit` to run only that case.
Unset it to restore full coverage. The ordinary suite uses a private text clipboard
and controlled foreground processes. It does not exercise native clipboard integration
or send prompts to AI services.

Real terminal and window tests require a Windows desktop, a GPU, and the WSL environment described above. The window test checks terminal isolation, echo, colors, titles, splits, focus, zoom, and exit behavior. The separate Codex test requires a configured CLI and a trusted working directory. It starts Codex, verifies the session ID with `/status`, names a new test session, and resumes it without sending a model prompt. To test ordinary terminals only, append `--skip codex_test` to the command below.

```powershell
cargo test --locked -- --ignored --test-threads=1
```

**The live AI test uses model quota.** Set `N2N_TEST_LIVE=1` specifically for `wsl_window_switch_and_render` to run the live AI workflow. It sends one short prompt to Pi and loads only the explicitly specified Pi status extension. The test advances the idle timer to check hibernation, session recovery from history, handoff to a Codex draft, and layout restoration. Codex leaves the draft unsent.

Use `N2N_TEST_LIVE=file-draft` with the same window test to verify Explorer insertion into a real Pi draft without submitting a message.

Set `N2N_TEST_LIVE=four` for the same test to submit one short prompt to each of Codex, Claude, Pi and agy in four panes. This requires all four logged-in clients and a trusted test directory. It checks independent replies and status, then reports Ctrl+Tab dispatch and drawing times. Both modes use a separate N2N configuration directory and create real CLI conversations.

Set `N2N_TEST_LIVE=ime` to exercise Microsoft Pinyin in two WSL shells and four real AI drafts without submitting prompts. Use a dedicated, unlocked desktop with Simplified Chinese Microsoft Pinyin active. The test moves the pointer and sends virtual keys to its foreground window. Leave the mouse and keyboard idle. It expects the standard first candidates for the test words and checks preedit, committed text, rename actions, and switching with both sidebar layouts.

Set `N2N_TEST_LIVE=ime-stream` under the same desktop conditions to submit one numbered output request to each of the four CLIs. This consumes model quota. The test checks that all four streams advance during rapid switching, compares Windows candidate coordinates with the active caret and verifies each mixed Chinese and English draft during and after output. The drafts stay unsent.
