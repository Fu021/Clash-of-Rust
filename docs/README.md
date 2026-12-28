# 文档导航

安装包、支持平台和功能概览见[项目首页](../README.md)。第一次使用请从[官网指南](https://cor.fu021.uk/guide)开始，按图形界面、终端界面或命令行选择手册。

## 使用与排障

- [安装与升级](../README.md#安装与使用) · [CLI 与 TUI](cli.md) · [订阅、源码与全局覆写](subscriptions.md)
- [Android 使用与兼容范围](../apps/android/README.md) · [应用分流](android-application-routing.md) · [Linux 用户与授权](cli/linux-users.md)
- [网络工具箱](network-tools.md) · [Claude 保护](claude-protection.md) · [A÷ 地区检测](claude-region-detection.md)
- [导出诊断与反馈问题](cli/runtime.md#故障反馈与诊断报告) · [错误分级](error-feedback.md) · [诊断字段和错误码](diagnostics.md)
- [更新、Geo 与跨用户 TUN 链路](network-paths.md) · [IPv6 判定与网络切换](ipv6-tun.md) · [内存占用](memory-usage.md)

## 开发与界面

- [贡献指南](../.github/CONTRIBUTING.md) · [Agent 开发约束](../AGENTS.md) · [本地待办与交接](agent-todo.md)
- [开发与验证](development.md)涵盖平台编译边界、仓库锁与翻译。目录归属、文档整理和重构见[结构复查](structure-review.md)，脚本调用见[脚本维护](../scripts/README.md)。
- [界面设计与审阅](ui-design.md)描述跨端交互，[Slint 界面说明](../crates/client-ui/README.md)提供组件、预览和测试入口。网站使用独立的[源码与部署说明](../website/README.md)。
- [循环审查](loop-workflow.md)统领功能、兼容、性能与文档检查。正式版上线后按[网站循环审查](loop-website.md)复核官网。
- [权限与更新信任边界](security-boundaries.md) · [内核备选评估](core-alternatives.md) · [主题与 Slint 扩展评估](ui-theme-extensions.md)

## 构建、缓存与发布

- [本地开发](workflows/local-development.md)提供构建、打包与预览命令。
- [工作流索引](workflows.md)集中列出 CI、内存基准、平台兼容、缓存和跟进方式。
- [发布流程](workflows/release.md)说明预发布与正式版门禁、更新响应体积检查、签名及附件核验。拟写或查找文案从[发布文案索引](releases/README.md)进入。

<a id="发布历史复盘与第三方来源"></a>

## 复盘与第三方来源

- [失败复盘索引](agent-failures/README.md)按症状组织排查方法，并链接近期与历史验证记录。
- [第三方声明](../resources/THIRD-PARTY-NOTICES.txt)及[字体](../resources/fonts/SOURCE.md)、[国家和地区数据](../resources/countries/SOURCE.md)、[IP 检测](../resources/ip-check/SOURCE.md)来源。
- [Slint Android 后端补丁](../vendor/slint-android-activity/PATCHES.md) · [winit X11 同步补丁](../vendor/winit/PATCHES.md) · [tray-icon Linux 菜单事件补丁](../vendor/tray-icon/PATCHES.md)
