# N2N Terminal

N2N Terminal runs terminals of several systems and hosts in one window and keeps track of the AI clients in them. On Windows it opens PowerShell, the Command Prompt, WSL shells and terminals on SSH hosts. On macOS it opens local shells and SSH hosts. It is written in Rust with GPUI and `alacritty_terminal`.

## Features

- **Workspaces.** Each workspace has a root directory and its own tabs, selected terminal and pane layout, with side-by-side panes, stacked panes or a 2×2 grid. N2N restores them on the next start.
- **SSH hosts.** N2N connects to the hosts in your SSH configuration and opens their folders beside local ones.
- **AI clients.** Codex, Claude Code, Pi, Antigravity and OpenCode show their status in the sidebar and on tabs. N2N can resume their sessions, notify you when they finish or need input, and approve their requests automatically.
- **Files.** Browse folders, preview code, Markdown and images, and send paths to a terminal.
- **Customization.** Themes for the application, workspaces and single tabs, fonts and shortcuts. The interface is available in English and Simplified Chinese.

**Automatic approval is on by default** for new terminals. Clients may then run commands, delete files or access content outside the workspace without asking. Turn it off in **Settings → AI Agents → Auto-approve**, or read [how it works](docs/ai-clients.md#automatic-approval) first.

## Platforms

| System | Terminals | AI integration |
| --- | --- | --- |
| Windows x64 | WSL, SSH hosts, PowerShell, Command Prompt | In WSL and on SSH hosts, not yet in PowerShell and the Command Prompt |
| macOS 11 or later | Local shells, SSH hosts | Codex and Claude Code. The other clients need Bash and have [limits](docs/ai-clients.md#support-by-location) |

N2N does not run on Linux desktops. Linux is supported in WSL and on SSH hosts.

## Quick start

1. Build the program or a package as described in [docs/development.md](docs/development.md).
2. Start `n2n-terminal.exe`, or `N2N Terminal.app` on macOS. It opens the default WSL distribution, or Windows itself if there is no WSL. On macOS it opens a local shell.
3. Click **+** in the **Workspace** header to open a folder, or choose **File → Connect to SSH Host**.
4. Click **+** beside a workspace to start another shell or an AI client in it.

## Documentation

| Document | Contents |
| --- | --- |
| [User guide](docs/user-guide.md) | Locations, workspaces, panes, shortcuts, files, themes and settings |
| [SSH hosts](docs/ssh.md) | Connecting, host keys, login, reconnecting and the helper on the host |
| [AI clients](docs/ai-clients.md) | Support by system, automatic approval, status, sessions and hibernation |
| [AI CLI shortcuts](docs/cli-shortcuts.md) | Shortcuts of the AI clients and conflicts with N2N |
| [Development](docs/development.md) | Building, packaging and testing |
| [Architecture](docs/architecture.md) | Modules, platform code and n2n-server |
| [macOS](docs/macos.md) | Differences, limits and building on a Mac |
| [TODO](TODO.md) | Open work |

## Licenses

N2N Terminal is licensed under the [Apache License 2.0](LICENSE). The code and binaries in `vendor/` keep their own licenses. A release build collects the licenses of the Rust packages, the Rust library and musl in `licenses` next to the executable, and the installer and the macOS bundle include them.

The OpenAI, Claude, and Antigravity logos come from [LobeHub Icons](https://github.com/lobehub/lobe-icons), package `@lobehub/icons-static-svg` version 1.107.0. See [LICENSE-lobe-icons](assets/LICENSE-lobe-icons). Pi uses its [official three-color logo](https://pi.dev/logo-auto.svg). OpenCode uses the transparent logos from its [brand page](https://opencode.ai/brand). Both projects use the MIT License, see [LICENSE-pi](assets/LICENSE-pi) and [LICENSE-opencode](assets/LICENSE-opencode). The executable embeds the Windows application icon and session icons.

Product names and logos are trademarks of their respective owners. N2N Terminal is not affiliated with, endorsed by or sponsored by them.
