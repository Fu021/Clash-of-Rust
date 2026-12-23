<p align="center">
  <img src="resources/appearance/cat-winter.png" width="80" height="80" alt="Clash of Rust Christmas icon">
</p>
<h1 align="center">
  <img src="resources/appearance/wordmark-winter.webp" width="348" alt="Clash of Rust">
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

Clash of Rust is a native proxy client built with **Rust + Slint + mihomo**. The desktop GUI, TUI, and `cor` command line share a backend. Android has a dedicated client.

The table lists supported installs and tested environments for **stable release 0.7.6**.

| Platform | Supported installs | Tested environments |
| --- | --- | --- |
| Windows | x64 / ARM64 | Windows Server 2025 (x64), Windows 11 (x64 / ARM64) |
| Linux | DEB and RPM (x64 / ARM64), native Arch (x64) | Ubuntu 20.04+, Debian, Linux Mint, Pop!_OS, Zorin OS, Fedora, openSUSE, Arch Linux |
| macOS | 14+, Intel / Apple Silicon | macOS 15.7.9 (Intel), 26.7.2 (Apple Silicon) |
| Android | 8.0+, ARM64 / ARMv7 / x86_64 | Android 8.0 through 16 (11 x86_64 emulator versions) |

## Features

| Feature | What you can do |
| --- | --- |
| 🖥️ Native interface | English and Simplified Chinese, light, dark, and custom themes, accent colors, grid and list views, optional desktop hardware acceleration, and layouts for phones and tablets. |
| ⌨️ Terminal and command line | Run headless on Windows, Linux and macOS, including over SSH. The TUI supports keyboard navigation, clicks, scrolling, and direct subscription management. |
| 📱 Per-app routing | Include or exclude Android apps. Android 10+ can assign an app to a direct connection, policy group, or node. |
| 🌐 Network diagnostics | Check exit IPs and connectivity to GitHub, AI services, and streaming platforms. Filter, rerun, and export reports to a chosen location. |
| 🛡️ Claude protection | Check region, DNS, WebRTC, and project configuration. Protection locks node and network changes, enables TUN and encrypted DNS, and blocks anomalous connections. Disabling it restores settings. |
| 📦 Bundled resources and updates | Includes mihomo and Geo data. Update checks default to stable releases and can include prereleases. Downloads show progress and can be canceled. The client verifies installer SHA256, and Android prompts for installation approval. |
| ⚙️ Everyday use | Switch nodes and view speeds in the tray. Supports autostart, a single instance, and window position recall. Closing the window ends the UI process. DNS overrides let you manage Fake-IP and exclusions. The proxy can be shared with devices on the same local network or phone hotspot; sharing is off by default and password-protected. |
| 📝 Profile source and overrides | View original or runtime profile YAML. A global override shares rule providers, prepend or append rules, and TUN/VPN subnet exclusions across profiles, editable on desktop, Android, TUI, and CLI. |

## Interface Preview

Desktop component previews and an actual terminal frame from an isolated test of the 0.7.6 stable release.

| Home screen, light theme | Home screen, dark theme |
| --- | --- |
| [![Home screen, light theme](website/src/assets/app-home-en.webp)](website/src/assets/app-home-en.webp) | [![Home screen, dark theme](website/src/assets/app-home-en-dark.webp)](website/src/assets/app-home-en-dark.webp) |

| TUI home screen |
| :---: |
| [![TUI home screen](docs/images/tui-en-0.7.6.png)](docs/images/tui-en-0.7.6.png) |

## Installation and Usage

