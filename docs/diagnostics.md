# 内部诊断与测速错误码

[文档索引](README.md) · [导出方式与隐私边界](cli/runtime.md#故障反馈与诊断报告)

错误码供维护者分析 JSON 报告，不作为界面标签或要求用户理解的提示。GUI 和 CLI 仍显示具体、可读的失败原因，提供导出诊断入口；不会自动上传日志或修改网络。

全端操作及异常到状态栏、可恢复错误、严重错误和 Claude 保护状态的对应关系见[分级对照](error-feedback.md)。最近错误事件另含 `level=recoverable/critical`，由宿主传入，不根据报错文案推断。

## YAML 编辑与源码查看

桌面和 Android 导出报告的 `data.context.events` 使用共用的最近错误记录。YAML 事件的 `code` 标识操作。可取得时，`location` 记录解析错误的行列，`io_kind` 和 `os_code` 记录文件操作错误类型与原生系统码。报告采集这些结构化字段和可公开的摘要，不采集草稿、订阅源码、外部编辑器临时路径、查找词或控制密钥。行级提示保留在编辑器中供修正。

| 错误码 | 操作 |
| --- | --- |
| `yaml_override_open_failed` | 读取全局覆写文件 |
| `yaml_original_read_failed` | 读取或遮盖原始订阅源码 |
| `yaml_runtime_view_failed` | 读取或生成运行配置预览 |
| `yaml_source_navigation_failed` | 查找、跳行或分页时获取源码 |
| `yaml_override_check_failed` | 校验草稿及引用 |
| `yaml_override_apply_failed` | 校验、保存或重载全局覆写 |
| `yaml_external_open_failed` | 创建临时副本或启动外部编辑器 |
| `yaml_external_read_failed` | 外部编辑草稿的自动同步，或校验、应用前重新读取 |
| `yaml_external_cleanup_failed` | 覆写已应用，外部编辑器临时副本清理失败 |

进入回滚的应用错误用 `failed_stage` 标记触发阶段，`reload` 表示内核重载，`health_check` 表示桌面端重载后的内核健康检查，`commit` 表示配置写入。`recovery` 记录实际回滚结果。`restored` 表示旧状态已恢复，`files_failed` 表示磁盘配置恢复失败，`runtime_failed` 表示原运行配置恢复失败，`files_and_runtime_failed` 表示两项均失败。后三项是严重错误。桌面附加 CLI 后台时，本机控制连接也保留这些字段和可取得的 `io_kind`、`os_code`。

`cor --json` 或 `--jsonl` 的源码与覆写操作在失败时将同类结构化事件写到 stderr，并返回非零退出码。TUI 执行时在普通终端显示错误和诊断入口。CLI 事件属于该次命令输出，之后的 `cor diagnose` 仍独立采集当时可读取的现场。

## Windows 更新安装

`data.local_evidence.update_installation` 区分记录已采集和不可读取；采集成功后的 `data` 来自 `update-install.json`，保存目标版本、状态、结果时间与可读原因。新版 Windows 安装器在写入失败时产生 `installer-failure.json`，读取上限 4 KiB。安装助手先将其持久保存到安装记录的 `installer_failure`，再发布结果供界面清理下载目录。该记录随后由桌面诊断和 `cor diagnose`／`--offline` 读取；只有临时文件而没有持久字段的旧版本不能保证重启后仍有这些细节。

桌面启动恢复未确认的安装失败，关闭对应警告只保存 `acknowledged` 标记，不删除错误、退出码或文件阶段；关闭其他严重提示不确认安装失败。`cor update status` 和诊断仍能读取已确认的失败，关闭警告不表示安装已修复。晚到的旧确认不会标记新安装，记录锁占用或写盘失败时提示保留并可重试。

桌面报告的 `data.context.update` 保留检查状态、失败及成功结果、安装交接是否尚在等待，`pending_failure` 单独记录等待用户确认的警告，不随候选或通道状态重置清空。`notice_level` 和 `notice_visible` 标明当前提示的等级与可见性。仍打开的错误提示中，`notice_followups` 按顺序记录导出开始前已附加的原始消息，与主错误分开，并经过报告的同一脱敏流程；关闭提示后只在最近事件中保留相应错误。严重错误挡住更新错误时，更新原因仍在此处和最近事件中保留。

| 字段 | 含义 |
| --- | --- |
| `schema` | 当前为 `1`；未知版本不作为有效安装证据。 |
| `stage` | `preflight`：替换前写入检查；`extract`：解包写入；`uninstaller`：卸载器生成。 |
| `file` | 固定安装清单中的相对文件名，不含用户路径、订阅或控制凭据。 |
| `win32_error` | 预检的实际系统错误；`0` 表示该阶段未取得可靠系统码，不能解释为写入成功。 |
| `exit_code` | 安装器退出码；必须与本次进程结果一致才用于解释失败。 |

| 内部码 | 处理 |
| --- | --- |
| Windows `32/33` | 共享/文件锁冲突；替换前最多短重试 5 秒，仍失败以安装器 `68` 拒绝，不开始覆盖旧文件。 |
| Windows `5`、`19` | 权限、文件只读、安全软件阻止或磁盘只读；不擅自放宽 ACL 或修改文件属性。 |
| Windows `39/112` | 磁盘空间不足。预检只能验证当时可写，不能保证后续解包空间充足。 |
| 安装器 `6` | 解包写入失败；新安装器附目标文件，旧安装器可能仅有此笼统退出码。 |
| 安装器 `61/62/64` | 主程序备份、界面备份、卸载器写入失败。 |
| 安装器 `65/66/67` | 网络助手安装、安装登记、退出交接失败；不能归因于网络下载。 |
| 安装器 `68` | 写入预检失败；替换前拒绝，结合目标和系统码定位。 |

检查真实磁盘、安全软件、其他用户仍运行的进程和文件句柄；单凭截图中的退出码 `6` 不能确定哪一种原因。下载已通过不代表安装成功，TUN 有流量也不能证明安装目录可写。失败由可恢复错误框展示具体原因与诊断操作；内核自身不可用时另显示严重错误。

Windows CI 的[旧/新安装器对照](workflows/install-validation.md#平台范围)分别模拟文件占用、只读和 ACL 拒绝，保存实际退出码及诊断。不将“同一提示能由多个场景触发”写成已确定用户现场根因；现场仍需结合失败文件、系统码和安全软件记录。只读属性与拒绝写入权限不是同一条件。

## 桌面启动与托盘

桌面窗口导出的 `data.context.desktop_startup` 保存本进程是否收到 `--background`、是否为更新后重启、窗口可见状态和会话类型。`autostart` 在导出时读取实际配置，区分 `collected` 与 `unavailable`，读取失败不视作未启用。`tray_state` 区分 `initializing`、`created`、`failed`、`not_started`，`tray_error` 保留本次托盘初始化失败的原因；用户关闭警告后仍保留。`created` 只说明原生托盘对象创建成功，不保证用户能在桌面面板看见图标。

`history` 保留至多 96 项启动/显示事件、来源、接收时间和状态变化；重复未变化轮询不填满记录，丢弃数单列。无需先导出，数据目录的 `desktop-startup.json` 与 `desktop-startup.previous.json` 即保留当前/上次记录，CLI 的在线与离线诊断也会读取。`tray_initialization` 保存尝试次数、时限、首尾错误和完成耗时。Linux 导出另有 `linux.autostart`（存在、大小、修改时间、后台参数、是否匹配当前入口、隐藏/禁用）和 `linux.tray_bus`（host、watcher owner、最多 16 个注册项及 PID、是否本进程）。自启动的 `symlink` 标记入口是否为符号链接，`link_resolved` 仅对链接记录解析成功或失败，普通文件为 `null`；未解析链接用 `autostart_link_unresolved` 区分于 `autostart_read_failed`，不导出链接目标。启动时异步采集的同类快照写入 `linux_at_startup`，与导出时的现场分开；查询失败分别记未知。

报告不包含完整命令行、环境变量正文、D-Bus 连接地址或自启动文件正文。`desktop_environment` 仅保留识别到的 COSMIC、GNOME 等固定标签，未知值不原样导出。注册项是有界 D-Bus 标识，不包含订阅或控制凭据。自启动配置存在不证明登录会话实际传入了后台参数；原生对象创建成功也不能反推托盘从未故障。旧报告缺少这些字段时保持未知，不凭“内核启动成功”或没有错误条幅认定托盘就绪。排查入口及行为见[静默自启动与托盘告警](agent-failures/desktop.md#静默自启动与托盘告警)。

## 日志采集和任务历史

先看 `data.core_logs.state`。只有 `collected` 表示成功读取缓冲，内容可以为空。`unavailable` 表示未就绪、读取失败或超时，桌面报告另见 `context.log_error`。`not_sampled`、`not_requested` 表示未采样或未请求，`withheld` 表示凭据文件无法用于脱敏。桌面缓冲最多 500 条，单条 1000 字符。Android 保留最近 300 条，内核消息正文最多 8192 字符。报告另按 64 KiB 截取缓冲末尾。

`data.runtime_diagnostics` 来自当前进程，CLI 在线保存时取后台快照。桌面附加到独立后台时，后台快照另见 `data.context.backend_diagnostics`。旧后台不支持该查询时仍可读取日志。

- `log_stream` 记录控制器日志流连接、最近接收与失败时间、失败阶段、重连次数。主动停止采集不算断流。`dropped_count` 统计丢弃的帧和队列消息，`truncated_count` 统计截短的消息，`evicted_count` 统计缓冲淘汰。桌面另记标准输出和错误输出的读取异常。
- `tasks` 按订阅、Geo、测速、检查更新各保留最近 6 次任务。包含触发方式、开始时间、耗时、阶段和结果，按实际路径补充重试数、错误分类和恢复结果。测速任务完成时，节点结果另见[测速记录](#测速记录)。`active` 为采样时正在执行的任务名称，`active_tasks` 另保留这些任务的编号、触发方式、开始时间和当前阶段。`client_events` 保留最近 32 条桌面启动、停止、配置和失败事件。进程退出后这些内存记录会丢失。
- `core_pid` 是采样时内核进程的 PID，`core_lifecycle` 保留最近 48 条有界生命周期事件，包括启动、停止请求、配置重载请求及其结果、触发来源和安全的数字状态。它用于区分应用主动停止、订阅/保护配置重载和内核自行退出，不能把时间相近的事件单独当作因果证据。
- `last_exit` 记录最近观察到的内核退出。桌面还将最近一次运行中意外退出写入 `core-exit.json`，离线导出见 `data.local_evidence.last_unexpected_exit`。对照启动和观察时间、退出码、Unix 信号、PID、生命周期事件、当时任务及网络恢复结果。`recent_log_events` 只保存退出前日志的固定分类，例如 `mihomo_shutdown`、`panic`、`segfault`、`out_of_memory`、`fatal` 和 `error`，最近 8 条错误仍只保存类别，不落盘原始日志。

## 内核启动与 macOS 网络助手

桌面和 `cor diagnose`（含 `--offline`）从 `data.local_evidence.core_startup` 读取最近一次已完成的本机启动尝试，从 `last_core_startup_failure` 读取最近一次失败。重试成功会更新前者并保留后者。用各自的 `started_at` 和 `version` 对照故障时间。记录含代理模式、Claude 保护状态、后台或更新重启标记、阶段起点与耗时。后台或导出进程退出前尚未写出的结果无法从该文件恢复。

| 字段 | 用法 |
| --- | --- |
| `failed_stage`、`stages` | 区分助手准备、TUN 会话、端口预留、配置生成/校验/写入、内核启动、控制接口就绪和网络模式恢复。 |
| `cause` | 可取得时记录 `io_kind`、`os_code`、HTTP 状态、助手操作和通信阶段。`network_stage` 细分代理、TUN、保护路由和 DNS 恢复。`explicit_timeout` 只标记有超时证据的调用。Darwin 的 `WouldBlock` 或 `os_code=35` 需结合阶段和时间判断。 |
| `controller_checks`、`last_failed_controller_check` | 记录尝试次数和最后失败的检查，区分 `/version`、`/configs`、运行配置就绪和直连下载监听。启动成功前也可能出现短暂失败。 |
| `process_exit`、`cleanup` | 保留启动阶段观察到的退出码或信号，以及失败后的清理或系统代理恢复结果。 |

启动记录使用固定字段，保存最近结果和最近失败各一份。字段不含配置正文、订阅地址、节点、密钥或原始异常文本。引擎准备阶段和应用窗口状态另见[桌面启动与托盘](#桌面启动与托盘)。

macOS 的 `data.local_evidence.network_helper_log` 读取 `/Library/PrivilegedHelperTools/org.clashofrust.network.<UID>/network-service.log` 的末尾，最多读取 64 KiB，标记大小、修改时间和截断，并使用后台日志相同的脱敏规则。`collected` 表示可读取；`missing` 表示日志不存在；`permission_denied` 表示当前用户无读取权限；`unavailable` 表示文件类型或读取异常；`withheld` 表示凭据文件异常而暂不附正文。导出只读当前 UID 的日志，沿用现有文件权限，不执行提权、启动助手或发送请求。新版助手在 stderr 标记 UTC 时间、进程和关键操作耗时，可对照客户端或系统的启动时间；旧助手日志可能没有这些标记。重新授权安装助手会替换其目录，旧日志可能随之清理，仍可从应用数据目录读取最近启动失败记录。

## 桌面 TUN 启动与覆盖

桌面导出和 `cor diagnose`／`--offline` 共用 `data.tun_configuration`，只提取生成运行配置的地址族及路由/DNS 覆盖字段，最多读取 4 MiB，不读取链接或特殊文件，不输出订阅节点、密码、控制密钥或上游 DNS 正文。`source=generated_runtime_config` 明确它是文件快照；`ipv6_enabled` 不证明实际存在 IPv6 TUN。启动校验结合控制接口实际配置、上联 IPv6 地址条件和路由，`tun.inet6-address` 为空不能独自证明本机没有 IPv6。缺少、不可读、过大与无效文件分开记录。

| 内部标记 | 保存位置 | 含义与处理 |
| --- | --- | --- |
| `tun_ipv6_not_configured` | 内核/客户端缓冲日志 | 允许 IPv6，但内核未创建 IPv6 TUN 地址；结合上联地址和实际路由判断，不单凭此项停止 IPv4 TUN |
| `tun_ipv4_route_bypass` | `host_routes.warnings` | IPv4 示例仍经过非 TUN 接口；启动校验失败并回滚，运行中显示绕行提示 |
| `tun_ipv6_route_bypass` | `host_routes.warnings` | 当前需要接管的 IPv6 样本经过非 TUN 接口；本机确认没有可用 IPv6 时不生成，保护期间同样适用 |
| `tun_current_uid_route_bypass` | `host_routes.warnings` | 普通路由进 TUN，但当前 UID 的 TCP/443 路由样本走物理接口；核对 UID、mark 及重定向策略，不等于已证实 TLS 故障 |
| `route_unavailable`／`route_query_timeout` | `host_routes.ipv4/ipv6.reason` | 未取得可判定样本；未知不是网络成功或失败 |

[地址族校验与验证边界](agent-failures/network-recovery.md#linux-tun-地址族与启动校验)见网络恢复说明；不把物理 IPv6 路由单独归因于桌面环境或权限。

`host_routes.ipv6_uplink` 保存本机上联地址条件及每接口可用、tentative、重复地址计数，不导出完整地址；地址读取失败为 `unknown`。`coverage_expectations` 保存本次检查要求和来源（`no_uplink_ipv6`、`ipv6_disabled`、`claude_protection`、`current_settings`、`unknown`）。缺失 IPv6 与 IPv6 绕行是不同状态，普通 TUN 和保护均按[同一边界](ipv6-tun.md#判定)判断。

Linux 的桌面导出及 `cor diagnose`／`--offline` 另保存：

- `host_routes.network_namespace`：采样者所在网络命名空间，不能用另一命名空间的 TUN 证明本命名空间已接管。
- `host_routes.tcp_uid_samples`：普通观察保留当前有效 UID 的两个固定目标 TCP/443 查询；诊断另补 root 对照，root 通过 sudo 运行时改与 `SUDO_UID` 比较。不以另一用户身份发送网络请求。
- `host_routes.policy_rules`：两种地址族的策略表号、优先级及 UID、mark、接口、协议/端口选择条件，不导出任意字段。每族限 64 KiB、256 条，截断记 `partial`；不可读、超时及格式无效保持 `unknown`，不能推定没有限制。
- `tun_configuration` 追加 UID/UID 范围、接口及排除地址配置，区分“没有配置限制”和“显式限制其他用户”；仍为生成文件快照，不替代实时内核状态。
- `data.local_evidence.linux_installation`：只读采集 `/opt`、`/opt/clash-of-rust` 及 6 个固定子路径的元信息（类型、八进制权限、`uid`/`gid`、`nlink`、`mtime`/`ctime`、POSIX ACL 与 capability 摘要，以及当前进程 `O_RDONLY`/`O_PATH` 打开判定），并附有界读取的发行版标识、`/opt` 挂载选项摘要和当前进程安全上下文（UID、`NoNewPrivs`、`CapEff`/`CapBnd`、LSM 上下文）。不调用外部命令，不导出设备路径、订阅或控制凭据，非 DEB 环境下缺失路径记 `missing` 且不触发失败标记。

普通覆盖检查优先当前 UID 的有效 TCP 样本，不借用 root 或未知样本；`auto-redirect` 的转发标记例外、旧报告兼容及查询边界见[跨用户路由检查](network-paths.md#跨用户路由检查)。`tun_configuration.auto_redirect` 保留生成配置开关。只有对照用户和策略表查询限于诊断导出；`policy_unavailable`、`policy_query_timeout`、`invalid_policy_response`、`policy_response_too_large`、`tcp_route_unavailable` 是取证标记，不直接弹窗。

## 代理关闭与局域网共享配置

桌面导出、Android 导出与 `cor diagnose --output`（含 `--offline`）共用 `data.proxy_configuration`，用于排查「关闭代理后仍未直连」或「局域网共享走直连/不可用」等问题；桌面报告另在 `data.context.proxy_settings`、在线 `cor diagnose` 另在 `data.proxy_state` 保存当前进程/后台的内存摘要，便于对照磁盘设置与实时状态。

| 字段组 | 内容与排查用法 |
| --- | --- |
| `proxy_configuration.settings` | 来自 `settings.json` 的非敏感路由偏好：`run_mode`、`proxy_mode`、`proxy_off_direct`、`mixed_port`、`lan_sharing`、`lan_proxy_when_off`、`lan_port`、`lan_password_required`、`claude_protection`、`dns_override`、`fake_ip`，以及推导出的 `effective_routes_direct`、`effective_lan_keeps_proxy`、`effective_core_mode`。不含控制密钥、局域网用户名或密码。 |
| `proxy_configuration.runtime_config` | 来自生成 `runtime/config.yaml` 的实际落盘快照（受 4 MiB 上限和普通文件校验保护）：`mode`、`mixed_port`、`allow_lan`、`bind_address`、`lan_listener_present`、`lan_listener_port`、`lan_listener_auth_configured`、`direct_download_listener_present`、`dns_use_system_hosts`、`dns_direct_nameserver_is_system_only`、`dns_direct_nameserver_follow_policy`。不输出自定义 DNS 服务器地址、订阅节点或任何凭据。 |

排查「关闭代理后无法直连或仍走节点」时，先核对 `settings.proxy_mode`、`settings.proxy_off_direct`、`settings.lan_sharing` 与 `settings.lan_proxy_when_off`，再对照 `runtime_config.mode` 与 `runtime_config.dns_direct_nameserver_is_system_only` 是否一致。

## 双栈连接路径

桌面、Android 的诊断导出在 `data.context` 保存 `connection_paths` 和 `outbound_dial_failures`。CLI 使用 `cor diagnose --output cor-diagnose.json`，两个字段位于 `data` 下。从 TUI 可按诊断提示使用同一命令。采样为只读控制器查询，时限为 3 秒，每次最多保留 24 条当时活动的连接，`active` 和 `truncated` 标明覆盖范围。没有运行内核或 CLI 使用 `--offline` 时记为 `not_sampled`，查询失败或超时记为 `unknown`。

| 字段 | 取证范围 |
| --- | --- |
| `entry`、`protocol` | 来自内核记录的 TUN、HTTP、CONNECT、SOCKS 等入口与 TCP/UDP。看到 HTTP 入口不能区分系统代理设置和应用自身的代理配置，活动列表里没有连接也不能证明绕过。 |
| `outbound_chain` | 按内核顺序保留最多八跳。内置 `DIRECT`、`REJECT` 等保留名称，自定义节点和组仅以同报告内的数字代号区分。具体规则和节点可在设备上的「连接」详情查阅。 |
| `reported_remote_family` | 只从内核的 `remoteDestination` 得到 IPv4 或 IPv6。域名和缺失值记为 `unknown`；不使用可能是 Fake-IP 的 `destinationIP` 代替。代理链中的远端值可能来自节点地址，不能推断节点向最终目标使用的地址族。 |
| `observed_stage`、`traffic` | TCP/UDP 的跟踪器是否已创建，以及当时有无上传和下载字节。只有上传可作为收发卡住的线索，不能据此诊断 TLS、QUIC、服务端超时或确认上传内容已被收到。 |
| `outbound_dial_failures` | 当前日志缓冲中匹配 TCP/UDP 出站初始化失败格式的行数。同一失败的重复记录或重试均可能增加计数，有些协议的初始握手也在这个阶段。计数独立于活动连接列表，不能对应到某一行连接。未读取日志时记为 `not_sampled`。 |

新增字段只包含分类、计数和链路代号，不含连接 ID、完整域名、IP、节点名或日志正文。故障时先在「连接」详情查看是否有对应请求和实际策略，再及时导出诊断。对比同设备同网络的开关 TUN 或单项 IPv4 出站测试，记录时间和是否能重复出现。Clash of Rust 已默认打开 `tcp-concurrent`；握手竞速解决的是建连阶段。对原本走直连、已确认 IPv4 健康且反复出现 IPv6 握手后卡顿的域名，可试局部 `ipv4-prefer`，仍复现再用 `ipv4`。IPv6 字面地址和 UDP 没有可通用重放的回退路径。协议和字段依据见 [Mihomo 连接跟踪](https://github.com/MetaCubeX/mihomo/blob/v1.19.35/tunnel/statistic/tracker.go)及[RFC 8305](https://www.rfc-editor.org/rfc/rfc8305.html#section-9)。

## 测速记录

桌面和 Android 报告的 `data.context.measurements`、`cor diagnose` 的 `data.measurements` 保存当前进程/后台最近四次已完成的测速摘要。CLI 后台通过可选 `Meta.measurements` 传给附加前端；旧后台没有该字段时视为无记录。当前进程中重新应用设置或切换控制端口会保留记录，进程退出后不保证仍有这些内存记录。

每项含 `schema=1`、`scope`、UTC 开始时间、耗时、结束阶段、请求次数、成功数、节点失败数、控制请求失败数、错误码计数及 HTTP 状态计数。`completed=true` 表示这一轮请求处理完成，节点仍可能失败；不能据此认定所有节点可用。同一控制接口的全部测速（单节点、策略组、全部、定时及复测）共用 10 个并发名额，重叠的相同探测（同一节点、目标与预期状态）合并为一次请求。每项探测默认向内核发 1 次请求，单次内核探测参数为 5000 ms，测速请求的控制客户端超时为 10 秒，其他控制查询为 8 秒，两者不能混淆。

目标只记录 `gstatic_generate_204`、`cloudflare_trace` 或 `subscription_custom`，不保存自定义测速 URL、查询参数、节点地址、订阅令牌或任意控制响应正文。记录阶段包括 `query_nodes`、`query_providers`、`measure`、`reset_automatic_group`、`read_automatic_selection`、`verify_controller`、`complete`。准备、provider 查询及组状态更新失败可能使 `attempted=0` 或保留之前已完成请求的计数，应结合 `phase` 与 `failure` 判断。

| 内部错误码 | 依据 | 计入节点失败 | 排查方向 |
| --- | --- | --- | --- |
| `node_timeout` | mihomo 测速端点返回 HTTP 504 | 是 | 节点、DNS、线路及测速目标；这不是控制连接超时 |
| `node_failed` | 测速端点返回 HTTP 503，或有效响应中的延迟为 0 | 是 | 探测失败但原因未细分，结合同时段内核日志；不能直接断言节点服务器离线 |
| `controller_connect` | 无法建立控制接口连接 | 否 | 内核/端口/本机访问路径 |
| `controller_timeout` | 控制请求连接、等待响应或读取超时 | 否 | 控制接口响应与负载，不把全部节点标为失联 |
| `controller_authentication` | HTTP 401/403 | 否 | 当前实例与控制密钥是否匹配；密钥不进入报告 |
| `controller_http` | 其他异常 HTTP 状态，或准备/组操作的非成功状态 | 否 | API 兼容性、内核状态及对应阶段 |
| `controller_response` | JSON 无效、缺少 `delay`、类型错误、额外内容或响应超过 4096 字节 | 否 | 控制响应格式与版本；不把缺字段默认为 0 |
| `missing_node` | 测速端点及 provider 路径无法找到目标 | 否 | 节点是否已被订阅更新、删除，provider 是否完成加载 |
| `invalid_probe` | 测速端点返回 HTTP 400/422 | 否 | 测速 URL、预期状态及参数 |
| `query_failed` | 其他无法归类的准备、传输或组操作错误 | 否 | 保留阶段和可读错误，不能猜为网络或节点故障 |

单个请求出错不中断本轮：其余节点照常测完并逐项显示，`controller_connect`、`controller_http`、`controller_response`、`query_failed` 以及普通测速中内核返回的 `node_timeout`（HTTP 504）在本轮末重试一次（单节点测速直接重试一次 `node_timeout`，不阻塞主队列，也不对已双目标确认的全部节点失联复测或 `node_failed` 重试，`attempted` 与对应计数计入重试）。某个探测超过客户端超时而同轮控制接口已应答其他探测时，按该节点 `node_timeout` 计入且不再重试，避免单个卡住的节点拖垮整轮；同轮没有任何应答时仍记 `controller_timeout`；单节点测速改为用 2 秒内的 `version` 查询确认控制接口仍应答。重试后仍有非节点类错误时本轮明确失败，不再用 `unwrap_or(0)` 吞掉错误；不发布不完整的最终结果，自动组的当前节点请求失败时也不记作该组超时，不触发“全部节点不可达”恢复确认，旧测量值也不冒充本次结果。只有收到有效节点失败结果后，才沿用双目标确认与保留接管的策略。成功响应仍保持 CLI 原有的节点到延迟数值映射。

状态分类依据固定依赖 mihomo `v1.19.35` 的 [`getProxyDelay`](https://github.com/MetaCubeX/mihomo/blob/v1.19.35/hub/route/proxies.go) 和 [provider 路由](https://github.com/MetaCubeX/mihomo/blob/v1.19.35/hub/route/provider.go)；后续升级须同时核对这些语义。

## Android 现场

平台快照中的 `vpn.failures` 保留最近 12 条建立连接、停止转发、关闭接口或同步保护失败的时间、阶段和异常类型。`tun_reader` 表示内核停止读取 VPN 数据并已尝试恢复，附 `detail`：`poll` 为接口状态，`read` 为随后一次读取的结果，`last` 为最后一次读取的字节数，`stop` 为停止信号计数（0 为因读取错误退出，1 为收到停止信号，`closed`/`replaced` 为信号描述符被关闭或挪用）；不含地址。`incident_notifications` 提供通知投递结果、拒绝和限频计数。

平台摘要的 `display` 记录屏幕当前刷新率 `refresh_rate`、当前分辨率支持的最高刷新率 `highest_refresh_rate`，以及应用是否已申请后者（`requested`）。已申请而当前值仍较低，说明系统、省电模式或厂商名单限制了刷新率。

平台摘要另外记录活动网络是否为 VPN、是否通过系统验证、最多八个底层网络的类型、DNS 地址族数量、Android 10 起的 MTU 和 Android 9 起的私人 DNS 状态；系统不支持的字段不会出现。不记录 DNS 地址、Wi-Fi 名称、网络标识或私人 DNS 主机名；系统验证失败和私人 DNS 开启都只是观察结果，不能单独作为断网原因。

`socket_protection.required` 表示当前是否已安装保护器并要求新 socket 绕过 VPN，另有本进程累计调用/失败计数；计数来自实际 `protect(fd)` 回调和底层 socket 控制错误，不包含 FD、节点或目标地址。失败数为 0 不证明历史所有流量正常；未启用 VPN 时保护器未安装是正常状态。VPN 连接、待授权/启动、代次和最近错误分别记录，避免把内核运行当成系统 VPN 已连接。

`application_routing` 保存按应用出站识别的累计计数，不包含应用清单、节点名或目标地址。`supported` 表示 Android 10+ 的宿主接口可用；`owner_queries`/`owner_failures` 为连接归属查询和失败，`matches` 为应用规则选择，`missing_targets` 为目标缺失或 PASS，`missing_rejected` 为其中实际按失效策略拦截的连接，`udp_rejected` 为指定目标不支持 UDP 的拦截次数。模式和保护导致规则暂停时不增加命中，累计计数非本轮结果，也不能替代逐连接的 UID/出站验证。

| 内部标记 | 含义与边界 |
| --- | --- |
| `APP_OWNER_LOOKUP_FAILED` | 原始元组缺失、系统拒绝、隔离 UID 或无可识别连接；一分钟至多记录一次，连接跟随配置，不伪造应用归属 |
| `APP_OWNER_IDENTITY_CHANGED` | 绑定包名已卸载或其当前 UID 与连接不符；计入归属失败，连接跟随配置，避免 UID 复用继承旧绑定 |
| `missing_targets` 增加 | 当前规则目标缺失，按该规则失效策略跟随配置或拦截；不等于节点超时 |
| `APP_TARGET_MISSING_REJECTED` / `missing_rejected` 增加 | 实际连接因失效策略被拦截；日志每分钟至多一条，后台服务触发可恢复提醒；显式 REJECT、测速失败及 UDP 能力不足不计入 |
| `udp_rejected` 增加 | 目标仍存在但不支持 UDP，拒绝该 UDP，不能继续落到其他出站 |

`incident_notifications` 保留尝试、已投递、限频和被拒绝次数，最近投递状态（`posted`、`rate_limited`、`permission_denied`、`notifications_disabled`、`channel_disabled`、`delivery_failed`）、系统通知权限及两类通道状态。服务事件仅持久保存类型、严重度及待查看序号，应用在前台实际接纳警告后才确认；严重提示遮挡、Activity 在后台或原生确认调用失败时保留待呈现事件，重试不重复填充错误历史，旧回调不确认新序号。系统通知点击可重新显示对应简要警告。不保存错误原文、应用列表、节点或订阅地址，详细原因仍在应用错误记录与服务日志中。通知被限频或拒绝不等于已显示，更不改变网络规则。

Android 内核缓冲日志附 `[observed_at=UTC时间]`，代表客户端收到日志的时间，不等同内核产生事件的精确时间；仍受现有缓冲及单条长度上限约束，不能恢复已丢失的历史。

Android 文档选择、导出和导入失败另外在应用日志中记录 `DOCUMENT_PICKER_FAILED`、`DOCUMENT_EXPORT_FAILED`、`DOCUMENT_IMPORT_FAILED` 及异常类型，不写入 URI 或文件正文。界面保留具体错误；诊断导出回归先核对实际待写入内容，再检查保存结果和写入错误，不能将空文件或文件选择器已经打开当作导出成功。

## 网络工具

[网络工具箱](network-tools.md)报告的错误码仅用于导出分析，界面展示逐项可读原因。GUI 诊断中的 `network_tool`、`network_tests`、`network_test_codes` 只保存当前检查；不写历史、不上传正文。

| 错误码 | 含义 |
| --- | --- |
| `invalid_target` / `invalid_options` | 非法地址、凭据、控制字符、协议或参数越界；未发送请求 |
| `core_unavailable` / `controller_unavailable` | 本机代理或内核查询接口不可用，不自动启动后台 |
| `protection_restricted` / `udp_disabled` | 保护或 UDP 设置拒绝该探针；不作为断网 |
| `dns_timeout` / `dns_failed` / `dns_no_address` | 内核解析超时、失败或无地址 |
| `dns_response_invalid` / `dns_no_record` | 记录响应缺少状态，或查询成功但没有指定类型的回答 |
| `controller_query_failed` / `controller_response_limit` / `controller_response_invalid` | 控制查询被拒、响应超过上限或格式/完整性异常 |
| `family_no_address` / `family_timeout` | 此地址族无记录或实际连接超时；无 IPv6 不等于绕行 |
| `ping_no_response` | 全部 ICMP 探测均未收到响应；可能被过滤，不等于断网 |
| `trace_unavailable` | 系统没有可用的路由追踪命令 |
| `target_unconfirmed` | 节点已接受连接，但目标端口没有主动回应，无法确认是否开放 |
| `trace_destination_unconfirmed` | 未观察到目标逐跳响应；可能达到跳数上限、设备不回包或输出无法识别，不等于网站不可用 |
| `proxy_authentication` / `proxy_response_invalid` | 本机 SOCKS5 认证拒绝或响应不合规 |
| `proxy_rule_denied` / `proxy_target_unreachable` / `proxy_target_refused` | 规则拒绝、目标不可达或连接拒绝 |
| `proxy_command_unsupported` / `proxy_family_unsupported` / `proxy_target_failed` | 代理不支持命令、地址族或其他连接失败 |
| `http_timeout` / `http_connect_failed` / `http_body_failed` / `http_redirect_failed` / `http_failed` | HTTP 超时、连接、正文、跳转过多或其他请求失败 |
| `tls_failed` / `certificate_display_invalid` | TLS/证书验证失败，或握手成功后证书字段无法展示 |
| `tls_certificate_expired` / `tls_certificate_not_yet_valid` | 证书过期或尚未生效 |
| `tls_certificate_name` / `tls_certificate_issuer` / `tls_certificate_invalid` | 域名不匹配、未知颁发机构/链不完整或其他证书验证失败 |
| `download_http_status` / `empty_response` / `source_limited` | 下载收到非成功状态、无正文，或服务器中途停止提供数据 |
| `udp_invalid_response` / `udp_no_response` / `udp_io_failed` | DNS 响应不匹配、无响应或 UDP 通信失败 |
| `component_unavailable` / `permission_denied` / `process_failed` | 系统组件缺失、拒绝权限或探针非零退出 |
| `connection_refused` / `connection_timeout` / `connection_closed` / `connection_interrupted` | 拨号拒绝、超时、提前关闭或断连 |
| `route_direct` / `route_tun` / `route_entry_unknown` | 节点线路：检测请求走了直连、TUN/VPN 接管探针，或内核未提供节点入口地址 |
| `exit_unknown` / `return_unavailable` | 节点线路：未查到出口网络，或公共探针没有返回回程结果 |
| `probe_timeout` / `probe_io_failed` / `probe_failed` | 总预算耗尽、其他 I/O 或未归类错误 |
| `route_not_observed` / `dns_not_observed` / `not_observed` | 缺乏观测证据，不能伪造成功 |
| `cancelled` | 用户取消；迟到结果丢弃 |

`information`、`not_applicable`、`literal_ip`、`process_output`、`output_truncated`、`byte_limit`、`time_limit`、`completed`、`section` 是说明、分段标题或正常结束原因，不单独表示失败。原有网站检查保留 `probe_failed` 分类和逐项详情。

## 回归与现场导出

普通 CI 按测速、诊断和 Android 宿主相关源码改动选择实际 APK 回归；全版本诊断专项须维护者显式选择 `verify_diagnostics`，见[测试入口和验证边界](workflows/android-compatibility.md#测速与诊断专项)。覆盖成功与拒绝连接混合、VPN 开关、控制认证失败、恢复后复测及真实诊断文件写入；模拟器中的确定性故障不能直接解释用户现场。

混合测速夹具经本地 HTTP 代理连接隔离源站；测速 URL 的目标必须与源站允许的 CONNECT 地址一致，否则两个节点都会真实失败，不能用于验证“一成功、一失败”。批量控制异常夹具须把节点放入策略组，确保实际发出请求，避免空批次的成功结果掩盖分类问题。

用户复现后应尽快在日志页点“诊断”保存 `cor-diagnose.json`，附上操作步骤和发生时间；不要先重启进程再导出，否则可能失去内存中的测速摘要。CLI 对应 `cor diagnose --output cor-diagnose.json`，后台无法连接时用 `cor diagnose --offline --output cor-diagnose.json`。报告留在本地，分享前检查敏感内容。

## 现场证据边界

核对错误与采集时间、内核及 VPN 状态。稍后导出的报告不一定保留故障发生时的网络条件；DIRECT 拨号拒绝、IPv4/IPv6 超时不能代替逐节点测速状态和套接字保护结果，`pending` 也不能当作检测失败。

测速路径保留真实错误分类。上游 [`dialer.go`](https://github.com/MetaCubeX/mihomo/blob/v1.19.35/component/dialer/dialer.go) 在安装 `DefaultSocketHook` 后，TCP/UDP 拨号已跳过 `interface-name` 与 `routing-mark`；本应用初始化时就安装该 hook，不能仅凭订阅含桌面网卡字段认定它导致 Android 故障。没有充分证据时不改写订阅或 provider override，也不改变节点协议、DNS、证书验证及出站链。先取得同一次复现的报告，核对阶段、HTTP 分类、VPN 和保护计数，再决定是否需要具体节点协议或 DNS 专项。
