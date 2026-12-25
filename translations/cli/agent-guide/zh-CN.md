# Clash of Rust · Agent 指南

Clash of Rust 是基于 Mihomo 的代理客户端。在 Windows、macOS 和 Linux 上，桌面窗口、终端界面（TUI）和 `cor` 共用订阅、设置和后台。用桌面客户端所属的账户运行命令；如果用户运行了独立实例，每条命令都沿用该实例的 `--data-dir PATH`（以及 `--resources` / Linux root 下的 `--user`）。

## 先核对已安装的版本

运行 `cor --version`、`cor help all` 和 `cor help <命令>`，确认本机版本支持的子命令与可写设置键；`cor guide` 返回当前语言的官网使用指南地址。交互终端运行 `cor` 或 `cor ui` 打开 TUI。自动化调用明确子命令，单次结果用 `--json`，持续输出用 `--jsonl`，同时检查退出码与结果字段。

## 先排查，再改动

```sh
cor status --json
cor proxy --json
cor profile list --json
cor diagnose --offline --json
```

这些命令只查看当前实例，不会启动内核。需要核对合并后的运行配置时，用 `cor profile source <ID> --view runtime` 或 `cor config effective`（默认脱敏）。需要主动联网探测时，用 `cor network check https://example.com --json` 查看 DNS 与本次请求的实际线路，或用 `cor ip-check` / `cor claude check` / `cor claude audit --offline`（离线项目审计不联网）。保存本地诊断请用 `cor diagnose --offline --output cor-diagnose.json` 并选用未占用的路径。

## 按用户要求修改

- **订阅与规则**：用 `cor profile`、`cor rule`、`cor node` 管理订阅、节点与规则；重名时使用 ID。
- **全局 YAML 覆写**：用 `cor config override show / check / apply / edit` 为各订阅共用规则集、`hosts`、`dns` 安全子项、自建节点与策略组、`proxy-providers`、`sniffer`、`tun.mtu`/`tun.stack` 及 TUN/VPN 排除网段（`check` 与 `apply` 支持 `-` 读取 stdin；Claude 保护开启时只读）。
- **设置与故障恢复**：用 `cor config get / set` 读写设置（字段见 `cor help config set`，含 `hardware_acceleration`、`mihomo_update_interval_minutes`、`subscription_update_interval_minutes`、`update_check_interval_minutes`、`fake_ip_exclusions`、`appearance_style`、`theme_pack_disabled` 等）。若桌面开启硬件加速后出现渲染异常，可直接运行 `cor config set hardware_acceleration false` 或在 `cor ui` 关闭并回退软件渲染。
- **代理模式、保护与更新**：切换 `system` / `tun` / `off` 前确认用户意图，系统授权弹窗由用户处理。遇到 Claude 保护锁定（`cor claude protect on|off`、`cor claude watch`）时把当前状态告知用户。应用与 Geo 更新使用 `cor update check|install|status|download` 与 `cor geo status|update`；Mihomo 内核用 `cor core list|available|add|use|remove|update` 管理，切换会重启运行中的内核，桌面端在「设置 → 内核 → 管理」操作。后台自启服务用 `cor service install|status|remove`。修改中途超时或取消后，先复核实际状态再重试。
- **自定义主题包**：桌面与 Android 支持导入 `.cor-theme` 主题包，可在「设置 → 外观 → 外观主题」导出格式说明给 Agent 制作合规主题。

保留默认凭据脱敏。分享诊断或源码前检查网址、域名、IP 和本机标识；订阅链接及 `control.json` 应留在本机。

## 项目入口

- [GitHub 仓库](https://github.com/Fu021/Clash-of-Rust)
- [文档导航](https://github.com/Fu021/Clash-of-Rust/blob/main/docs/README.md)
- [CLI 命令参考](https://github.com/Fu021/Clash-of-Rust/blob/main/docs/cli.md)
- [主题包规范与提示词](https://github.com/Fu021/Clash-of-Rust/blob/main/resources/appearance/agent-theme-prompt.md)
- [Issue 表单](https://github.com/Fu021/Clash-of-Rust/issues/new/choose)
