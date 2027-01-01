![Illustration of ZoneTerm: local shells, WSL and SSH hosts in one native window](assets/banner.png)

# ZoneTerm

**A native terminal for Windows, macOS and Linux that keeps your shells, SSH hosts and AI coding clients in one window.**

[![Release](https://img.shields.io/github/v/release/n2ns/zoneterm?style=flat&label=Release&color=007ec6)](https://github.com/n2ns/zoneterm/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/n2ns/zoneterm/total?style=flat&label=Downloads&color=2ea44f)](https://github.com/n2ns/zoneterm/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/n2ns/zoneterm/check.yml?branch=main&event=push&style=flat&label=CI)](https://github.com/n2ns/zoneterm/actions/workflows/check.yml)
[![License](https://img.shields.io/github/license/n2ns/zoneterm?style=flat&label=License&color=64748b)](LICENSE)
[![Stars](https://img.shields.io/github/stars/n2ns/zoneterm?style=flat&label=Stars&color=e3b341&logo=github)](#-star-history)

ZoneTerm groups terminals by host and folder and brings the layout back when you start it again. While Codex, Claude Code and other AI clients work, it shows which ones are busy, finished or waiting for you. It is written in Rust with GPUI and the Alacritty terminal engine.

**[Download](https://github.com/n2ns/zoneterm/releases/latest)** · [Quick start](#quick-start) · [User guide](docs/user-guide.md) · [AI clients](docs/ai-clients.md) · [SSH hosts](docs/ssh.md) · [Development](docs/development.md) · [简体中文](README.zh-CN.md)

## Features

- **One workspace per folder.** Each workspace keeps its own tabs and panes: side by side, stacked or in a 2×2 grid. Workspaces on this computer, in WSL and on SSH hosts share one sidebar.
- **SSH without extra setup.** ZoneTerm reads the hosts from your SSH configuration, including jump hosts, and checks host keys. On supported hosts you can also browse, preview and edit files.
- **AI clients at a glance.** The sidebar and tabs show the status of Codex, Claude Code, Pi, Antigravity CLI and OpenCode. Press F9 to go to the client that has waited longest for your input.
- **Usage limits in view.** Lines in the title bar show what is left of your Claude Code, Codex and Antigravity subscriptions, and a popup tells you before one runs out.
- **Sessions that come back.** ZoneTerm resumes an AI session by its exact ID, in the same tab or at the next start. It never guesses which one you meant.
- **Files beside the terminal.** Browse folders, preview code, Markdown and images, edit text files and drop files on a terminal to insert their paths.
- **Your look and keys.** Set themes for the application, a workspace or a single tab, and change fonts and shortcuts. The interface is available in English and Simplified Chinese.

⭐ If ZoneTerm saves you from hunting for the terminal that waits for you, [star ZoneTerm on GitHub](https://github.com/n2ns/zoneterm).

## Platforms

| System | Terminals | AI clients |
| --- | --- | --- |
| Windows x64 | WSL, PowerShell, Command Prompt, SSH hosts | All five, with session restore |
| macOS 11 or later | Local shells, SSH hosts | Codex, Claude Code and Antigravity with session restore, [Pi and OpenCode with fewer features](docs/ai-clients.md#support-by-location) |
| Linux x64, Wayland or X11 | Local shells, SSH hosts | All five, with session restore |

Linux support is new and [has had little testing](docs/linux.md). AI features need Bash or zsh as the login shell, except in Windows terminals. See [support by location](docs/ai-clients.md#support-by-location) for the details.

## Quick start

1. Install ZoneTerm:
   - **Windows:** Download and run the `Setup.exe` from the [latest release](https://github.com/n2ns/zoneterm/releases/latest). It is not signed, so Windows may warn about an unknown publisher.
   - **Linux:** Download the `AppImage` from the same page, make it executable and run it. See [what it needs from the system](docs/linux.md#appimage).
   - **macOS:** [Build it from source](docs/macos.md#building-and-testing-on-the-mac). There is no download yet.
2. Start it. On Windows, it opens the default WSL distribution, or a Windows shell if there is no WSL. On macOS and Linux, it opens a local shell.
3. Decide whether AI clients may act without asking. See [automatic approval](#automatic-approval) first.
4. Click **+** in the **Workspace** header to open a folder, or choose **File → Connect to SSH Host**.
5. Click **+** beside a workspace to start another shell or an AI client in it.

## Automatic approval

At the first start, ZoneTerm asks whether AI clients may act without asking you. **Automatic approval stays off until you turn it on.** With it, a client can run commands, delete files and reach content outside the workspace without confirmation, so use it only in folders you trust.

You can change the choice for each client in **Settings → AI Agents → Auto-approve**. Terminals that are already open [keep the policy they started with](docs/ai-clients.md#automatic-approval).

## Documentation

| Document | Contents |
| --- | --- |
| [User guide](docs/user-guide.md) | Locations, workspaces, panes, shortcuts, files, themes and settings |
| [SSH hosts](docs/ssh.md) | Connecting, host keys, login, reconnecting and the helper on the host |
| [AI clients](docs/ai-clients.md) | Support by system, automatic approval, status, sessions and hibernation |
| [AI CLI shortcuts](docs/cli-shortcuts.md) | Shortcuts of the AI clients and conflicts with ZoneTerm |
| [macOS](docs/macos.md) | Differences, limits and building on a Mac |
| [Linux desktop](docs/linux.md) | Differences, limits, building and testing |
| [Development](docs/development.md) | Building, packaging and testing |
| [Architecture](docs/architecture.md) | Modules, platform code and n2n-server |
| [TODO](TODO.md) | Open work and known problems |

## Security

Report vulnerabilities privately, as [SECURITY.md](SECURITY.md) describes.

## ⭐ Star History

<a href="https://www.star-history.com/#n2ns/zoneterm&amp;Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=n2ns/zoneterm&amp;type=Date&amp;theme=dark">
    <img src="https://api.star-history.com/svg?repos=n2ns/zoneterm&amp;type=Date" alt="ZoneTerm Star History" width="100%">
  </picture>
</a>

## Licenses

ZoneTerm is licensed under the [Apache License 2.0](LICENSE). The code and binaries in `vendor/` keep their own licenses. A release build collects the licenses of the Rust packages, the Rust library and musl in `licenses` next to the executable, and the packages include them.

The OpenAI, Claude and Antigravity logos come from [LobeHub Icons](https://github.com/lobehub/lobe-icons), package `@lobehub/icons-static-svg` version 1.107.0. See [LICENSE-lobe-icons](assets/LICENSE-lobe-icons). Pi uses its [official three-color logo](https://pi.dev/logo-auto.svg). OpenCode uses the transparent logos from its [brand page](https://opencode.ai/brand). Both projects use the MIT License, see [LICENSE-pi](assets/LICENSE-pi) and [LICENSE-opencode](assets/LICENSE-opencode).

Product names and logos are trademarks of their respective owners. ZoneTerm is not affiliated with, endorsed by or sponsored by them.
