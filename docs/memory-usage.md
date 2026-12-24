# 内存占用

[文档导航](README.md) · [项目首页](../README.md#内存占用) · [English](#memory-usage) · [测量方法](workflows/memory.md) · [历史对照](workflows/memory-current.md)

## 默认设置

**0.7.6** 在 Ubuntu 22.04 x64、Xvfb/X11 的 Release 构建（默认关闭硬件加速）上测量。配置含 100 个节点、5 个策略组、1,000 条规则，关闭代理和定时测速，无业务流量。前台为 10 秒内的观测峰值，后台为该场景开始后约 60 秒的驻留值，单位 MiB。

| 场景 | 客户端 RSS | 客户端 PSS | 客户端与内核合计 PSS |
| --- | ---: | ---: | ---: |
| GUI 首页 | 60.83 | 51.30 | 102.10 |
| 关闭 GUI、驻留托盘 | 25.66 | 20.50 | 70.72 |
| GUI 重开 20 次后关闭 | 26.89 | 21.74 | 75.77 |
| 首次打开 TUI 首页 | 32.00 | 17.08 | 60.87 |
| 浏览各页后退出 TUI | 18.41 | 14.72 | 61.79 |
| TUI 重开 20 次后退出 | 18.29 | 14.60 | 65.27 |
| 纯 CLI 后台运行 | 17.93 | 14.24 | 57.96 |

客户端列统计后台和当前 GUI/TUI，合计列纳入内核。关窗或退出 TUI 后界面进程结束，后台与内核继续运行，合计 PSS 仍高于纯 CLI 基线。

其他页面与快捷规则场景：

| 场景 | 客户端 RSS | 客户端 PSS | 客户端与内核合计 PSS |
| --- | ---: | ---: | ---: |
| 代理组折叠 | 61.66 | 52.12 | 104.22 |
| 节点搜索 | 67.20 | 57.67 | 111.19 |
| 搜索后返回首页 | 63.10 | 53.57 | 107.16 |
| 五项快捷规则全开时的首页 | 60.75 | 50.99 | 121.57 |

## 开启硬件加速（可选）

桌面端在「设置 → 外观」中提供可选硬件加速（默认关闭），仅作用于独立窗口进程 `clash-desktop-ui`。后台宿主与内核不加载图形库；关闭窗口后窗口进程退出，图形内存与显存全部释放。下表列出同批次 **0.7.6** 无头 CI 基准（Ubuntu 22.04 x64 Xvfb，无物理 GPU，前台回落 Mesa `llvmpipe` 软件模拟 OpenGL，故前台内存偏高且无物理显存读数）以及 Ubuntu 24.04 Intel 核显实机对照（同机关闭硬件加速小窗客户端为 55.05 MiB PSS，其中窗口进程 31.16 MiB），单位 MiB：

| 场景 | 测量环境 | 客户端 RSS | 客户端 PSS | 窗口进程 PSS | 物理显存（DRM） |
| --- | --- | ---: | ---: | ---: | ---: |
| 未开窗、直接启动到托盘 | 0.7.6 CI（Xvfb） | 23.96 | 18.80 | — | — |
| 关闭 GUI、驻留托盘 | 0.7.6 CI（Xvfb） | 25.41 | 20.45 | — | — |
| GUI 重开 20 次后关闭 | 0.7.6 CI（Xvfb） | 26.55 | 21.58 | — | — |
| GUI 首页（Mesa llvmpipe） | 0.7.6 CI（无 GPU） | 205.87 | 173.90 | 152.75 | — |
| 节点搜索（Mesa llvmpipe） | 0.7.6 CI（无 GPU） | 213.03 | 180.84 | 159.78 | — |
| GUI 默认小窗 | Ubuntu 24.04 Intel 核显 | 147.79 | 87.71 | 63.82 | 45.91 |
| GUI 最大化日志页反复滚动 | Ubuntu 24.04 Intel 核显 | 161.06 | 100.50 | 76.63 | 102.68 |

RSS 完整计入共享页，PSS 按比例分摊。这些是 Linux 短时测量，实际占用随设备、驱动、配置和流量变化。[0.7.6 原始基准数据](https://github.com/Fu021/Clash-of-Rust/actions/runs/50785949156)。

## Memory Usage

[Back to README](../README.en.md#memory-usage)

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
