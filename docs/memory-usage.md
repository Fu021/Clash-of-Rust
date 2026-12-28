# 内存占用

[文档导航](README.md) · [项目首页](../README.md#内存占用) · [English](#memory-usage) · [测量方法](workflows/memory.md) · [历史对照](workflows/memory-current.md)

## 默认设置

**0.7.7** 在 Ubuntu 22.04 x64、Xvfb/X11 的 Release 构建（默认关闭硬件加速）上测量。配置含 100 个节点、5 个策略组、1,000 条规则，关闭代理和定时测速，无业务流量。前台为 10 秒内的观测峰值，后台为该场景开始后约 60 秒的驻留值，单位 MiB。

| 场景 | 客户端 RSS | 客户端 PSS | 客户端与内核合计 PSS |
| --- | ---: | ---: | ---: |
| GUI 首页 | 64.10 | 54.20 | 100.75 |
| 关闭 GUI、驻留托盘 | 26.29 | 21.08 | 67.96 |
| GUI 重开 20 次后关闭 | 27.18 | 21.97 | 75.64 |
| 首次打开 TUI 首页 | 34.09 | 17.90 | 61.92 |
| 浏览各页后退出 TUI | 19.55 | 15.78 | 63.24 |
| TUI 重开 20 次后退出 | 19.24 | 15.47 | 65.65 |
| 纯 CLI 后台运行 | 18.97 | 15.19 | 59.14 |

客户端列统计后台和当前 GUI/TUI，合计列纳入内核。关窗或退出 TUI 后界面进程结束，后台与内核继续运行，合计 PSS 仍高于纯 CLI 基线。

其他页面与快捷规则场景：

| 场景 | 客户端 RSS | 客户端 PSS | 客户端与内核合计 PSS |
| --- | ---: | ---: | ---: |
| 代理组折叠 | 65.28 | 55.38 | 106.09 |
| 节点搜索 | 71.48 | 61.59 | 114.93 |
| 搜索后返回首页 | 67.12 | 57.22 | 110.57 |
| 五项快捷规则全开时的首页 | 64.78 | 54.96 | 119.67 |

## 开启硬件加速（可选）

桌面端在「设置 → 外观」中提供可选硬件加速（默认关闭），仅作用于独立窗口进程 `clash-desktop-ui`。后台宿主与内核不加载图形库；关闭窗口后窗口进程退出，图形内存与显存全部释放。下表列出同批次 **0.7.7** 无头 CI 基准（Ubuntu 22.04 x64 Xvfb，无物理 GPU，前台回落 Mesa `llvmpipe` 软件模拟 OpenGL，故前台内存偏高且无物理显存读数）以及 0.7.6 在 Ubuntu 24.04 Intel 核显上的实机对照（同机关闭硬件加速小窗客户端为 55.05 MiB PSS，其中窗口进程 31.16 MiB），单位 MiB：

| 场景 | 测量环境 | 客户端 RSS | 客户端 PSS | 窗口进程 PSS | 物理显存（DRM） |
| --- | --- | ---: | ---: | ---: | ---: |
| 未开窗、直接启动到托盘 | 0.7.7 CI（Xvfb） | 26.12 | 20.97 | — | — |
| 关闭 GUI、驻留托盘 | 0.7.7 CI（Xvfb） | 26.78 | 21.59 | — | — |
| GUI 重开 20 次后关闭 | 0.7.7 CI（Xvfb） | 27.87 | 22.67 | — | — |
| GUI 首页（Mesa llvmpipe） | 0.7.7 CI（无 GPU） | 209.52 | 177.37 | 155.20 | — |
| 节点搜索（Mesa llvmpipe） | 0.7.7 CI（无 GPU） | 239.20 | 206.81 | 184.76 | — |
| GUI 默认小窗 | Ubuntu 24.04 Intel 核显 | 147.79 | 87.71 | 63.82 | 45.91 |
| GUI 最大化日志页反复滚动 | Ubuntu 24.04 Intel 核显 | 161.06 | 100.50 | 76.63 | 102.68 |

RSS 完整计入共享页，PSS 按比例分摊。这些是 Linux 短时测量，实际占用随设备、驱动、配置和流量变化。[0.7.7 原始基准数据](https://github.com/Fu021/Clash-of-Rust/actions/runs/52336237042)。

## Memory Usage

[Back to README](../README.en.md#memory-usage)

Measured on **0.7.7** using a release build (hardware acceleration off by default) on Ubuntu 22.04 x64 with Xvfb/X11. The profile had 100 nodes, 5 policy groups and 1,000 rules. Proxying and scheduled latency checks were off, and there was no application traffic. Values in MiB are observed 10-second peaks while the interface is open and resident readings about 60 seconds into each background scenario.

| Scenario | Client RSS | Client PSS | Combined client and core PSS |
| --- | ---: | ---: | ---: |
| GUI home screen | 64.10 | 54.20 | 100.75 |
| GUI closed, tray still running | 26.29 | 21.08 | 67.96 |
| GUI closed after 20 reopen cycles | 27.18 | 21.97 | 75.64 |
| First open of the TUI home screen | 34.09 | 17.90 | 61.92 |
| TUI exited after browsing pages | 19.55 | 15.78 | 63.24 |
| TUI exited after 20 reopen cycles | 19.24 | 15.47 | 65.65 |
| Headless CLI backend running | 18.97 | 15.19 | 59.14 |

Client columns include the backend and any open GUI or TUI. The combined column adds the core. Closing the GUI or exiting the TUI ends the interface process. The backend and core keep running, and their combined PSS stays above the headless CLI baseline.

Other pages and quick-rule scenarios follow.

| Scenario | Client RSS | Client PSS | Combined client and core PSS |
| --- | ---: | ---: | ---: |
| Proxy groups collapsed | 65.28 | 55.38 | 106.09 |
| Node search | 71.48 | 61.59 | 114.93 |
| Back to the home screen after searching | 67.12 | 57.22 | 110.57 |
| Home screen with all five quick rules enabled | 64.78 | 54.96 | 119.67 |

### Hardware Acceleration Enabled (Optional)

Desktop Settings → Appearance includes an optional Hardware acceleration toggle (off by default) that applies only to the separate `clash-desktop-ui` window process. The background host and core do not load GPU libraries; closing the window exits the UI process and releases both graphics RAM and VRAM. The table below combines the same **0.7.7** headless CI benchmark (Ubuntu 22.04 x64 Xvfb with no physical GPU, so visible windows run on Mesa `llvmpipe` software OpenGL with higher CPU memory and no DRM VRAM reading) and a physical-GPU check of 0.7.6 on Ubuntu 24.04 with Intel integrated graphics (same machine with hardware acceleration off measured 55.05 MiB client PSS at default window size, including 31.16 MiB for `clash-desktop-ui`), in MiB:

| Scenario | Environment | Client RSS | Client PSS | UI process PSS | GPU VRAM (DRM) |
| --- | --- | ---: | ---: | ---: | ---: |
| Started directly to tray (no window) | 0.7.7 CI (Xvfb) | 26.12 | 20.97 | — | — |
| GUI closed, tray still running | 0.7.7 CI (Xvfb) | 26.78 | 21.59 | — | — |
| GUI closed after 20 reopen cycles | 0.7.7 CI (Xvfb) | 27.87 | 22.67 | — | — |
| GUI home screen (Mesa llvmpipe) | 0.7.7 CI (no GPU) | 209.52 | 177.37 | 155.20 | — |
| Node search (Mesa llvmpipe) | 0.7.7 CI (no GPU) | 239.20 | 206.81 | 184.76 | — |
| GUI default window | Ubuntu 24.04 Intel iGPU | 147.79 | 87.71 | 63.82 | 45.91 |
| GUI maximized Logs scrolling | Ubuntu 24.04 Intel iGPU | 161.06 | 100.50 | 76.63 | 102.68 |

RSS counts shared pages in full. PSS counts a proportional share. These are short Linux measurements. Actual usage varies with device, GPU driver, configuration and traffic. [Raw 0.7.7 benchmark results](https://github.com/Fu021/Clash-of-Rust/actions/runs/52336237042).
