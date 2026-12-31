<p align="center">
  <img src="resources/icons/app.png" width="80" height="80" alt="Clash of Rust icon">
</p>
<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="resources/icons/wordmark-dark.svg">
    <img src="resources/icons/wordmark-light.svg" width="348" alt="Clash of Rust">
  </picture>
</h1>

<p align="center">
  <a href="README.md" lang="zh-CN">简体中文</a>
</p>
<p align="center">Native UI · Command line · Per-app routing · Network diagnostics</p>
<p align="center">
  <a href="https://github.com/Fu021/Clash-of-Rust/releases/latest"><img src="https://img.shields.io/github/v/release/Fu021/Clash-of-Rust?label=stable&amp;color=2b9b78" alt="Latest stable release"></a>
  <a href="https://github.com/Fu021/Clash-of-Rust/releases"><img src="https://img.shields.io/github/v/release/Fu021/Clash-of-Rust?include_prereleases&amp;sort=date&amp;label=latest&amp;color=c77d45" alt="Latest release, including pre-releases"></a>
  <a href="https://github.com/Fu021/Clash-of-Rust/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Fu021/Clash-of-Rust/ci.yml?branch=main&amp;label=CI" alt="CI status for the main branch"></a>
  <a href="https://github.com/Fu021/Clash-of-Rust/releases"><img src="https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/total?label=downloads&amp;color=577cad" alt="Total downloads across all releases"></a>
</p>
<p align="center">
  <a href="https://cor.fu021.uk/en/"><img src="resources/icons/website-button-en.svg" width="176" height="44" alt="Project website — features and downloads"></a>
  <a href="https://cor.fu021.uk/en/download"><img src="resources/icons/download-button-en.svg" width="136" height="44" alt="Download the installer for your platform and architecture"></a>
</p>

Clash of Rust is a native proxy client built with **Rust + Slint + mihomo** for Windows, macOS, Linux, and Android.