The table links to stable version 0.7.6. Find `.sha256` files and other versions on the [download page](https://cor.fu021.uk/en/download) and in [GitHub Releases](https://github.com/Fu021/Clash-of-Rust/releases).

| Platform | Installers and download counts |
| --- | --- |
| Windows | [![Windows Setup x64](docs/releases/badges/windows-x64.svg)][windows-x64] [![Windows x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-windows-x64-setup.exe?label=downloads&displayAssetName=false)][windows-x64]<br>[![Windows Setup ARM64](docs/releases/badges/windows-arm64.svg)][windows-arm64] [![Windows ARM64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-windows-arm64-setup.exe?label=downloads&displayAssetName=false)][windows-arm64] |
| Linux | [![Linux DEB x64](docs/releases/badges/linux-x64.svg)][linux-deb-x64] [![Linux DEB x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-linux-amd64.deb?label=downloads&displayAssetName=false)][linux-deb-x64]<br>[![Linux DEB ARM64](docs/releases/badges/linux-arm64.svg)][linux-deb-arm64] [![Linux DEB ARM64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-linux-arm64.deb?label=downloads&displayAssetName=false)][linux-deb-arm64]<br>[![Linux RPM x64](docs/releases/badges/linux-rpm-x64.svg)][linux-rpm-x64] [![Linux RPM x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-linux-x86_64.rpm?label=downloads&displayAssetName=false)][linux-rpm-x64]<br>[![Linux RPM ARM64](docs/releases/badges/linux-rpm-arm64.svg)][linux-rpm-arm64] [![Linux RPM ARM64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-linux-aarch64.rpm?label=downloads&displayAssetName=false)][linux-rpm-arm64]<br>[![Linux Arch pkg x64](docs/releases/badges/linux-arch-x64.svg)][linux-arch-x64] [![Linux Arch x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-linux-x86_64.pkg.tar.zst?label=downloads&displayAssetName=false)][linux-arch-x64] |
| macOS | [![macOS DMG Apple Silicon](docs/releases/badges/macos-arm64.svg)][macos-arm64] [![macOS Apple Silicon downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-macos-arm64.dmg?label=downloads&displayAssetName=false)][macos-arm64]<br>[![macOS DMG Intel x64](docs/releases/badges/macos-x64.svg)][macos-x64] [![macOS Intel x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-macos-x64.dmg?label=downloads&displayAssetName=false)][macos-x64] |
| Android | [![Android APK ARM64](docs/releases/badges/android-arm64.svg)][android-arm64] [![Android ARM64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-android-arm64.apk?label=downloads&displayAssetName=false)][android-arm64] (most phones and tablets)<br>[![Android APK ARMv7](docs/releases/badges/android-armv7.svg)][android-armv7] [![Android ARMv7 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-android-armv7.apk?label=downloads&displayAssetName=false)][android-armv7]<br>[![Android APK x64](docs/releases/badges/android-x64.svg)][android-x64] [![Android x64 downloads](https://img.shields.io/github/downloads/Fu021/Clash-of-Rust/v0.7.6/Clash-of-Rust-0.7.6-android-x64.apk?label=downloads&displayAssetName=false)][android-x64] |

[windows-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-windows-x64-setup.exe
[windows-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-windows-arm64-setup.exe
[linux-deb-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-linux-amd64.deb
[linux-deb-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-linux-arm64.deb
[linux-rpm-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-linux-x86_64.rpm
[linux-rpm-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-linux-aarch64.rpm
[linux-arch-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-linux-x86_64.pkg.tar.zst
[macos-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-macos-arm64.dmg
[macos-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-macos-x64.dmg
[android-arm64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-android-arm64.apk
[android-armv7]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-android-armv7.apk
[android-x64]: https://github.com/Fu021/Clash-of-Rust/releases/download/v0.7.6/Clash-of-Rust-0.7.6-android-x64.apk

On Windows, run the installer (choose English or Simplified Chinese at startup, and launch directly when finished). On Linux, choose a DEB, RPM or native Arch package for your distribution and follow the [installation steps](https://cor.fu021.uk/en/download#linux). On macOS, drag the app from the DMG to Applications or double-click `Install and Open.command`. On Android, install the APK and approve the first VPN connection. You can add a toggle to Quick Settings.

Open the app, import a subscription on the Subscriptions page, and select a node on the Proxies page. From Home, enable System Proxy or TUN. On Android, connect to the VPN from Home.

Upgrades preserve subscriptions and settings. The Windows uninstaller keeps data by default and offers an option to delete it. If Defender raises an alert, use PowerShell's `Get-FileHash` to compare the installer with the published SHA256. Pause installation if the hash differs or the alert remains unresolved.

## Command Line

Desktop installers include `cor`. Run `cor` in an interactive terminal to open the terminal interface, `cor start` to start the backend, and `cor help` for available commands. On servers, run `cor proxy tun` to enable TUN. The first use may require system authorization.

When working with an AI agent, ask it to run `cor agent guide` first. The Windows installer adds `cor` to PATH by default. On macOS, launch the app once from Applications to configure PATH for your user. Open a new login shell to run `cor`.

## Memory Usage

Measured on **0.7.6** using a release build (hardware acceleration off by default) on Ubuntu 22.04 x64 with Xvfb/X11. The profile had 100 nodes, 5 policy groups and 1,000 rules. Proxying and scheduled latency checks were off, and there was no application traffic. Values in MiB are observed 10-second peaks while the interface is open and resident readings about 60 seconds into each background scenario.

| Scenario | Client RSS | Client PSS | Combined client and core PSS |
| --- | ---: | ---: | ---: |
| GUI home screen | 60.83 | 51.30 | 102.10 |
| GUI closed, tray still running | 25.66 | 20.50 | 70.72 |
| GUI closed after 20 reopen cycles | 26.89 | 21.74 | 75.77 |
| First open of the TUI home screen | 32.00 | 17.08 | 60.87 |
| TUI exited after browsing pages | 18.41 | 14.72 | 61.79 |
| TUI exited after 20 reopen cycles | 18.29 | 14.60 | 65.27 |
| Headless CLI backend running | 17.93 | 14.24 | 57.96 |

Client columns include the backend and any open GUI or TUI. The combined column adds the core. Closing the GUI or exiting the TUI ends the interface process. The backend and core keep running, and their combined PSS stays above the headless CLI baseline.

Other pages and quick-rule scenarios follow.

| Scenario | Client RSS | Client PSS | Combined client and core PSS |
| --- | ---: | ---: | ---: |
| Proxy groups collapsed | 61.66 | 52.12 | 104.22 |
| Node search | 67.20 | 57.67 | 111.19 |
| Back to the home screen after searching | 63.10 | 53.57 | 107.16 |
| Home screen with all five quick rules enabled | 60.75 | 50.99 | 121.57 |

### Hardware Acceleration Enabled (Optional)

Desktop Settings → Appearance includes an optional Hardware acceleration toggle (off by default) that applies only to the separate `clash-desktop-ui` window process. The background host and core do not load GPU libraries; closing the window exits the UI process and releases both graphics RAM and VRAM. The table below combines the same **0.7.6** headless CI benchmark (Ubuntu 22.04 x64 Xvfb with no physical GPU, so visible windows run on Mesa `llvmpipe` software OpenGL with higher CPU memory and no DRM VRAM reading) and a physical-GPU check on Ubuntu 24.04 with Intel integrated graphics (same machine with hardware acceleration off measured 55.05 MiB client PSS at default window size, including 31.16 MiB for `clash-desktop-ui`), in MiB:

| Scenario | Environment | Client RSS | Client PSS | UI process PSS | GPU VRAM (DRM) |
| --- | --- | ---: | ---: | ---: | ---: |
| Started directly to tray (no window) | 0.7.6 CI (Xvfb) | 23.96 | 18.80 | — | — |
| GUI closed, tray still running | 0.7.6 CI (Xvfb) | 25.41 | 20.45 | — | — |
| GUI closed after 20 reopen cycles | 0.7.6 CI (Xvfb) | 26.55 | 21.58 | — | — |
| GUI home screen (Mesa llvmpipe) | 0.7.6 CI (no GPU) | 205.87 | 173.90 | 152.75 | — |
| Node search (Mesa llvmpipe) | 0.7.6 CI (no GPU) | 213.03 | 180.84 | 159.78 | — |
| GUI default window | Ubuntu 24.04 Intel iGPU | 147.79 | 87.71 | 63.82 | 45.91 |
| GUI maximized Logs scrolling | Ubuntu 24.04 Intel iGPU | 161.06 | 100.50 | 76.63 | 102.68 |

RSS counts shared pages in full. PSS counts a proportional share. These are short Linux measurements. Actual usage varies with device, GPU driver, configuration and traffic. [Raw 0.7.6 benchmark results](https://github.com/Fu021/Clash-of-Rust/actions/runs/50785949156).

## Building and Packaging

### Local Build

Install stable Rust, Python 3.11+, and your platform's native tools. Windows uses MSVC. Linux needs C/C++ tools, pkg-config, and development libraries for GLib, Fontconfig/FreeType, XKB, and Wayland/X11. macOS uses the Xcode Command Line Tools. Run these commands from the repository root.

```sh
python3 scripts/prepare-resources.py
cargo build --target-dir target/desktop -p clash-of-rust -p clash-desktop-ui -p clash-cli --bins --locked
```

Desktop binaries go into `target/desktop/debug/`. Core and Geo resources go into `bundle/`. Keep the desktop host and UI executable in the same directory. On Windows, you can use `python` for the first command.

### GitHub Actions

[CI](https://github.com/Fu021/Clash-of-Rust/actions/workflows/ci.yml) builds and verifies six desktop targets and three Android ABIs. Open **Artifacts** on the successful run and download the `package-*` archive for your platform. It contains the installer and `.sha256` file. **Publish Release** can reuse those artifacts to verify the installers in `check_only` mode.

## Contributing

Use the [issue forms](https://github.com/Fu021/Clash-of-Rust/issues/new/choose) to report problems or suggest improvements. To report a failure, export diagnostics from the error notification or Logs page, or run `cor diagnose --output cor-diagnose.json`. Review the JSON before attaching it to the form. AI-assisted PRs are welcome. Run the applicable local checks before submitting.

Find detailed usage and development material in the [documentation index](docs/README.md).

## License

Original code uses [GPL-3.0-only](LICENSE). IP checks reused or derived from RegionRestrictionCheck retain [AGPL-3.0-only](resources/ip-check/SOURCE.md). The combined distribution follows section 13 of GPLv3 and AGPLv3, including offering complete corresponding source to remote network users where applicable. mihomo and Slint are used under GPL-3.0. See the [third-party notices](resources/THIRD-PARTY-NOTICES.txt) for other sources.
