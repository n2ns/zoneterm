# AI CLI keyboard shortcuts in ZoneTerm

Checked on 2026-12-21 against the five [registered adapters](../engine/src/ai/adapters/mod.rs). The primary target is a Linux CLI in a Windows WSL terminal. The inventory covers published defaults and implementation-specific bindings where available. It excludes personal remaps, plugins, GUI-only controls and general-purpose Vim commands. A shortcut can depend on the active view or the terminal keyboard protocol. No interactive session was required to build this reference.

| Client | Local version | Reference |
|---|---|---|
| `codex` | 0.179.0 | [Codex](#codex) |
| `claude` | 2.1.353 | [Claude Code](#claude-code) |
| `pi` | 1.10.0 | [Pi](#pi) |
| `opencode` | 2.6.4 | [OpenCode](#opencode) |
| `agy` | 1.6.1 | [Antigravity CLI](#antigravity-cli) |

## Conflict check

A single binding in one context can block the same key in every other context. A blank in a published keymap does not guarantee that a shortcut is available in a shell, extension, other version or custom layout.

| Candidate | Known use in the five CLIs | Other considerations |
|---|---|---|
| `F8` / `F9` | [Codex voice and mute](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/keymap.rs#L2117-L2118) | [htop](https://github.com/htop-dev/htop/blob/main/htop.1.in) uses these for priority and signals |
| `Alt+A` / `Alt+S` | [OpenCode](#opencode) moves to the visual line start. [Antigravity](#antigravity-cli) opens its swarm board | Both are occupied |
| `Alt+Q` / `Alt+W` | [Pi on WSL](#pi) retrieves queued messages. [Claude Code](#claude-code) toggles the ultracode keyword via Meta+W | Alt usually sends Meta in a WSL terminal |
| `Alt+1` / `Alt+2` | No standalone default found in the checked CLI tables | [Bash Readline](https://www.gnu.org/software/bash/manual/html_node/Numeric-Arguments.html) uses Meta+digits for numeric arguments. Confirmed with `bind -q digit-argument` in the local shell |

### Existing ZoneTerm overlaps on Windows

ZoneTerm checks [configured actions](../src/shortcuts.rs) before [terminal key encoding](../src/keys.rs) in the [workspace handler](../src/workspace.rs). A bound key can be consumed even when the action has no target. Check **Settings → Shortcuts** to change or clear a binding. Some modified keys lose information in a traditional terminal even after a shortcut is cleared.

| ZoneTerm shortcut | ZoneTerm action | Examples of CLI actions it can mask |
|---|---|---|
| `Ctrl+N` | New terminal | Next history entry or list item in Claude Code and Codex, named-session filter in Pi |
| `Ctrl+F` | Find in terminal | Codex and OpenCode cursor right, Pi fullscreen search, Antigravity session grouping |
| `Ctrl+Tab` | Next terminal | OpenCode session navigation |
| `Ctrl+1` … `Ctrl+9` | Select workspace | OpenCode numbered tabs |
| `F8`, `F9` | Next completed AI task, next AI awaiting input | Codex voice and voice mute |
| `F11` | Full screen | None in the tables below |
| `Shift+Insert` | Paste | None in the tables below |
| `Shift+PageUp`, `Shift+PageDown` | Scroll the terminal | None in the tables below |

Windows leaves `Ctrl+O` and `Ctrl+P` available to the terminal by default. Use the workspace **+** to browse folders and the title bar search box to find terminals or directories.

Read the tables by context. A plus sign joins keys pressed together. A sequence such as `Ctrl+X Ctrl+S` starts with one chord, followed by a second. Letter case in key names does not imply Shift unless stated. Detailed bindings and sources follow.

## Codex

**0.179.0.** This section covers the Linux binary running in WSL. It follows the [built-in keymap](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/keymap.rs#L2053-L2448) and [reserved keys](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/keymap.rs#L3241-L3282). A binding can depend on the active surface, terminal protocol, feature availability or user overrides in `tui.keymap`. Some listed aliases send indistinguishable bytes in a traditional terminal.

**Collision check.** F8 toggles voice and F9 toggles mute. The default tables do not assign standalone Alt+A, Alt+S, Alt+Q, Alt+W, Alt+1 or Alt+2. A terminal can encode Alt as an Escape prefix, and other programs or custom keymaps can still claim these keys.

### Chat and application

| Keys | Default action |
| --- | --- |
| Enter / Tab | Submit / queue a prompt |
| ? | Toggle shortcut help at the empty prompt |
| Esc | Interrupt the current turn or backtrack from an empty prompt |
| Ctrl+C / Ctrl+D | Interrupt or quit / quit from an empty prompt |
| Ctrl+Z | Suspend on Unix |
| Ctrl+V or Ctrl+Alt+V | Paste an image |
| Shift+Tab | Cycle collaboration mode |
| Alt+Left / Alt+Right | Previous / next agent when agent navigation is active |
| Alt+, or Shift+Down | Decrease reasoning effort |
| Alt+. or Shift+Up | Increase reasoning effort |
| Shift+Left or Alt+Up | Edit a queued message |
| Shift+Right or Alt+Down | Go back in the prompt stack |
| Ctrl+] | Skip a question |
| Ctrl+R / Ctrl+S | Search history backward / forward |
| Ctrl+T / F3 | Open transcript / search transcript |
| F2 / F4 | Show warnings / focus activity |
| **F8 / F9** | Toggle voice / toggle voice mute |
| Ctrl+G / Ctrl+O | Open external editor / copy |
| Ctrl+L / Alt+R | Clear terminal / toggle raw output |
| Ctrl+/ | Toggle side conversation |
| `/`, `!`, `@`, `$` | Slash commands, shell commands, file paths, connector mentions |
| Esc or Left / Right / Enter | In transcript backtracking, select previous / next message / confirm editing |

### Composer and text editor

| Keys | Default action |
| --- | --- |
| Alt+Z or F7 / Alt+Shift+Z or Shift+F7 | Undo / redo. Native Windows builds use Ctrl instead of Alt for Z. |
| Ctrl+J, Ctrl+M, Enter, Shift+Enter, Alt+Enter | Editor newline aliases. In the main composer, submit takes precedence for Enter. |
| Left or Ctrl+B / Right or Ctrl+F | Move left / right |
| Up or Ctrl+P / Down or Ctrl+N | Move up / down |
| Alt+B, Alt+Left, Ctrl+Left / Alt+F, Alt+Right, Ctrl+Right | Previous / next word |
| Home, Ctrl+A, Super+Left / End, Ctrl+E, Super+Right | Line start / end |
| Backspace, Shift+Backspace, Ctrl+H | Delete backward |
| Delete, Shift+Delete, Ctrl+D | Delete forward |
| Alt+Backspace, Ctrl+Backspace, Ctrl+Shift+Backspace, Ctrl+W, Ctrl+Alt+H | Delete previous word |
| Alt+Delete, Ctrl+Delete, Ctrl+Shift+Delete, Alt+D | Delete next word |
| Ctrl+U or Super+Backspace / Ctrl+K | Cut to line start / end |
| Ctrl+Y | Reinsert cut text |

### Picker, transcript, agents and approvals

| Surface | Keys | Default action |
| --- | --- | --- |
| List | Up, Ctrl+P, Ctrl+K, k / Down, Ctrl+N, Ctrl+J, j | Move up / down |
| List | Left or Ctrl+H / Right or Ctrl+L | Move left / right |
| List | PageUp or Ctrl+B / PageDown or Ctrl+F | Previous / next page |
| List | Home / End | First / last item |
| List | Enter / Esc or Ctrl+C | Accept / cancel |
| Resume picker | Ctrl+T / Ctrl+E / Ctrl+O | Toggle transcript / expansion / density |
| Pager | Up or k / Down or j | Scroll up / down |
| Pager | PageUp, Shift+Space, Ctrl+B / PageDown, Space, Ctrl+F | Previous / next page |
| Pager | Ctrl+U / Ctrl+D | Half page up / down |
| Pager | Home / End | Top / bottom |
| Pager | q or Ctrl+C / Ctrl+T | Close pager / close transcript |
| Pager | F3 or `/` / m | Find / mark Markdown |
| Agents | Shift+Down or J / Shift+Up or K | Next / previous group |
| Agents | o / `/` or F3 | Resume / search |
| Agents | n / w / f / r | New task / new worktree / fork / rename |
| Agents | x / a / Backspace / h | Stop / archive / delete / hide |
| Agents | p / Ctrl+G | Toggle pin / grouping |
| Approval | Ctrl+A or Ctrl+Shift+A / o | Open full screen / open thread |
| Approval | y / a / p | Approve once / for session / for prefix |
| Approval | d / Esc or n / c | Deny / decline / cancel |

Picker-specific reservations are defined in [chords.rs](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/keymap/chords.rs#L32-L45).

### Two-step shortcuts

Press [Ctrl+X](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/keymap/leader.rs#L16-L24), release it, then press a second key within one second. [Implicit chords](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/keymap/chords/leader_defaults.rs#L28-L81) yield to explicit bindings. Pane actions and the agents shortcut require workspace mode.

| Second key | Default action |
| --- | --- |
| b / e / p / [ | Change host / choose cloud environment / open presets / select transcript |
| a / c / s / t | Open agents / focus main composer / sidebar content / sidebar tabs |
| w / - / o | Close sidebar tab / hide pane / hide all sidebars |
| Left or h / Right or l | Focus left / right pane |
| Shift+Tab, Up, k / Tab, Down, j | Move up / down in sidebar |
| z / r / = | Toggle pane zoom / resize / equalize widths |
| H / L | Move divider left / right |
| , / . | Minimize / maximize pane width |

### Optional Vim mode

Uppercase letters require Shift. These commands act in normal or operator mode. See the [Vim mappings](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/keymap.rs#L2210-L2358) and [Vim search defaults](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/tui/src/keymap/vim_search.rs#L14-L24).

| Keys | Default action |
| --- | --- |
| i or Insert / a / I / A | Insert / append / insert at start / append at end |
| o / O / R | Open below / above / enter replace mode |
| h j k l or arrows | Left, down, up, right |
| w / b / e / 0 / $ / G | Next word / previous word / word end / line start / line end / bottom |
| f F t T then a character | Find forward or backward, or stop just before the target |
| `/` / ? / n / N | Search forward / backward / next match / previous match |
| x / X / r / s / S | Delete under cursor / before cursor / replace / substitute character / substitute line |
| D / C / Y | Delete to end / change to end / yank line |
| p / P / . / u / Ctrl+R | Paste after / before / repeat last change / undo / redo |
| d, y, c then a motion or text object | Delete, yank or change. Use dd or yy for the line. |
| i or a after an operator | Select inner or surrounding text object. Supports w, W, parentheses or b, brackets, braces or B, double quotes, single quotes and backticks. |
| 1–9 / Esc | Begin a repeat count / cancel pending operator or object selection |

## Claude Code

Local CLI version **2.1.353**. These defaults come from Anthropic's rolling [keybinding reference](https://code.claude.com/docs/en/keybindings) and [interactive mode guide](https://code.claude.com/docs/en/interactive-mode). They have not been replayed against every context in this build. Check `~/.claude/keybindings.json` for overrides. A space between key combinations means press them in sequence. Meta generally means Alt on Linux and WSL, or Option configured as Meta on macOS.

**Collision check.** Claude uses **Alt+W** for the ultracode keyword. The references above do not list bare F8 or F9, Alt+A, Alt+S, Alt+Q, Alt+1 or Alt+2 as defaults. Extensions, shells and user bindings can still claim them.

### Prompt and session

| Keys | Effect |
| --- | --- |
| Enter / Ctrl+X Enter | Submit / queue behind the active turn even with a suggestion selected |
| Ctrl+Enter or Ctrl+X Ctrl+S | Send the queue and draft immediately. In shell mode the command stays queued. Use the chord if Ctrl+Enter arrives as Enter |
| Ctrl+J, backslash then Enter, Shift+Enter or Option+Enter | Insert a line break. Modified Enter needs terminal support |
| Esc | Interrupt, dismiss the current dialog, decline permission or clear footer focus |
| Esc twice | Save a nonempty draft to history and clear it, or open rewind from an empty prompt |
| Ctrl+C | Interrupt or clear the draft. Repeat at the idle prompt to exit |
| Ctrl+D | Delete forward in a draft. Press twice within 800 ms at an empty prompt to exit |
| Ctrl+Z | Suspend on Unix. Attached sessions detach instead |
| Ctrl+B or Ctrl+X Ctrl+B | Move the current task into the background |
| Ctrl+X Ctrl+K, repeated within 3 seconds | Stop background subagents and disable artifact auto-replies for this session |
| Ctrl+T / Ctrl+O / Ctrl+] | Toggle checklist / transcript / reopen the latest artifact |
| Ctrl+L or Cmd+K | Repaint the interface |
| Shift+Tab | Cycle permission mode. Native Windows without VT input uses Alt+M |
| Alt+P / Alt+O / Alt+T / Alt+W | Pick model / toggle fast mode / toggle thinking where supported / suppress or restore the ultracode keyword |
| Ctrl+G or Ctrl+X Ctrl+E | Edit the draft externally |
| Ctrl+S | Stash a draft, or recall it into an empty prompt |
| Ctrl+V, Alt+V on Windows or WSL, Cmd+V in iTerm2 | Paste an image. WSL accepts both Ctrl+V and Alt+V. Ordinary text paste depends on the terminal |
| Space, held or tapped | Record when [voice dictation](https://code.claude.com/docs/en/voice-dictation) is enabled. Esc or Ctrl+C cancels at the prompt |
| `/` or `!` at the start, `@`, `:`, `?` on empty input | Commands / shell mode / mentions / emoji / shortcut help |

### Editing, history and completion

| Keys | Effect |
| --- | --- |
| Ctrl+A / Ctrl+E | Start / end of logical line |
| Alt+B / Alt+F | Move by word |
| Ctrl+K / Ctrl+U / Ctrl+W | Cut to end / start / previous whitespace |
| Alt+D / Ctrl+Backspace (Windows) or Option+Delete (macOS) | Cut next / previous word |
| Ctrl+Y, then Alt+Y | Insert a cut, then cycle older cuts |
| Ctrl+_ or Ctrl+Shift+- | Undo typing |
| Up / Down or Ctrl+P / Ctrl+N | Move vertically, then browse history at the boundary. Up can also reclaim queued messages |
| Ctrl+R in classic mode | Search history. Repeat to step back, Tab or Esc to edit, Enter to execute, Ctrl+C to cancel |
| Ctrl+R in fullscreen mode | Search history. Up / Down select, Ctrl+S changes scope, Tab or Enter loads a draft, Esc cancels |
| Up / Down, Tab, Esc in completion | Navigate, accept, dismiss |

Claude reserves Ctrl+C and Ctrl+D. Ctrl+M, Ctrl+[, Ctrl+I and Ctrl+H overlap Enter, Escape, Tab and Backspace in terminal input. See [reserved shortcuts](https://code.claude.com/docs/en/keybindings#reserved-shortcuts).

### Dialogs and panels

| Context | Default keys and actions |
| --- | --- |
| Confirmation | Up / Down choose, Space toggles, Enter accepts, Esc declines. Tab toggles comments on supported answers or switches fast mode in `/fast`. Use `y` and `n` only where shown |
| Permission | Shift+Tab closes comments, grants a session-wide file permission where offered, or approves a plan. Ctrl+X R or Ctrl+X Ctrl+R reports an unwanted prompt. Ctrl+X Y allows a blocked command, Ctrl+X O allows once |
| Lists and rewind | Up / k / Ctrl+P and Down / j / Ctrl+N move, PageUp / PageDown page, Home / End jump, Enter accepts, Esc cancels |
| Tab strip and help | Tab / Right advances, Shift+Tab / Left goes back. Esc closes help |
| Attachments | Left / Right select, Backspace or Delete removes, Down or Esc exits |
| Footer | Left / Right and Up / Down or Ctrl+P / Ctrl+N navigate, Enter opens, Esc deselects, x stops or dismisses |
| Model and effort | Left / Right adjust, s applies for this session, Tab toggles ultracode on the effort slider |
| Theme and plugins | Theme uses Ctrl+T for highlighting and Ctrl+E to edit a custom theme. Plugins use Space to select, i to install, f to favorite |
| Settings | / searches, Enter or Space changes an option, Esc closes. Usage uses d / w for day / week, r retries, f applies offered fixes. In skills, t sorts by tokens |
| Above the prompt | Ctrl+X Ctrl+A collapses or expands, Ctrl+X Tab changes focus, Tab / Shift+Tab navigate, Up / Down select, Enter activates, Esc returns |
| Pane | Same focus controls plus Up / Down, PageUp / PageDown, Home / End to scroll. Ctrl+X then Left or Up grows, Right or Down shrinks, x closes |
| Diff dialog | Left / Right change source, Up / k and Down / j change file or scroll a line, Esc backs out. PageUp / PageDown move half a screen, Shift+Space or b / Space a full screen, g or Home / G or End jump |
| Diff panel | Ctrl+X b cycles the base. Ctrl+Up / Ctrl+Down or Alt+Up / Alt+Down scroll files |
| Transcript | q, Ctrl+C or Esc exits. Ctrl+E expands in classic mode. Fullscreen adds ? for help, { / } to jump prompts, [ for native scrollback, v for an external editor |
| Fullscreen | Wheel scrolls lines, PageUp / PageDown half pages, Ctrl+Home / Ctrl+End jump. Shift+arrows or Shift+Home / Shift+End extend selection. Ctrl+Shift+C or Cmd+C copies. Ctrl+] opens a link at the selection cursor |
| `/btw` | Up / Down scroll. Shift+Left / Shift+Right, [ / ], Tab / Shift+Tab browse answers. c copies, f forks locally, x clears earlier answers. Space, Enter or Esc closes |

### Agent view

In [agent view](https://code.claude.com/docs/en/agent-view), shortcuts apply to the selected session. Ctrl+S changes grouping, Ctrl+T pins, Ctrl+F searches, Ctrl+R renames, Ctrl+Up / Ctrl+Down or Alt+Up / Alt+Down jump groups, Shift+Up / Shift+Down reorder rows, and Enter on a group collapses it. Ctrl+G edits dispatch input externally. Ctrl+X stops a session. Press it again within two seconds to delete, or Esc to cancel the deletion.

Space previews a row. In the preview, number keys select an answer, Tab accepts a suggested reply and Enter sends it. Enter or Right on a row attaches. Left at an empty attached prompt returns to agent view. Ctrl+Z detaches to the starting screen. Double Ctrl+C or Ctrl+D also detaches at an empty prompt.

### Optional Vim editing

The [Vim mode reference](https://code.claude.com/docs/en/interactive-mode#vim-editor-mode) distinguishes upper and lower case. Here `X` in a motion is a target character.

| Mode | Keys and actions |
| --- | --- |
| Switch | Esc or Ctrl+[ enters normal mode. i / I, a / A, o / O insert, append or open a line. v / V select characters or lines |
| Motion | h j k l, Space, w e b, 0 ^ $, gg G, fX FX tX TX, `;` and comma, % for paired brackets, / for history |
| Normal editing | x deletes, rX replaces, s / S substitute, dd / cc / yy or Y act on lines, D / C act to line end. Use d, c or y with w, e, b, 0 or %. Other deletions include dfX, dtX, dj, dk, dgg and dG |
| Normal operations | p / P paste, >> / << indent or dedent, J joins, u undoes, . repeats |
| Text objects | i or a before w, W, a quote or an opening parenthesis, bracket or brace |
| Visual | d / x delete, y copies, c / s change, p / P paste, rX replaces, ~ / u / U change case, > / < indent or dedent, J joins, o swaps ends, v / V change or leave selection |

## Pi

**1.10.0 · `pi` running in WSL.** Checked the installed `@earendil-works/pi-coding-agent` and `pi-tui` key maps and the bundled [keybindings reference](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/docs/keybindings.md). The [application map](https://github.com/earendil-works/pi/blob/main/packages/coding-agent/src/core/keybindings.ts) overrides some [TUI defaults](https://github.com/earendil-works/pi/blob/main/packages/tui/src/keybindings.ts) on WSL. Run `/hotkeys` for the active editor and application keys. Overrides normally live in `~/.pi/agent/keybindings.json`.

### Pi prompt and session control

| Keys | Action |
|---|---|
| `Enter` · `Shift+Enter` or `Ctrl+J` | Send · insert a line break |
| `Tab` | Complete input |
| `Esc` | Interrupt a turn or dismiss a selection |
| `Ctrl+C` | Copy a selection, cancel a picker or clear the prompt. Repeat on empty input to exit |
| `Ctrl+D` · `Ctrl+Z` | Quit on empty input · suspend in WSL |
| `Ctrl+G` | Open the draft in an external editor |
| `Ctrl+V` or `Alt+V` | Paste clipboard content on WSL |
| `Ctrl+X` | Copy the selected tree message, fullscreen selection or latest reply. On the OAuth screen, copy the sign-in URL |
| `Ctrl+Q` · `Alt+Q` | Queue a follow-up · pull queued messages back into the editor |
| `Ctrl+L` | Pick a model |
| `Ctrl+P` · `Alt+P` | Next · previous model |
| `Shift+Tab` · `Ctrl+S` | Cycle thinking level · save the selection in the picker |
| `Ctrl+T` · `Ctrl+O` | Toggle thinking blocks · toggle tool details |

### Pi editing and fullscreen

| Keys | Action |
|---|---|
| `Up` / `Down` | Move by line, then through input history at the edges |
| `Left` / `Right` or `Ctrl+B` / `Ctrl+F` | Move one character |
| `Alt+Left` / `Alt+Right`, `Ctrl+Left` / `Ctrl+Right` or `Alt+B` / `Alt+F` | Move one word |
| `Home` / `End` or `Ctrl+A` / `Ctrl+E` | Line start / end |
| `Ctrl+]` · `Ctrl+Alt+]` | Seek a character forward · backward |
| `Backspace` or `Shift+Backspace` | Erase the character before the cursor |
| `Delete`, `Shift+Delete` or `Ctrl+D` | Erase the character under the cursor |
| `Ctrl+W` or `Alt+Backspace` · `Alt+D` or `Alt+Delete` | Delete a word backward · forward |
| `Ctrl+U` · `Ctrl+K` | Delete to line start · end |
| `Ctrl+Y` · `Alt+Y` | Insert the last deletion · rotate through earlier deletions |
| `Alt+Z` | Undo in WSL |
| `PageUp` / `PageDown` | Page through the editor, list or fullscreen transcript. The editor also accepts `Ctrl+PageUp` / `Ctrl+PageDown` |
| `Ctrl+Up` / `Ctrl+Down` | Previous / next marked prompt in fullscreen on WSL |
| `Ctrl+Home` / `Ctrl+End` | Transcript start / live end |
| `Ctrl+F` | Fullscreen search on WSL |
| `Enter` or `Ctrl+G` · `Shift+Enter` or `Ctrl+Shift+G` · `Esc` | Next match · previous match · close search |

### Pi pickers

| Context | Keys | Action |
|---|---|---|
| Selection | `Up` / `Down`, `Enter`, `Esc` or `Ctrl+C` | Navigate, accept, cancel |
| Session picker | `Ctrl+P`, `Ctrl+S`, `Ctrl+N` | Toggle paths, sorting, named sessions |
| Session picker | `Ctrl+R`, `Ctrl+D`, `Ctrl+Backspace` | Rename, delete, delete only if search is empty |
| Tree | `Ctrl+Left` or `Alt+Left` · `Ctrl+Right` or `Alt+Right` | Fold or go back · expand or go forward |
| Tree | `Shift+L`, `Shift+T` | Edit a label, toggle timestamps |
| Tree | `Ctrl+D`, `Ctrl+T`, `Ctrl+U`, `Ctrl+L`, `Ctrl+A` | Default filter, hide tools, user only, labeled only, all |
| Tree | `Ctrl+O` / `Ctrl+Shift+O` | Cycle filters forward / backward |
| Model list | `Ctrl+A`, `Ctrl+X`, `Ctrl+P` | Enable matches, clear matches, toggle provider |
| Model list | `Alt+Up` / `Alt+Down`, `Ctrl+S` | Reorder models, save |

On macOS and non-WSL Linux the queue pair is `Alt+Enter` / `Alt+Up`, previous model is `Ctrl+Shift+P`, paste is `Ctrl+V`, undo is `Ctrl+-` and fullscreen search is `Ctrl+Shift+F`. Fullscreen prompt jumps additionally accept `Ctrl+Shift+Up` / `Ctrl+Shift+Down` there. Native Windows uses `Ctrl+Z` for undo and has no suspend binding. Pi leaves new, tree, fork and resume session actions unbound by default.

## OpenCode

The [v2.6.4 TUI keymap](https://github.com/anomalyco/opencode/blob/v2.6.4/packages/tui/src/config/keybind.ts) defines 197 entries with defaults, counting the leader and each numbered slot separately. The tables group these by context. The [online guide](https://opencode.ai/docs/cli/keybinds/) can differ from this release. Check `keybinds` in `cli.json` for overrides. Plugins and tools running in a nested terminal may add shortcuts.

**Conflict check.** `Alt+A` moves to the start of a visual line. The tagged map has no default for `F8`, `F9`, `Alt+S`, `Alt+Q`, `Alt+W`, `Alt+1` or `Alt+2`. ZoneTerm's default `Ctrl+Tab`, `Ctrl+F` and `Ctrl+1`–`Ctrl+9` overlap with OpenCode actions.

`L` below means press and release `Ctrl+X` before the next key. Commas separate alternatives. Slashes pair shortcuts with actions in the same order. Key availability depends on the active pane, mode and terminal protocol.

### App, sessions and models

| Keys | Action or context |
| --- | --- |
| `Ctrl+P`, `Ctrl+Shift+P`, `Super+K` | Command palette |
| `Ctrl+C`, `Ctrl+D`, `L Q` | Exit when the current input or queue does not consume the key |
| `Ctrl+Z` / `Ctrl+L` | Suspend / clear screen in Mini |
| `L B` / `L S` / `L E` | Sidebar / status / external prompt editor |
| `L Left` / `L Right` | Focus session / right pane |
| `L T` / `L Down` / `L Up` | Toggle / choose / close terminal |
| `L N` / `L L` / `Ctrl+O` | New session / all sessions / recent sessions and projects |
| `Ctrl+Tab`, `Alt+Down` / `Ctrl+Shift+Tab`, `Alt+Up` | Next / previous session tab |
| `Alt+Shift+Down` / `Alt+Shift+Up` | Next / previous unread tab |
| `Ctrl+I` / `L W` / `Ctrl+Shift+T` | Forward in tab history / close tab / reopen tab |
| `L 1`–`L 9` | Session quick slots 1–9 or numbered tabs, depending on context |
| `Ctrl+1`–`Ctrl+9` / `Ctrl+0`, `L 0` | Tabs 1–9 / tab 10 |
| `L G` / `L X` / `L C` | Timeline / export to editor / compact |
| `L F`, `Super+F` | Search session |
| `Ctrl+R` / `Ctrl+D` / `Ctrl+F` | Rename / delete / pin or unpin a session in the list |
| `Esc` / `Ctrl+B` | Interrupt / move a blocking tool to the background |
| `Down` / `Left` / `Right` / `Up` | Subagent picker / previous child / next child / parent |
| `L M` / `F2` / `Shift+F2` | Model list / next recent model / previous recent model |
| `Ctrl+A` / `Ctrl+F` / `Ctrl+U` | Model dialog provider list / favorite / usage |
| `L A` / `Shift+Tab` / `Ctrl+T` | Agent list / cycle agent / cycle variant |
| `L I` / `L P` / `L O` | Session media or prompt images / play or pause picture-in-picture / expand video |

### Transcript and input

| Keys | Action or context |
| --- | --- |
| `PageUp`, `Ctrl+Alt+B` / `PageDown`, `Ctrl+Alt+F` | Page up / down, including keypad page keys |
| `Ctrl+Alt+Y` / `Ctrl+Alt+E` | Line up / down |
| `Ctrl+Alt+U` / `Ctrl+Alt+D` | Half page up / down |
| `Ctrl+G`, `Home`, `Alt+Home` / `Ctrl+Alt+G`, `End` | First / last, including keypad Home and End |
| `Super+Alt+[` / `Super+Alt+]` / `Alt+End` | Previous / next / last user message |
| `L Y` / `L U` / `L R` | Copy / undo / redo message |
| `L Enter` / `L Q` | Queue a prompt / manage queued prompts |
| `Ctrl+U` / `Ctrl+D` | Undo / delete a queued prompt. `Ctrl+D` also deletes a stash entry |
| `Ctrl+C` / `Ctrl+V` | Clear prompt / paste when the terminal forwards the key |
| `Enter` / `Shift+Enter`, `Ctrl+Enter`, `Alt+Enter`, `Ctrl+J` | Submit / insert newline |
| Arrows / `Shift` + arrows | Move / extend selection. Up and Down also browse prompt history |
| `Ctrl+B` / `Ctrl+F` | Move left / right |
| `Ctrl+A` / `Ctrl+E` | Logical line start / end. Add Shift to select |
| `Alt+A` / `Alt+E` | Visual line start / end. Add Shift to select |
| `Shift+Home` / `Shift+End` / `Super+A` | Select to buffer start / end / select all |
| `Ctrl+Shift+D` / `Ctrl+U` / `Ctrl+K` | Delete line / to line start / to line end |
| `Backspace`, `Shift+Backspace` / `Delete`, `Shift+Delete`, `Ctrl+D` | Delete backward / forward |
| `Ctrl+-`, `Super+Z` / `Ctrl+.`, `Super+Shift+Z` | Undo / redo in the input |
| `Alt+B`, `Alt+Left`, `Ctrl+Left` / `Alt+F`, `Alt+Right`, `Ctrl+Right` | Previous / next word. Add Shift to the Alt combinations to select |
| `Ctrl+W`, `Ctrl+Backspace`, `Alt+Backspace` / `Alt+D`, `Alt+Delete`, `Ctrl+Delete` | Delete previous / next word |

### Pickers and dialogs

| Context | Keys and actions |
| --- | --- |
| Composer | `Up` / `Down` move through subagents, shells, scripts or terminals. `Ctrl+D` interrupts a subagent, kills a shell or cancels a script. `Enter` selects a subagent, shell or terminal. Terminal lists also accept `K` / `J` |
| Selection dialogs and autocomplete | `Up`, `Ctrl+P` previous. `Down`, `Ctrl+N` next. `Enter` selects or confirms. Dialogs support `PageUp`, `PageDown`, `Home`, `End`. Autocomplete uses `Tab` to complete and `Esc` to dismiss |
| Integration dialog | `Ctrl+R` rename, `Ctrl+D` delete, `Tab` copy |
| Worktree and move dialogs | `Tab` generates a worktree name. In Move Session use `Ctrl+A` new, `Ctrl+M` move, `Ctrl+D` delete, `Ctrl+R` refresh |
| Permissions, MCP and plugins | `Ctrl+F` toggles the full permission prompt. `Space` toggles MCP or shows plugin errors. `Enter` toggles a plugin, `Ctrl+U` updates and `Ctrl+R` checks |
| Which-Key | Hold `Ctrl+Alt` with `K` to toggle, `Shift+K` for layout or `Shift+P` for pending keys. With the same modifiers use `Left` or `[` / `Right` or `]` for groups, `Up` or `P` / `Down` or `N` to scroll, `PageUp` / `PageDown` for pages, `Home` / `End` for boundaries |

### OpenCode diff viewer

| Keys | Action |
| --- | --- |
| `Esc`, `q` / `?`, `Shift+?`, `Shift+/` | Close / show help |
| `k`, `Up` / `j`, `Down` | Move up / down |
| `PageUp`, `Ctrl+B` / `PageDown`, `Ctrl+F` | Page up / down |
| `Ctrl+U` / `Ctrl+D` | Half page up / down |
| `g g`, `Home` / `Shift+G`, `End` | First / last |
| `[` / `]` | Previous / next hunk |
| `p`, `Alt+Up` / `n`, `Alt+Down` | Previous / next file |
| `b` / `s` / `d` | File tree / single patch / comparison scope |
| `v` / `f` / `m` | Split or unified / full screen / mark or unmark reviewed |

## Antigravity CLI

**1.6.1 · `agy`.** Checked the installed `agy changelog`, Google's [CLI reference](https://antigravity.google/docs/cli/reference/), [features](https://antigravity.google/docs/cli/features/) and [CLI release notes](https://antigravity.google/docs/changelog/?tab=cli). These cover the terminal UI. The IDE, Agent Manager desktop application and Remote Control web interface have their own shortcuts. Use `/help` and `/keybindings` for the current build. Account features, rendering mode and user overrides can change availability.

### Antigravity prompt and global controls

| Keys | Action |
|---|---|
| `Esc` | Close a panel or stop the current turn |
| `Esc` twice with an idle empty prompt | Browse the transcript in fullscreen or choose a prompt to rewind in inline mode |
| `Ctrl+C` · `Ctrl+D` | Interrupt, or press twice while idle to exit · quit with an empty prompt or delete forward in a draft |
| `Ctrl+L` | Redraw the screen |
| `Enter` · `Shift+Enter` or `Ctrl+J` | Submit or confirm · insert a line break |
| `Shift+Tab` | Change execution mode |
| `Tab` | Accept the selected command completion |
| `Ctrl+G` | Edit the prompt externally |
| `Alt+M` | Send once using the opposite of the current queue setting |
| `Ctrl+B` | Background a running shell command |
| `Ctrl+V` | Paste clipboard media or content. Native Windows also documents `Alt+V` |
| `Ctrl+C` / `Ctrl+X` with a fullscreen prompt selection | Copy / cut selected text |
| `Ctrl+A` / `Ctrl+E` | Move to line start / end |
| `Alt+B` / `Alt+F`, `Ctrl+Left` / `Ctrl+Right` or `Alt+Left` / `Alt+Right` | Move one word |
| `Ctrl+W` or `Alt+Backspace` · `Alt+D` | Delete a word backward · forward |
| `Backspace` / `Delete` | Erase before / at the cursor. Kitty protocol also recognizes `Shift+Backspace` |
| `Ctrl+_` or `Ctrl+Shift+-` · `Ctrl+Shift+Z` | Undo · redo. Some terminal protocols also support `Ctrl+Z` for undo |
| `Ctrl+S` or `Ctrl+Enter` | Submit from Vim Normal mode |
| `Ctrl+O` · `Ctrl+R` | Toggle tool details · review artifacts |
| `F5` · `F6` · `Shift+F6` · `F7` | Dictate · start voice or toggle mute · toggle mute · end voice |

### Antigravity agents, approvals and panels

| Context | Keys | Action |
|---|---|---|
| Agent View | `Alt+[` / `Alt+]` | Open Agent View and step between list, split and conversation layouts |
| Subagents | `Alt+J` | Go to a subagent waiting for approval |
| Subagents | `Ctrl+K` | Can approve the pending action immediately. For a question, open its picker. The subagent view also accepts `a` for questions |
| Swarm | `Alt+S` · `Alt+X` | Show the live board · remove the completed swarm row |
| Confirmation | `Y` / `N` | Accept / reject |
| Artifact review | `Shift+A` | Approve all artifacts |
| Menus | `Up` / `Down`, `Left` / `Right`, `Enter` | Move selection, change pages, choose |
| Scrolling | `PageUp` / `PageDown`, `Shift+Up` / `Shift+Down` | Scroll a page or half page |
| Session picker | `Ctrl+F`, `F2`, `F4` | Group by workspace, rename, delete |
| Transcript | `[` / `]`, `/`, `c`, `r` | Previous / next prompt, search, copy focused prompt, rewind the chat |
| Diff | `/`, `Enter`, `n` / `Shift+N` | Search, jump to first match, next / previous match or change |
| Diff | `Left` / `Right`, `f`, `Ctrl+O` | Switch files, toggle whole file, fold a hunk |
| Artifact viewer | `Ctrl+U` / `Ctrl+D`, `n` / `Shift+N`, `Ctrl+=` / `Ctrl+-` | Half-page scroll, navigate matches, zoom supported images |
| Plugin discovery | `Ctrl+E`, `[` / `]` | Expand a shelf, navigate shelves |
