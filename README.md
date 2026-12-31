<p align="center">
  <img src="resources/icons/app.png" width="80" height="80" alt="Clash of Rust 图标">
</p>
<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="resources/icons/wordmark-dark.svg">
    <img src="resources/icons/wordmark-light.svg" width="348" alt="Clash of Rust">
  </picture>
</h1>

<p align="center">
  <a href="README.en.md" lang="en">English</a>
</p>
<p align="center">原生界面 · 命令行 · 应用分流 · 网络诊断</p>
<p align="center">
  <a href="https://github.com/Fu021/Clash-of-Rust/releases/latest"><img src="https://img.shields.io/github/v/release/Fu021/Clash-of-Rust?label=stable&amp;color=2b9b78" alt="最新正式版"></a>
  <a href="https://github.com/Fu021/Clash-of-Rust/releases"><img src="https://img.shields.io/github/v/release/Fu021/Clash-of-Rust?include_prereleases&amp;sort=date&amp;label=latest&amp;color=c77d45" alt="最新发布（含预发布）"></a>
  <a href="https://github.com/Fu021/Clash-of-Rust/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Fu021/Clash-of-Rust/ci.yml?branch=main&amp;label=CI" alt="main 分支 CI 状态"></a>
  <a href="https://github.com/Fu021/Clash-of-Rust/releases"><img src="https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/total?label=downloads&amp;color=577cad" alt="全部版本累计下载次数"></a>
</p>
<p align="center">
  <a href="https://cor.fu021.uk/"><img src="resources/icons/website-button.svg" width="176" height="44" alt="访问项目网站：功能介绍与软件下载"></a>
  <a href="https://cor.fu021.uk/download"><img src="resources/icons/download-button.svg" width="136" height="44" alt="下载安装：选择平台与架构"></a>
</p>

Clash of Rust 是基于 **Rust + Slint + mihomo** 的原生代理客户端，支持 Windows、macOS、Linux 和 Android。

