![ZoneTerm: local shells, WSL and SSH hosts in one native window](assets/banner.png)

# ZoneTerm

Open local shells, WSL distributions and SSH hosts in one window. ZoneTerm groups tabs by host and working directory and tracks AI clients where the shell supports it. The desktop app uses Rust, GPUI and `alacritty_terminal`.

[Build on Windows](docs/development.md#build-on-windows) · [Build on macOS](docs/macos.md#building-and-testing-on-the-mac) · [Build on Linux](docs/linux.md#building) · [Quick start](#quick-start) · [User guide](docs/user-guide.md)

## Features

- **Workspaces.** Each workspace has a root directory and its own tabs, selected terminal and pane layout, with side-by-side panes, stacked panes or a 2×2 grid. ZoneTerm restores them on the next start.
- **SSH hosts.** ZoneTerm connects to the hosts in your SSH configuration and opens their folders beside local ones.
- **AI clients.** Track Codex, Claude Code, Pi, Antigravity CLI and OpenCode in the sidebar and on tabs. Support for session restore and automatic approval [depends on the client and login shell](docs/ai-clients.md#support-by-location).
- **Files.** Browse folders, preview code, Markdown and images, edit text files, and send paths to a terminal.
- **Customization.** Themes for the application, workspaces and single tabs, fonts and shortcuts. The interface is available in English and Simplified Chinese.

**ZoneTerm asks about automatic approval at the first start** and leaves it off until you decide. With it, supported clients in new terminals may run commands, delete files or access content outside the workspace without asking. You can change the choice for each client in **Settings → AI Agents → Auto-approve**. Existing terminals [keep their original policy](docs/ai-clients.md#automatic-approval).

## Platforms

| System | Terminals | AI integration |
| --- | --- | --- |
| Windows x64 | WSL, SSH hosts, PowerShell, Command Prompt | In all of them |
| macOS 11 or later | Local shells, SSH hosts | Codex, Claude Code and Antigravity support restore. [Pi and OpenCode have fewer features](docs/ai-clients.md#support-by-location) |
| Linux x64, Wayland or X11 | Local shells, SSH hosts | As in WSL. [New and little tested](docs/linux.md) |

## Quick start

1. Follow the [Windows build instructions](docs/development.md#build-on-windows), the [macOS build instructions](docs/macos.md#building-and-testing-on-the-mac) or the [Linux build instructions](docs/linux.md#building).
2. On first launch, `zoneterm.exe` opens the default WSL distribution or a Windows shell if WSL is unavailable. On macOS and Linux, ZoneTerm opens a local shell.
3. Click **+** in the **Workspace** header to open a folder, or choose **File → Connect to SSH Host**.
4. Click **+** beside a workspace to start another shell or an AI client in it.

## Documentation

| Document | Contents |
| --- | --- |
| [User guide](docs/user-guide.md) | Locations, workspaces, panes, shortcuts, files, themes and settings |
| [SSH hosts](docs/ssh.md) | Connecting, host keys, login, reconnecting and the helper on the host |
| [AI clients](docs/ai-clients.md) | Support by system, automatic approval, status, sessions and hibernation |
| [AI CLI shortcuts](docs/cli-shortcuts.md) | Shortcuts of the AI clients and conflicts with ZoneTerm |
| [Development](docs/development.md) | Building, packaging and testing |
| [Architecture](docs/architecture.md) | Modules, platform code and n2n-server |
| [macOS](docs/macos.md) | Differences, limits and building on a Mac |
| [Linux desktop](docs/linux.md) | Differences, limits, building and testing |
| [TODO](TODO.md) | Open work |

## Security

Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes.

## Licenses

ZoneTerm is licensed under the [Apache License 2.0](LICENSE). The code and binaries in `vendor/` keep their own licenses. A release build collects the licenses of the Rust packages, the Rust library and musl in `licenses` next to the executable, and the packages include them.

The OpenAI, Claude, and Antigravity logos come from [LobeHub Icons](https://github.com/lobehub/lobe-icons), package `@lobehub/icons-static-svg` version 1.107.0. See [LICENSE-lobe-icons](assets/LICENSE-lobe-icons). Pi uses its [official three-color logo](https://pi.dev/logo-auto.svg). OpenCode uses the transparent logos from its [brand page](https://opencode.ai/brand). Both projects use the MIT License, see [LICENSE-pi](assets/LICENSE-pi) and [LICENSE-opencode](assets/LICENSE-opencode). The executable embeds the Windows application icon and session icons.

Product names and logos are trademarks of their respective owners. ZoneTerm is not affiliated with, endorsed by or sponsored by them.
