![ZoneTerm 示意图：本地终端、WSL 和 SSH 主机都在一个原生窗口里](assets/banner.png)

# ZoneTerm

**适用于 Windows、macOS 和 Linux 的原生终端，把 shell、SSH 主机和 AI 编程客户端放进同一个窗口。**

[![Release](https://img.shields.io/github/v/release/n2ns/zoneterm?style=flat&label=Release&color=007ec6)](https://github.com/n2ns/zoneterm/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/n2ns/zoneterm/total?style=flat&label=Downloads&color=2ea44f)](https://github.com/n2ns/zoneterm/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/n2ns/zoneterm/check.yml?branch=main&event=push&style=flat&label=CI)](https://github.com/n2ns/zoneterm/actions/workflows/check.yml)
[![License](https://img.shields.io/github/license/n2ns/zoneterm?style=flat&label=License&color=64748b)](LICENSE)
[![Stars](https://img.shields.io/github/stars/n2ns/zoneterm?style=flat&label=Stars&color=e3b341&logo=github)](#-star-增长记录)

ZoneTerm 按主机和目录给终端分组，下次启动时恢复原来的布局。Codex、Claude Code 等 AI 客户端工作时，你能看到哪个在忙、哪个已完成、哪个在等你。它用 Rust 编写，基于 GPUI 和 Alacritty 的终端引擎。

**[下载](https://github.com/n2ns/zoneterm/releases/latest)** · [快速开始](#快速开始) · [使用指南](docs/user-guide.md) · [AI 客户端](docs/ai-clients.md) · [SSH 主机](docs/ssh.md) · [开发](docs/development.md) · [English](README.md)

除本页外，其他文档目前只有英文版。

## 功能

- **一个目录一个工作区。** 每个工作区有自己的标签和窗格，可以左右并排、上下排列或排成 2×2。本机、WSL 和 SSH 主机上的工作区都在同一个侧栏里。
- **SSH 无需另外配置。** ZoneTerm 直接读取 SSH 配置里的主机，支持跳板机，并核对主机密钥。在受支持的主机上，还能浏览、预览和编辑文件。
- **AI 客户端状态一目了然。** 侧栏和标签显示 Codex、Claude Code、Pi、Antigravity CLI 和 OpenCode 的状态。按 F9 跳到等你最久的那个客户端。
- **额度随时可见。** 标题栏的几条横线显示 Claude Code、Codex 和 Antigravity 订阅还剩多少，快用完时弹窗提醒。
- **会话可以接着用。** ZoneTerm 按准确的会话 ID 恢复 AI 会话，可以在原标签里恢复，也可以在下次启动时恢复，从不猜测你要的是哪一个。
- **文件就在终端旁边。** 浏览目录，预览代码、Markdown 和图片，编辑文本文件，把文件拖到终端即可插入路径。
- **外观和按键随你设置。** 可以为整个应用、单个工作区或单个标签设置主题，也可以更换字体和快捷键。界面有简体中文和英文。

⭐ 如果 ZoneTerm 帮你省去了到处找终端的麻烦，欢迎在 [GitHub 上给 ZoneTerm 点个 Star](https://github.com/n2ns/zoneterm)。

## 支持的系统

| 系统 | 终端 | AI 客户端 |
| --- | --- | --- |
| Windows x64 | WSL、PowerShell、命令提示符、SSH 主机 | 五个都支持，可恢复会话 |
| macOS 11 或更高版本 | 本地 shell、SSH 主机 | Codex、Claude Code 和 Antigravity 可恢复会话，[Pi 和 OpenCode 功能较少](docs/ai-clients.md#support-by-location) |
| Linux x64，Wayland 或 X11 | 本地 shell、SSH 主机 | 五个都支持，可恢复会话 |

Linux 版是新加的，[测试还不多](docs/linux.md)。除 Windows 终端外，AI 功能要求登录 shell 是 Bash 或 zsh。详情见[各位置的支持情况](docs/ai-clients.md#support-by-location)。

## 快速开始

1. 安装 ZoneTerm：
   - **Windows：** 从[最新版本](https://github.com/n2ns/zoneterm/releases/latest)下载 `Setup.exe` 并运行。安装包没有数字签名，Windows 可能会提示发布者未知。
   - **Linux：** 在同一页面下载 `AppImage`，加上可执行权限后运行。[对系统的要求](docs/linux.md#appimage)见 Linux 文档。
   - **macOS：** 目前没有安装包，需要[从源码构建](docs/macos.md#building-and-testing-on-the-mac)。
2. 启动 ZoneTerm。在 Windows 上，它会打开默认的 WSL 发行版，没有 WSL 时打开 Windows shell。在 macOS 和 Linux 上，它会打开本地 shell。
3. 决定是否让 AI 客户端不经询问就执行操作。请先看[自动允许](#自动允许)。
4. 点击**工作区**标题栏的 **+** 打开目录，或选择**文件 → 连接 SSH 主机**。
5. 点击工作区旁边的 **+**，在其中再开一个 shell 或 AI 客户端。

## 自动允许

第一次启动时，ZoneTerm 会问你是否让 AI 客户端不经询问就执行操作。**在你开启之前，自动允许一直是关闭的。** 开启后，客户端可以不经确认就运行命令、删除文件、访问工作区以外的内容，所以只应在你信任的目录里使用。

你可以在**设置 → AI 助手 → AI 自动允许**里为每个客户端单独更改。已经打开的终端[沿用启动时的设置](docs/ai-clients.md#automatic-approval)。

## 文档

| 文档 | 内容 |
| --- | --- |
| [使用指南](docs/user-guide.md) | 位置、工作区、窗格、快捷键、文件、主题和设置 |
| [SSH 主机](docs/ssh.md) | 连接、主机密钥、登录、重新连接和主机上的辅助程序 |
| [AI 客户端](docs/ai-clients.md) | 各系统的支持情况、自动允许、状态、会话和休眠 |
| [AI CLI 快捷键](docs/cli-shortcuts.md) | AI 客户端的快捷键以及与 ZoneTerm 的冲突 |
| [macOS](docs/macos.md) | 差异、限制以及在 Mac 上构建 |
| [Linux 桌面](docs/linux.md) | 差异、限制、构建和测试 |
| [开发](docs/development.md) | 构建、打包和测试 |
| [架构](docs/architecture.md) | 模块、平台代码和 n2n-server |
| [TODO](TODO.md) | 未完成的工作和已知问题 |

## 安全

请按 [SECURITY.md](SECURITY.md) 的说明私下报告漏洞。

## ⭐ Star 增长记录

<a href="https://www.star-history.com/#n2ns/zoneterm&amp;Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=n2ns/zoneterm&amp;type=Date&amp;theme=dark">
    <img src="https://api.star-history.com/svg?repos=n2ns/zoneterm&amp;type=Date" alt="ZoneTerm Star 增长记录" width="100%">
  </picture>
</a>

## 许可证

ZoneTerm 采用 [Apache License 2.0](LICENSE) 许可证。`vendor/` 里的代码和二进制文件沿用各自的许可证。构建发布版时，会把 Rust 软件包、Rust 标准库和 musl 的许可证收集到可执行文件旁边的 `licenses` 目录，安装包里也包含这些许可证。

OpenAI、Claude 和 Antigravity 的图标来自 [LobeHub Icons](https://github.com/lobehub/lobe-icons) 的 `@lobehub/icons-static-svg` 1.107.0 版，见 [LICENSE-lobe-icons](assets/LICENSE-lobe-icons)。Pi 使用其[官方三色图标](https://pi.dev/logo-auto.svg)，OpenCode 使用其[品牌页面](https://opencode.ai/brand)提供的透明图标。这两个项目都采用 MIT 许可证，见 [LICENSE-pi](assets/LICENSE-pi) 和 [LICENSE-opencode](assets/LICENSE-opencode)。

产品名称和图标是各自所有者的商标。ZoneTerm 与这些所有者没有关联，也未获得其认可或赞助。