- **关窗即释放界面内存**：关闭窗口后界面进程随即退出，只留后台和托盘，客户端约占 21 MiB（[测量条件](#内存占用)）。
- **三种操作方式，一个后台**：桌面界面、终端界面和 `cor` 命令行共用后台与设置，服务器上可通过 SSH 使用。
- **Android 按应用选线路**：Android 10+ 可为单个应用指定直连、策略组或节点。
- **内置网络检测**：检查出口 IP 以及 GitHub、AI 和流媒体的连通性，结果可导出报告。

## 界面预览

| 浅色首页 | 深色首页 |
| --- | --- |
| [![浅色首页](website/src/assets/app-home.webp)](website/src/assets/app-home.webp) | [![深色首页](website/src/assets/app-home-dark.webp)](website/src/assets/app-home-dark.webp) |

画面来自 0.7.7 正式版的桌面组件预览，更多页面见[官网](https://cor.fu021.uk/)。

## 安装与使用

下表为 **0.7.7 正式版**。`.sha256` 校验文件见[下载页](https://cor.fu021.uk/download)，预发布和历史版本见 [GitHub Releases](https://github.com/Fu021/Clash-of-Rust/releases)。

| 平台 | 安装包与下载次数 |
| --- | --- |
| **Windows** | [![Windows Setup x64](docs/releases/badges/windows-x64.svg)][windows-x64] [![Windows x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-windows-x64-setup.exe?label=downloads&displayAssetName=false)][windows-x64]<br>[![Windows Setup ARM64](docs/releases/badges/windows-arm64.svg)][windows-arm64] [![Windows ARM64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-windows-arm64-setup.exe?label=downloads&displayAssetName=false)][windows-arm64] |
| **Linux** | [![Linux DEB x64](docs/releases/badges/linux-x64.svg)][linux-deb-x64] [![Linux DEB x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-linux-amd64.deb?label=downloads&displayAssetName=false)][linux-deb-x64]<br>[![Linux DEB ARM64](docs/releases/badges/linux-arm64.svg)][linux-deb-arm64] [![Linux DEB ARM64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-linux-arm64.deb?label=downloads&displayAssetName=false)][linux-deb-arm64]<br>[![Linux RPM x64](docs/releases/badges/linux-rpm-x64.svg)][linux-rpm-x64] [![Linux RPM x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-linux-x86_64.rpm?label=downloads&displayAssetName=false)][linux-rpm-x64]<br>[![Linux RPM ARM64](docs/releases/badges/linux-rpm-arm64.svg)][linux-rpm-arm64] [![Linux RPM ARM64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-linux-aarch64.rpm?label=downloads&displayAssetName=false)][linux-rpm-arm64]<br>[![Linux Arch pkg x64](docs/releases/badges/linux-arch-x64.svg)][linux-arch-x64] [![Linux Arch x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-linux-x86_64.pkg.tar.zst?label=downloads&displayAssetName=false)][linux-arch-x64] |
| **macOS**<br>14+ | [![macOS DMG Apple Silicon](docs/releases/badges/macos-arm64.svg)][macos-arm64] [![macOS Apple Silicon downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-macos-arm64.dmg?label=downloads&displayAssetName=false)][macos-arm64]<br>[![macOS DMG Intel x64](docs/releases/badges/macos-x64.svg)][macos-x64] [![macOS Intel x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-macos-x64.dmg?label=downloads&displayAssetName=false)][macos-x64] |
| **Android**<br>8.0+ | [![Android APK ARM64](docs/releases/badges/android-arm64.svg)][android-arm64] [![Android ARM64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-android-arm64.apk?label=downloads&displayAssetName=false)][android-arm64]<br>[![Android APK ARMv7](docs/releases/badges/android-armv7.svg)][android-armv7] [![Android ARMv7 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-android-armv7.apk?label=downloads&displayAssetName=false)][android-armv7]<br>[![Android APK x64](docs/releases/badges/android-x64.svg)][android-x64] [![Android x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.7/Clash-of-Rust-0.7.7-android-x64.apk?label=downloads&displayAssetName=false)][android-x64] |

[windows-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-windows-x64-setup.exe
[windows-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-windows-arm64-setup.exe
[linux-deb-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-linux-amd64.deb
[linux-deb-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-linux-arm64.deb
[linux-rpm-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-linux-x86_64.rpm
[linux-rpm-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-linux-aarch64.rpm
[linux-arch-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-linux-x86_64.pkg.tar.zst
[macos-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-macos-arm64.dmg
[macos-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-macos-x64.dmg
[android-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-android-arm64.apk
[android-armv7]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-android-armv7.apk
[android-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.7/Clash-of-Rust-0.7.7-android-x64.apk

- **Windows**：运行安装程序，完成后可直接启动。已在 Windows 11（x64 / ARM64）和 Windows Server 2025（x64）上测试。
- **Linux**：按发行版选择 DEB、RPM 或 Arch 原生包，命令见[安装与校验](https://cor.fu021.uk/download#linux)。已在 Ubuntu 20.04+、Debian、Linux Mint、Pop!_OS、Zorin OS、Fedora、openSUSE 和 Arch Linux 上测试。
- **macOS**：将 DMG 内的应用拖入「应用程序」，或双击 `Install and Open.command` 安装并打开。已在 macOS 15.7.9（Intel）和 26.7.2（Apple Silicon）上测试。
- **Android**：多数手机和平板选 ARM64。安装 APK 后，首次连接时允许 VPN 授权。已在 Android 8.0 至 16 的 11 个 x86_64 模拟器版本上测试。

### 开始使用

1. 在「订阅」页导入订阅。
2. 在「代理」页选择节点。
3. 回到首页，启用系统代理或 TUN。Android 直接连接 VPN。

详细步骤见[使用指南](https://cor.fu021.uk/guide)。

### 升级、卸载与安全提示

升级保留订阅和设置。Windows 卸载时默认保留数据，可主动勾选删除。如遇 Defender 告警，用 PowerShell 的 `Get-FileHash` 核对安装包和发布附带的 SHA256。若摘要不匹配或告警未核实，先暂停安装。

## 功能一览

**日常使用**

- 托盘切换节点和代理方式，显示节点延迟与速度，支持登录后自启动（Linux 可开机即启动）、单实例和窗口位置记忆。
- 简体中文与英文，深浅与自定义主题、强调色、宫格与列表布局，适配手机和平板。桌面端可选硬件加速。
- 内置 mihomo 与 Geo 数据。更新时可查看进度和取消，安装前核对 SHA256。默认只检查正式版。
- Mihomo 内核管理：桌面端可添加、切换和删除官方正式版内核，新内核启动失败时自动恢复原来的版本。
- 局域网共享：让同一网络中的其他设备使用代理，默认关闭并启用密码。

**分流与订阅**

- Android 应用分流：纳入或排除应用，Android 10+ 可为单个应用指定线路。
- 查看订阅原始或运行 YAML，用[全局覆写](docs/subscriptions.md#全局-yaml-覆写)为各订阅共用规则集、规则、DNS、自建节点和 TUN/VPN 排除网段。
- 在 DNS 覆盖中管理 Fake-IP 和排除项。

**检测与保护**

- [网络工具箱](docs/network-tools.md)：检查出口 IP 及 GitHub、AI 和流媒体连通性，支持筛选、重测和导出报告。
- [Claude 保护](docs/claude-protection.md)：检查地区、DNS、WebRTC 和项目配置。开启后锁定节点和网络修改，启用 TUN、加密 DNS 与异常连接拦截，关闭后恢复设置。

## 命令行

桌面安装包均附带 `cor`，可在没有图形界面的服务器上使用。

| 命令 | 作用 |
| --- | --- |
| `cor` | 打开终端界面，支持键盘、鼠标点击和滚轮 |
| `cor start` | 在后台启动，关闭终端后继续运行 |
| `cor proxy tun` | 启用 TUN，首次开启可能需要系统授权 |
| `cor help` | 查看全部命令 |
| `cor agent guide` | 供 AI Agent 阅读的内置指南 |

<p align="center">
  <a href="docs/images/tui-0.7.7.png"><img src="docs/images/tui-0.7.7.png" width="720" alt="0.7.7 正式版的终端界面首页"></a>
</p>

Windows 安装器默认将 `cor` 加入 PATH。macOS 从「应用程序」打开一次后，会为当前用户配置 PATH。之后打开新的登录终端即可运行 `cor`。完整说明见 [CLI 与 TUI 文档](docs/cli.md)。

## 内存占用

**0.7.7** 在 Ubuntu 22.04 x64 上的 PSS 测量值，单位 MiB。配置含 100 个节点和 1,000 条规则，关闭代理，无业务流量。

| 场景 | 客户端 | 客户端与内核合计 |
| --- | ---: | ---: |
| 打开桌面首页 | 54.20 | 100.75 |
| 关闭窗口、驻留托盘 | 21.08 | 67.96 |
| 纯命令行后台 | 15.19 | 59.14 |

默认关闭硬件加速，开启后窗口打开期间占用会增加。实际占用随设备、配置和流量变化。其他场景、硬件加速和测量方法见[完整内存数据](docs/memory-usage.md)。

## 反馈与贡献

通过 [Issue 表单](https://github.com/Fu021/Clash-of-Rust/issues/new/choose)提交问题或建议。遇到故障，可从报错通知或日志页选择「导出诊断」，也可运行 `cor diagnose --output cor-diagnose.json`。确认 JSON 可分享后，将它附到问题表单。

欢迎 AI 辅助的 PR，提交前请阅读[贡献指南](.github/CONTRIBUTING.md)并完成适用的本地验证。其他使用和开发资料见[文档导航](docs/README.md)。

## 编译与打包

准备 Rust stable、Python 3.11+ 和原生工具链。Windows 使用 MSVC，macOS 使用 Xcode Command Line Tools，Linux 需要 C/C++、pkg-config 及 GLib、Fontconfig/FreeType、XKB、Wayland/X11 开发库。在仓库根目录运行以下命令。

```sh
python3 scripts/prepare-resources.py
cargo build --target-dir target/desktop -p clash-of-rust -p clash-desktop-ui -p clash-cli --bins --locked
```

桌面程序生成在 `target/desktop/debug/`，桌面宿主与界面程序需放在同一目录。打包、Android 构建和 CI 产物见[本地构建与预览](docs/workflows/local-development.md)及 [CI 说明](docs/workflows/ci.md)。

## License

原创代码采用 [GPL-3.0-only](LICENSE)，复用及派生的 RegionRestrictionCheck IP 检测代码保留 [AGPL-3.0-only](resources/ip-check/SOURCE.md)。组合发行遵守 GPLv3/AGPLv3 第 13 条，包括适用时向远程网络用户提供完整对应源码。mihomo 与 Slint 按 GPL-3.0 使用，其他来源见[第三方声明](resources/THIRD-PARTY-NOTICES.txt)。