- **Closing the window frees its memory.** The interface process exits right away. Only the backend and tray remain, using about 21 MiB for the client ([test conditions](#memory-usage)).
- **Three interfaces, one backend.** The desktop app, terminal interface, and `cor` command line share the same backend and settings. Use them over SSH on servers.
- **Per-app routes on Android.** Android 10+ can assign an app to a direct connection, policy group, or node.
- **Built-in network checks.** Check exit IPs and connectivity to GitHub, AI services, and streaming platforms, then export a report.

## Interface Preview

| Home screen, light theme | Home screen, dark theme |
| --- | --- |
| [![Home screen, light theme](website/src/assets/app-home-en.webp)](website/src/assets/app-home-en.webp) | [![Home screen, dark theme](website/src/assets/app-home-en-dark.webp)](website/src/assets/app-home-en-dark.webp) |

Desktop component previews from the 0.7.7 stable release. See more screens on the [website](https://cor.fu021.uk/en/).

## Installation and Usage

The table links to **stable release 0.7.7**. Find `.sha256` files on the [download page](https://cor.fu021.uk/en/download), and prereleases and older versions in [GitHub Releases](https://github.com/Fu021/Clash-of-Rust/releases).

| Platform | Installers and download counts |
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

- **Windows:** Run the installer. You can launch the app when it finishes. Tested on Windows 11 (x64 / ARM64) and Windows Server 2025 (x64).
- **Linux:** Choose a DEB, RPM, or native Arch package for your distribution and follow the [installation steps](https://cor.fu021.uk/en/download#linux). Tested on Ubuntu 20.04+, Debian, Linux Mint, Pop!_OS, Zorin OS, Fedora, openSUSE, and Arch Linux.
- **macOS:** Drag the app from the DMG to Applications, or double-click `Install and Open.command` to install and open it. Tested on macOS 15.7.9 (Intel) and 26.7.2 (Apple Silicon).
- **Android:** Choose ARM64 for most phones and tablets. Install the APK and approve the VPN request on first connection. Tested on 11 x86_64 emulator versions from Android 8.0 through 16.

### Get started

1. Import a subscription on the Subscriptions page.
2. Select a node on the Proxies page.
3. Return to Home and enable System Proxy or TUN. On Android, connect to the VPN.

See the [user guide](https://cor.fu021.uk/en/guide) for detailed steps.

### Upgrades, uninstalling, and security alerts

Upgrades preserve subscriptions and settings. The Windows uninstaller keeps data by default and offers an option to delete it. If Defender raises an alert, use PowerShell's `Get-FileHash` to compare the installer with the published SHA256. Pause installation if the hash differs or the alert remains unresolved.

## Features

**Everyday use**

- Switch nodes and proxy modes in the tray and see node delays and speeds. Includes autostart (from boot on Linux), a single instance, and window position recall.
- English and Simplified Chinese, light, dark, and custom themes, accent colors, grid and list views, and layouts for phones and tablets. Hardware acceleration is optional on desktop.
- mihomo and Geo data are included. Updates show progress, can be canceled, and are checked against SHA256 before installation. Only stable releases are checked by default.
- Mihomo core management on desktop: add, switch, and remove official stable cores. If a new core fails to start, the previous one is restored.
- LAN sharing lets other devices on the same network use the proxy. It is off by default and password-protected.

**Routing and subscriptions**

- Per-app routing on Android: include or exclude apps, or assign a route to a single app on Android 10+.
- View original or runtime profile YAML. A [global override](docs/subscriptions.md#全局-yaml-覆写) shares rule providers, rules, DNS, your own nodes, and TUN/VPN subnet exclusions across profiles.
- Manage Fake-IP and its exclusions in DNS overrides.

**Checks and protection**

- [Network toolbox](docs/network-tools.md): check exit IPs and connectivity to GitHub, AI services, and streaming platforms. Filter, rerun, and export reports.
- [Claude protection](docs/claude-protection.md): check region, DNS, WebRTC, and project configuration. Protection locks node and network changes, enables TUN and encrypted DNS, and blocks anomalous connections. Disabling it restores settings.

## Command Line

Desktop installers include `cor`, which also runs on servers without a graphical interface.

| Command | Purpose |
| --- | --- |
| `cor` | Open the terminal interface, with keyboard, click, and scroll support |
| `cor start` | Start the backend and keep it running after the terminal closes |
| `cor proxy tun` | Enable TUN; the first use may require system authorization |
| `cor help` | List all commands |
| `cor agent guide` | Built-in guide for AI agents |

<p align="center">
  <a href="docs/images/tui-en-0.7.7.png"><img src="docs/images/tui-en-0.7.7.png" width="720" alt="Terminal interface home screen in the 0.7.7 stable release"></a>
</p>

The Windows installer adds `cor` to PATH by default. On macOS, launch the app once from Applications to configure PATH for your user. Open a new login shell to run `cor`. See the [CLI and TUI documentation](docs/cli.md) (Chinese) or the [English CLI guide](https://cor.fu021.uk/en/cli).

## Memory Usage

PSS measured on **0.7.7** with Ubuntu 22.04 x64, in MiB. The profile had 100 nodes and 1,000 rules, with proxying off and no application traffic.

| Scenario | Client | Client and core |
| --- | ---: | ---: |
| Desktop home screen open | 54.20 | 100.75 |
| Window closed, tray running | 21.08 | 67.96 |
| Headless CLI backend | 15.19 | 59.14 |

Hardware acceleration is off by default and increases usage while the window is open. Actual usage varies with device, configuration, and traffic. See the [full memory data](docs/memory-usage.md#memory-usage) for other scenarios, hardware acceleration, and methods.

## Feedback and Contributing

Use the [issue forms](https://github.com/Fu021/Clash-of-Rust/issues/new/choose) to report problems or suggest improvements. To report a failure, export diagnostics from the error notification or Logs page, or run `cor diagnose --output cor-diagnose.json`. Review the JSON before attaching it to the form.

AI-assisted PRs are welcome. Read the [contributing guide](.github/CONTRIBUTING.md) and run the applicable local checks before submitting. Find other usage and development material in the [documentation index](docs/README.md).

## Building and Packaging

Install stable Rust, Python 3.11+, and your platform's native tools. Windows uses MSVC. macOS uses the Xcode Command Line Tools. Linux needs C/C++ tools, pkg-config, and development libraries for GLib, Fontconfig/FreeType, XKB, and Wayland/X11. Run these commands from the repository root.

```sh
python3 scripts/prepare-resources.py
cargo build --target-dir target/desktop -p clash-of-rust -p clash-desktop-ui -p clash-cli --bins --locked
```

Desktop binaries go into `target/desktop/debug/`. Keep the desktop host and UI executable in the same directory. For packaging, Android builds, and CI artifacts, see [local builds](docs/workflows/local-development.md) and the [CI documentation](docs/workflows/ci.md).

## License

Original code uses [GPL-3.0-only](LICENSE). IP checks reused or derived from RegionRestrictionCheck retain [AGPL-3.0-only](resources/ip-check/SOURCE.md). The combined distribution follows section 13 of GPLv3 and AGPLv3, including offering complete corresponding source to remote network users where applicable. mihomo and Slint are used under GPL-3.0. See the [third-party notices](resources/THIRD-PARTY-NOTICES.txt) for other sources.
