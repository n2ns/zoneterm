# User guide

This guide covers the window, terminals, files and settings. See [ssh.md](ssh.md) for SSH hosts and [ai-clients.md](ai-clients.md) for Codex, Claude Code, Pi, Antigravity and OpenCode.

Keys are the Windows and Linux defaults. On macOS, use Cmd wherever this guide says Ctrl, except for Ctrl+Tab and Ctrl+U. The [shortcut table](#keyboard-shortcuts) lists the other differences.

## Start ZoneTerm

Without arguments, ZoneTerm restores the saved layout. If there is none, it opens the directory you last used, or your home directory if that directory no longer exists. On Windows it starts in the default WSL distribution, or in Windows itself if there is no WSL. On macOS and Linux it starts in the local shell.

To choose a different location, pass its name followed by the starting directory:

```powershell
# A WSL distribution
& '.\target\release\zoneterm.exe' 'Ubuntu' '/home/me/projects'
# A Windows folder. Without one, ZoneTerm asks for it.
& '.\target\release\zoneterm.exe' 'windows:local' 'D:\projects'
# An SSH host. Without a folder, ZoneTerm connects and asks for one.
& '.\target\release\zoneterm.exe' 'ssh:my-server' '/srv/app'
```

## Locations

This PC (Windows), WSL, the Mac or Linux computer itself and each SSH host are locations. They have the same names and icons everywhere in the window. Of the WSL distributions, a window shows the one it started with. Start ZoneTerm with the name of another distribution to use that one.

- **Start page.** Without an open terminal, the window shows the ZoneTerm logo and a card for each location. Click **New Terminal** to start in the last directory used at that location. Right-click it to choose a terminal type once. Click **Open Folder** to choose a different directory. An SSH host you are not connected to shows **Connect** instead. Beside the cards, or below them in a narrow window, are up to eight recent directories of all locations, pinned ones first. Click one to open a terminal in it. Point at a directory and click its **×** to remove it from the list. The **×** on the card of an SSH host removes the host with its directories from the page. Your SSH configuration and `known_hosts` stay as they are, and **Connect to SSH Host** brings the host back.
- **Sidebar.** Workspaces are grouped by location once you use more than one. A dot beside an SSH host shows whether it is connected.
- **+ menu.** The upper part starts a terminal in the workspace. The lower part starts one in another location, in a directory that you choose first, or connects to an SSH host.

The start page lists SSH hosts that you have used before and that are still in your SSH configuration. ZoneTerm logs in to a host only when you open it.

### Windows terminals

A terminal on this PC runs PowerShell, in version 7 if `pwsh.exe` is on `PATH`, or the Command Prompt. Folder settings for the terminal type and theme ignore differences in capitalization on this PC. The **+** menu offers both. With **Always ask** in **Settings → General → New Terminal**, ZoneTerm asks which one to start. The **Shell** default starts PowerShell. ZoneTerm follows `cd` in both shells, and the directory picker, **Explorer** and file preview work with Windows folders. Saved layouts start the same shells again. For AI clients, see [ai-clients.md](ai-clients.md#support-by-location). Closing the terminal ends the programs in it. Programs it opened in a window of their own, such as an editor, keep running.

### Windows commands in WSL

**Settings → General → Windows system command integration** is on by default. With WSL interop enabled, ZoneTerm appends missing directories to `PATH` in this order: `/mnt/c/Windows`, `/mnt/c/Windows/System32` and `/mnt/c/Windows/System32/WindowsPowerShell/v1.0`. Paths that resolve to the same directory count as present.

ZoneTerm checks once after Bash or zsh loads its startup files, before the first prompt or a direct AI launch or restore. Bash in POSIX mode keeps its own `ENV` file. Interactive zsh uses `sched` so global and user startup files see the user's `ZDOTDIR`. Shells without integration hooks and minimal zsh builds without `sched` get the extra directories before startup files run, so those files can override the change.

ZoneTerm leaves prompt commands and hooks untouched. Changing `PATH` at the prompt keeps your changes. ZoneTerm's AI wrappers also check their own local `PATH` when invoked. Existing terminals, WSL settings and shell startup files stay unchanged.

## Open a directory

Click **+** in the **Workspace** header or choose **File → Open Folder** to browse directories in the current location. To browse another one, click its name at the left of the address bar. For SSH hosts, see [ssh.md](ssh.md).

- The left pane lists the 12 most recently opened directories in this location. Click one to navigate to it.
- Click a directory once to enter it. Press **Backspace** to go up one level. Use the up and down arrows to select a directory and the right arrow to enter it.
- Names use case-insensitive natural sorting, so `project2` precedes `Project10`. Dot directories are hidden by default. The eye button and **Settings → General → Show hidden files and folders** share the same preference. Folders that Git ignores are hidden too, until you turn on **Show files and folders ignored by Git**. Inside an ignored folder everything is listed.
- Drag the lower-right corner to resize the picker. The list of SSH hosts and the AI handoff share its size and can be resized the same way. ZoneTerm remembers the size across restarts and temporarily fits it to smaller windows.
- Press **Enter** to open the selected directory, or the current directory if nothing is selected. ZoneTerm switches to the existing workspace for that path or opens a new one with the default terminal type below. Other workspaces keep running.
- Press **Esc** to cancel without creating a terminal.

The search box shows the workspace name and, when space permits, the configured search shortcut. Click the box to search terminals and directories. The path in the status bar follows `cd`. Click the copy button next to it to copy the full path, even when the beginning is hidden. The arrows before it cycle through workspaces in sidebar order, restoring each workspace's selected terminal and pane layout.

The search covers open terminals and the pinned and recent directories, not the file system. You can pin up to five directories in each location with the pin button in the list of recent folders.

## New terminals

In **Settings → General → New Terminal**, choose **Always ask**, **Shell**, or a detected AI client. Each workspace can follow the global choice or override it. The choice applies to new workspaces, new panes, directories chosen in search or the recent folders, terminal **+** buttons, **File → New Terminal** and Ctrl+N. Right-click a terminal **+** to choose once. If the preferred CLI is unavailable, ZoneTerm shows the **New terminal** menu and keeps your preference. A Windows terminal starts PowerShell instead. The Workspace header **+** still opens the directory picker.

Click **+** beside a workspace directory to start the default terminal type there. With **Always ask**, or after a right-click, a menu offers a shell and the installed AI clients: Codex, Claude Code, Pi, Antigravity (`agy`) and OpenCode (`opencode`). Canceling the menu leaves the active workspace unchanged. When the AI client exits, you return to the shell. Running `cd` changes the directory inherited by Ctrl+N and new splits. The terminal stays in the same workspace.

You can also run an installed CLI such as `claude` or `codex` in the selected terminal. Each CLI uses its existing login and configuration in that location.

## Keyboard shortcuts

These actions have default shortcuts:

| Action | Windows | macOS |
| --- | --- | --- |
| New Terminal | Ctrl+N | Cmd+N |
| Open Folder | – | Cmd+O |
| Search Terminals and Folders | – | Cmd+P |
| Settings | – | Cmd+, |
| Full Screen | F11 | Cmd+Enter |
| Paste | Shift+Insert | Cmd+V |
| Find in Terminal | Ctrl+F | Cmd+F |
| Next Terminal | Ctrl+Tab | Ctrl+Tab |
| Switch to Workspace 1–9 | Ctrl+1–9 | Cmd+1–9 |
| Page Up, Page Down | Shift+PageUp, Shift+PageDown | same |
| Next Completed AI Task | F8 | F8 |
| Next AI Awaiting Input | F9 | F9 |

More actions, such as splitting panes or renaming a terminal, start without a shortcut. On Windows, Ctrl+O and Ctrl+P go to the foreground terminal. [cli-shortcuts.md](cli-shortcuts.md) lists the shortcuts of the AI clients and the ones ZoneTerm masks.

Open **Settings → Shortcuts** to search by Chinese or English action name, current shortcut, or default shortcut. Click a binding or **Unbound**, then press the new key combination to save it. Press **Esc** to cancel recording.

You can use F1–F12 alone, Ctrl or Alt (also Cmd on macOS) with one other key, or Shift with a function or navigation key. Combinations with two modifiers, and those the system reserves such as Alt+F4 or Cmd+Q, are not accepted. If a shortcut conflicts with an existing binding, ZoneTerm keeps the original binding. You can clear individual shortcuts or restore their defaults. You can reassign **Full Screen**, but you must keep a shortcut for exiting full screen.

Select **Reset all** and then **Confirm reset** to reset every shortcut, including actions hidden by the search filter. Other settings stay unchanged. ZoneTerm handles bound keys first and passes Tab on its own to the terminal.

## Terminals and panes

| Action | How |
| --- | --- |
| Create a terminal in the current working directory | Press Ctrl+N or choose **File → New Terminal**. ZoneTerm reuses the lowest available number and inserts the terminal in numerical order within its directory. In a manually reordered group, it appends the terminal to the end. Pinned items stay at the top. Without a workspace, the folder picker opens. |
| Reopen a terminal | Closing the last tab leaves an empty workspace. Selecting its name keeps it empty. Use the folder's **+** to launch at its root or press Ctrl+N to open a terminal at the last working directory. The start page also lists up to eight recent folders with pinned ones first. |
| Switch terminals | Ctrl+Tab cycles through terminals in the current workspace. The shell or AI client receives Tab and Shift+Tab. |
| Add a tab to a pane | Click **+** at the top right of the pane to use the selected terminal type. Each pane remembers its selected tab. |
| Split a pane | Click the split icon to move the selected tab to the right half of its pane, keeping the other tabs on the left. If the pane has only one tab, a new terminal of the default type opens on the right in its working directory. Use **… → New Terminal to the Right** or **New Terminal Below** to always start a new terminal. Drag the divider to resize just that pair. |
| Arrange panes | Use the layout button just above Settings at the bottom of the sidebar or the **View** menu to choose side-by-side panes, stacked panes, or a 2×2 grid. ZoneTerm opens terminals in the current directory as needed to reach two or four visible panes. They all use the default terminal type, and **Always ask** asks once. The menu leaves custom splits unchecked. Applying the grid to locally split panes places them in reading order, from left to right and top to bottom. A small offset between the dividers of two columns keeps the panes in the same row. With more than four panes, the grid adds rows of two. Drag a divider to adjust width or height. Double-click a tab to maximize or restore its pane. |
| Move a tab | Drag a tab to a tab bar to reorder it or merge it into another pane. Drag it onto the terminal content to split it out or move a pane. A green border previews the destination. Press Esc to cancel. |
| Show tab actions | Click **…** at the right of the pane for the selected tab, or right-click a specific tab. Narrow panes move controls into this menu. When only **…** fits, use it to close the terminal too. |
| Change focus | Click a terminal in the sidebar to focus its pane. The focused pane has a colored top edge. Other panes keep their selected tabs and show **…**. Point at a pane header to see its other tools. |
| Maximize or restore a pane | In a split layout, double-click a tab or the empty space in its tab bar to maximize that pane. Double-click again to restore the original layout. The four corners button also toggles this view. |
| Collapse a pane | Choose **… → Collapse Pane** to merge its tabs into an adjacent pane. All terminals keep running. |
| Pin a tab | Right-click a tab or a sidebar entry and choose **Pin Tab**. Pinned tabs stay at the top in this window and survive **Close Other Unpinned Terminals**. |
| Rename or reorder terminals | Click the name in the tab of the active terminal, double-click a terminal name in the sidebar, or right-click and choose **Rename**. The name turns into a field inside its tab, and typing replaces it. Press Enter or click elsewhere to save, or Esc to cancel. Ctrl+U clears the field. An empty name restores the automatic title. Drag terminals within a directory to reorder them. |
| List all terminals | Click the terminal count at the bottom right to see terminals grouped by workspace, even when the sidebar is collapsed. Click a terminal to switch to it. |
| Search terminals and directories | Click the search box at the top or choose **View → Search Terminals and Folders**. Search by terminal name, CLI name, or path. Use the up and down arrows to select a result. Press Enter to switch to a terminal or create one in the selected directory. Press Esc to cancel. |
| Close a terminal | Click **×** in the pane toolbar to close its selected tab, or middle-click any tab or sidebar entry. Closing the last tab of a local split gives its space back to its sibling. ZoneTerm asks for confirmation before closing a terminal or window with an AI client that is working or waiting for approval. Press Esc to cancel. |

In split layouts, the green highlight marks the pane receiving input. Background sessions keep running. A window holds up to 128 terminals across all workspaces, and each terminal keeps up to 10,000 lines of scrollback.

## Workspaces and sidebar

| Action | How |
| --- | --- |
| Switch sidebar views | New profiles start with a narrow activity bar. Hover over **Workspace** on the collapsed bar to see a temporary list without resizing the terminals. Move away to dismiss it. Select **Workspace**, **Explorer** or **AI Activity** to open a panel. Select the active icon again to collapse it. To show the temporary list after collapsing Workspace, move the pointer away and back. The panels and Settings share one saved width. **Pane Layout** and **Settings** stay at the bottom of the bar. |
| Collapse a directory | Click the arrow next to its name. Each directory keeps its collapsed state when you toggle the sidebar. Its terminals continue running. Switching to a terminal in the group expands it automatically. |
| Switch workspaces | Click a workspace name, or use Ctrl+1 through Ctrl+9 in sidebar order. Selecting a terminal in another workspace switches layouts and focuses that terminal. Background shells keep processing output without painting hidden panes. |
| Start a terminal at the root | Click **+** on the workspace row in the expanded sidebar. |
| Close a workspace | Hover over its row and click **×**. Confirm to close all terminals in that workspace, including pinned tabs. Empty workspaces close immediately. |
| Toggle full screen | Press F11 to fill the current display with terminal tabs and panes. The title bar, sidebar and Windows taskbar or panel disappear. The status bar stays visible. Move the pointer to the top edge for the title bar or the left edge for the expanded sidebar. Both appear over the terminals and hide when the pointer leaves. Press F11 again or choose **View → Exit Full Screen** to restore the previous window and sidebar state. On macOS, native full screen keeps the title bar and sidebar. |

## Usage limits

Lines in the title bar, between the search box and the buttons on the right, show how much of your AI subscriptions is left: Claude Code in orange, Codex in white (black in light themes) and Antigravity CLI in sky blue, in this order. The length of a line is what is left. Beside the lines, ZoneTerm names the client to use for the next long task and for a single prompt (**Task** and **Ask**). Only an installed and signed-in client has a line, and the lines follow the host of the current terminal.

| Topic | Behavior |
| --- | --- |
| Which limit | The shortest one, normally 5 hours, or a longer one once it has less and at most 30% left. For Antigravity CLI, only the limits of its Gemini models count, and those of the Claude and GPT models that it also offers are left out. Limits of a single model of Claude Code or Codex show only in the card. |
| Colors | A line keeps the color of its client. Its left end turns yellow at 30% left and red at 10%. A line whose figures are older than 30 minutes is dimmed. |
| Scale | Notches divide a line like a ruler: a weekly limit into 7 days, a 5-hour limit into 5 hours. The pointer stands where an even use would be now. A line that ends before the pointer was used faster, and one that passes it has some to spare. In the panel, a scale with numbers stands below each line. |
| Details | Point at the lines to open a panel below them, which closes when the pointer leaves. Click the lines to keep it open until you click outside it or press Esc. **Refresh** asks again, at most once a minute. |
| Order | The panel orders the limits by their surplus: the percentage left of the longest period, normally a week, minus the percentage of the period left. A positive surplus is lost unless you use it faster than evenly; with a negative one the limit may run out before its reset. Used-up limits come last. |
| Task and Ask | The first limit in this order that has enough left for a long task, and the first one for a single prompt. Enough is the cost that 80% of your earlier tasks stayed below, compared with what is left of the week at API prices, minus what other computers are likely to use meanwhile. A 5-hour limit must also have room: half of it for a long task with a plan of 20 dollars, less with larger plans. **none** means that no limit has enough. Figures older than 2 hours recommend nothing. In a narrow window the names disappear first, then the whole recommendation. |
| Popup | At 20% left, a popup at the bottom right names the client and the limit. It closes after 10 seconds or with a click, and appears once until the limit resets. There is none for a used-up limit, a limit of a single model or Antigravity CLI. |
| When ZoneTerm asks | While the window has the focus, a client is asked when its figures are older than 15 minutes. All windows on a host share the answers. What Codex and Antigravity CLI record while you work counts as an answer, so they are asked less often. After a failure ZoneTerm waits 15 minutes, then 30, 60 and 120, and then 4 hours, also when you click **Refresh**. The panel shows the time of the next try. |

The figures come from the clients themselves, through n2n-server and your login shell. ZoneTerm does not read their sign-in data. Claude Code is asked with its `get_usage` request, which updates the usage cache in `~/.claude.json`, and no hook or MCP server starts. A cache that is younger than 15 minutes is shown without asking again. Codex is asked through `codex app-server`, and Antigravity CLI with `agy usage`. None of these spends quota.

### What a task costs

n2n-server reads the session records of Claude Code and Codex of the last 30 days and prices their tokens at API prices. A task is the work in one session, with its subagents, until a pause of an hour. The first reading runs in the background and can take a while. Later ones read only what was added. ZoneTerm keeps numbers and hashes in `~/.local/state/zoneterm/usage` on the host, and no text, path or account.

The limit for the current folder is drawn from its own tasks, and the fewer it has, the more from those of all folders. The worktrees of a repository count as one folder. Once a day n2n-server tests on your records whether this predicts better than one limit for all folders, and uses the folder only if it does with 95% confidence. The panel says which one applies. There is no recommendation before 30 tasks are recorded.

The panel also shows the plan and about how much of its week is left. What a week is worth is not published. ZoneTerm uses measurements of others for each plan, and for Codex the 75th percentile of your own weeks once three of them were used by at least 20%. The same holds for Claude Code if the home has only one account. Codex does not tell its two largest plans apart and Antigravity CLI does not tell its two Ultra plans apart, so the smaller one is assumed and marked as such. To read the plan of Antigravity CLI, ZoneTerm starts it once a day in the background without a prompt, unless a session in ZoneTerm has told it.

If a percentage falls faster than the records explain, the rest is use elsewhere, for example on another computer, and the panel shows it per hour. Antigravity CLI has no such records, so all of its use counts. Sessions started at almost the same time can get the same recommendation, because their use shows only in later figures.

Only the default account is shown, the one that your login shell uses. Windows terminals show no lines. An SSH host is asked only while you are connected to it.

## Text in a terminal

| Action | How |
| --- | --- |
| Open a URL | Ctrl+click an HTTP or HTTPS link in terminal output to open it in your default browser. |
| Paste | Right-click a terminal or press Shift+Insert. The rename field also accepts Ctrl+V. Right-click also pastes while the terminal application captures mouse input, so the application does not receive it. |
| Select text | Drag to select text, double-click to select a word, or triple-click to select a line. Releasing the mouse copies the selection to the clipboard. When the terminal application captures mouse input, it handles selection and copying itself. Hold Shift to select in ZoneTerm instead, which does not copy. |
| Clipboard from applications | Applications can copy to the system clipboard with OSC 52 but not read it. To let them read it in new local and WSL terminals, turn on **Settings → General → Let programs read the clipboard**. Every program in such a terminal can then read it at any time, including a server that you reach with `ssh` there. Terminals of [SSH hosts](ssh.md) never can. |
| Browse scrollback | Use the mouse wheel, Shift+PageUp, or Shift+PageDown, or drag the scrollbar on the right. |
| Find in a terminal | Press Ctrl+F to search the active terminal and its scrollback. Use **Aa** for case sensitivity and `.*` for regular expressions. Up moves to the previous match. Down or Enter moves to the next one. Esc closes the bar. ZoneTerm highlights up to 50,000 recent matches. Reassign or clear the shortcut in Settings to send Ctrl+F to the shell. |
| Zoom terminal text | Hold Ctrl and scroll the mouse wheel inside a terminal to change the font size in all terminals. |

## Files

### Explorer and previews

| Action | How |
| --- | --- |
| Browse the workspace | **Explorer** lists folders first, then files. Click a folder to expand or collapse it. Click **+** in the header or beside a folder to start the selected terminal type in that directory. The other header controls go up, refresh or collapse all branches. **Show hidden files and folders** also controls dot files in this view, and **Show files and folders ignored by Git** the ignored ones. |
| Preview a file | Click a file in **Explorer** to fill the pane area with a preview. Terminals keep running. Drag the scrollbar on the right to move through a long file. Press Esc or click **×** to return to the same layout. |
| Edit a file | Click the pencil next to **Close Preview**. See [Editing a file](#editing-a-file). |
| Reference a file | Right-click a file and choose **Send to Active Terminal**. This closes the preview and inserts its absolute path into the current draft. Press Enter yourself when ready. |

Previews show UTF-8 text and code up to 2 MiB, 50,000 lines and 8,192 bytes per line. PNG, JPEG, GIF and WebP previews show the first frame, up to 8 MiB and 4,096 pixels on each axis. In WSL and on SSH hosts, ZoneTerm reads and saves files through its helper [n2n-server](architecture.md#n2n-server).

Line numbers are on by default for text, source code and formatted JSON. Use the numbered list button next to **Close Preview** or **Settings → Fonts → File preview → Show line numbers**. Both controls change the same saved preference. Rendered Markdown and images have no line numbers.

JSON previews use two-space indentation and color matching braces and brackets by nesting depth. Formatting preserves key order, duplicate keys and number literals without changing the file. The line limits apply after formatting, so compact JSON can fit even when the original line exceeds 8,192 bytes. Invalid JSON or output exceeding the preview limits falls back to plain text when the original fits.

Source files and Markdown code blocks share Syntect highlighting and the two-face syntax collection. Matching parentheses, brackets and braces use the same color at each nesting depth. The preview skips delimiters in recognized strings and comments. PowerShell uses shell rules and JSX uses TSX rules when dedicated grammars are unavailable. Unrecognized or excessively complex files fall back to plain text.

GPUI Base renders Markdown (`.md` and `.markdown`) left-aligned with responsive margins. The first two of six heading levels have a horizontal rule. Ordered and unordered lists support nesting, and task lists are read-only. Text and code wrap to fit the window. Wide tables scroll horizontally within the preview. Supported fenced code blocks up to 16 KiB with lines up to 2,048 bytes receive syntax highlighting shortly after the document opens. Other blocks remain readable as plain code. Links are styled but inactive, and the preview does not load embedded resources.

### Editing a file

The pencil in the header of a text, code or Markdown preview reads the file again and opens it in an editor with syntax highlighting. The eye shows the preview again, for Markdown the rendered document. With unsaved changes, that preview has the edited text and the pencil returns to them.

| Goal | Action |
| --- | --- |
| Save | Ctrl+S, or Cmd+S on macOS, or the disk icon. The text beside it says **Unsaved**, **Saving…** or **Saved**. |
| Undo and redo | Ctrl+Z and Ctrl+Y, or Cmd+Z and Cmd+Shift+Z on macOS |
| Close the editor | Esc or **×** |

- **Unsaved changes.** Closing the file, opening another one, switching to a terminal or workspace and closing the window ask to save or discard the changes. A terminal that ends on its own does not interrupt the editor.
- **Changes from outside.** Before saving, ZoneTerm compares the file with the content that it last read or saved. If an AI client or another program changed or deleted the file, nothing is written, and ZoneTerm asks whether to overwrite it, reload it or go back to the editor.
- **What is kept.** The file is saved on its own host and written in place, so its permissions, owner and links stay. The line endings and a byte order mark stay too. New lines get the line ending of the file, or LF in a file that mixes both.
- **Indentation.** Tab inserts a tab, two spaces or four spaces, whichever the file uses.
- **Limits.** Formatted JSON opens in the editor as it is in the file. Files with a line of more than 8,192 bytes can only be previewed. The editor has no search, completion or language server.

### Send files to a terminal

**Send to Active Terminal** quotes the path for the shell of that terminal and inserts an `@path` reference for AI clients. Each CLI decides how to interpret pasted references. Some require selecting a completion to attach a file. ZoneTerm sends neither the contents nor a newline.

Drag files or folders onto a local terminal to insert their quoted paths: WSL paths in a WSL terminal, local paths in a terminal of the local system. A WSL terminal also accepts share paths of its own distribution, but no other network paths. Files dropped on an SSH terminal are [copied to the host](ssh.md#dropped-files) first. For dropped images, ZoneTerm shows up to four thumbnails. Clicking a thumbnail removes only the preview. You press Enter yourself.

## Appearance

| Action | How |
| --- | --- |
| Change appearance | Click the gear on the activity bar or choose **File → Settings** (on macOS, **ZoneTerm → Settings**). Settings categories replace the current sidebar panel. Use Back, Esc or the gear to return to the previous view with its width and visibility preserved. Click **Workspace** or **Explorer** to return directly to that view. Full screen resumes auto-hide when you leave Settings. |
| Choose a project theme | In **Settings → Appearance → Theme scope**, choose **Workspace** to configure the workspace root. Choose **App** to style the title bar, menus, sidebar, status bar and settings independently. |
| Change terminal colors | In **Settings → Appearance → Theme scope**, choose **Terminals** to set the default. To change just one terminal, right-click its tab or sidebar entry and choose **Terminal Theme…**. Each terminal's theme applies to its tab and contents. Each split's toolbar follows the tab selected in that split. |
| Choose terminal density | In **Settings → Appearance**, **Standard** sets 18 px text at 105% line height and **Compact** sets 16 px at 100%. Both keep the terminal font family. Other combinations set in **Fonts** appear as **Custom**. |
| Use a compact interface | Turn on **Settings → Appearance → Compact interface**, which is off by default. The sidebar panels, menus, search, terminal list, notifications, task lists, folder picker and list of SSH hosts then use lower rows, with thin lines between groups in the lists. In a panel that is wide enough, each session in **AI Activity** takes two lines: the status, name and timer, then the path, or the reply preview with the folder name. Point at a session to see its full name and path. The change applies immediately. Font settings, themes, tab bars and terminals stay the same. |
| Change fonts | Open **Settings → Fonts**. Choose the family and size for the interface (10–20 px), sidebars (10–24 px), tab labels (10–24 px), and terminal text (9–40 px) independently. New profiles start at 16, 16, 15 and 18 px respectively. Existing font choices and sizes are preserved. **Reset** restores only the selected row. The sidebar choice applies to the workspace, settings navigation, and the recent folders in the folder picker. |
| Adjust terminal line height | In **Settings → Fonts**, use the line height controls below the terminal font. The two-line preview shows the spacing. Choose 100% for the original grid height or increase it in 5% steps up to 140%. The default is 105%. |
| Change the file preview font | In **Settings → Fonts → File preview**, choose a family and size (9–40 px, default 16 px) for text, code, JSON, inline code and Markdown code blocks. |
| Change the Markdown font | In **Settings → Fonts → Markdown body**, choose a family and size (9–40 px, default 16 px) for prose and lists. Headings scale with the body text. |
| Keep the computer awake | Turn on **Settings → General → Keep the computer awake**, which is off by default. While a ZoneTerm window is open, the computer does not go to sleep on its own when idle. The display can still turn off. The change applies immediately and ends when you turn it off or close ZoneTerm. On Windows and macOS you can still put the computer to sleep yourself. Windows PCs with Modern Standby ignore the request on battery 5 minutes after the sleep timeout. For Linux desktops, see [linux.md](linux.md#differences). This is unrelated to [hibernating AI terminals](ai-clients.md#hibernation). |
| Change interface language | Under **Settings → General → Language**, choose **Follow system** (default), **简体中文**, or **English**. The system option uses Simplified Chinese for a Chinese system language and English otherwise. Changes apply immediately. Explicit choices persist across launches. Terminal output, AI conversations, and custom names stay unchanged. |

The default fonts depend on the system:

| Text | Windows | macOS |
| --- | --- | --- |
| Interface, sidebar, tabs, Markdown | Segoe UI | System font |
| Terminal | Consolas | SF Mono Terminal, SF Mono or Menlo |
| File preview | Cascadia Mono, or Consolas if missing | Menlo |

### Themes and contrast

**App** supports Light, Dark, System, Zed One Dark, Zed One Light, Dark+, Light+, Dark Modern, Light Modern, Kimbie Dark, Solarized Dark and Solarized Light. Both Zed-inspired presets include matching terminal palettes. Terminal themes also include Dracula and the original One Dark. The former terminal color scheme becomes the terminal default. Application-defined true colors and OSC palette overrides still take precedence within the grid.

Themes resolve in order from **This tab** to **Workspace**, **Terminals**, and finally **App**. **Inherit folder** clears a tab override. Folder rules match the workspace root within one location, so running `cd` keeps the same theme. **Inherit parent** removes the current rule and uses the nearest ancestor's theme. **Use terminal default** bypasses parent overrides. **Follow app** links the terminal default to the application theme. Switching tabs never changes the application theme. A tab override stays with that terminal when moved or restored from a saved layout.

ZoneTerm adjusts low-contrast text for display only. Body text and selected tabs target 5.5:1, dim text 3.5:1, inactive tabs 4:1, and tab controls and pane dividers 3:1. ANSI red and yellow foregrounds (including bright variants) use a 4.5:1 alert target even when dimmed. RGB colors carry no message type, so they follow the text style. If the background makes the target impossible, ZoneTerm chooses black or white for maximum contrast.

The terminal supports 16 ANSI colors, 256 colors, RGB true color, and Chinese IME preedit text. Stored colors and palette replies stay unchanged. Selections, block cursors, box drawing, block art, Braille patterns and Powerline separators retain their original colors.

## Settings and saved layouts

ZoneTerm keeps `settings.json`, `recent.json`, `pinned.json` and the record of usage popups, `usage.json`, in `%APPDATA%\N2N Terminal`, in `~/Library/Application Support/N2N Terminal` on macOS, or in `~/.config/zoneterm` on Linux. It tracks recent and pinned directories separately for each location.

ZoneTerm saves settings in the background and merges independent changes from other windows. Open windows pick up changes to settings, recent directories, pins and AI history automatically. Running shells and AI processes remain independent. Changes to auto-approval and clipboard access apply to new terminals only.

If `settings.json` is invalid or unreadable at startup, for example because of an unknown field, the window turns off auto-approval and AI session restore and does not overwrite the file. The window picks up the settings once you correct the file or restore access. On macOS, it does not notice a file that is [written in place](macos.md#known-limits). Start ZoneTerm again if nothing changes.

Each instance reserves the lowest available window number until it exits. The first uses `window.json` and `layouts.json`. Additional instances use matching pairs such as `window-2.json` and `layouts-2.json`. Reopening a free number restores its own placement and layout.

When you move or resize the window, ZoneTerm saves the monitor, position, restored size, and maximized state to `window.json`. On the next launch, it restores the window on that monitor. If the monitor is disconnected, the window opens centered on the primary display.

You can review terminal output after the shell exits. Closing the window releases its processes and saves the layout in `layouts.json`. If you launch ZoneTerm without a starting directory, it restores the active workspace and each workspace's tabs, working directories, split ratios, zoom, and focus. Empty workspaces remain empty. Older layouts are grouped by root directory when loaded.

For AI clients in a restored layout, see [Restore on startup](ai-clients.md#restore-on-startup).
