# 配置、检测与维护

[CLI 入口](../cli.md)。下表命令省略 `cor` 前缀，通用参数和退出码见入口文档。

## 配置、诊断与检测

GUI、CLI 与 TUI 的网络工具、参数、平台限制和错误结果见[网络工具箱](../network-tools.md)。

| 命令 | 作用 |
| --- | --- |
| `config get [KEY]` | 读取设置，凭据默认隐藏 |
| `config set KEY VALUE` | 修改单个受支持设置，不覆盖其他并发修改 |
| `config check` | 校验实际合并配置 |
| `config effective [-o FILE]` | 查看运行配置；完整内容需 `--show-secrets` |
| `config override show [--show-secrets]` | 查看全局覆写，终端输出 YAML，JSON 同时返回启用状态 |
| `config override check [FILE]` | 校验文件或现有覆写，不写入 |
| `config override apply [FILE] [--state on\|off]` | 应用文件和启用状态，至少提供一项 |
| `config override edit` | 在本机交互终端直接编辑全局覆写 |
| `diagnose [--url URL --host DOMAIN --offline -o FILE] [--all-users]` | 网络检测或离线现场采集；Linux root 用 `--all-users` 只读核对跨用户 TUN 持有进程；[报告与日志边界](runtime.md#故障反馈与诊断报告) |
| `dns DOMAIN [--system]` | 默认只查内核，显式 `--system` 使用系统解析 |
| `network check URL` | 与界面共享网址检查：系统与内核 DNS、代理端口、网站响应及本次请求线路；支持 `--json` |
| `ip-check list [--category NAME --filter TEXT]` | 查看内置检测项目与 ID |
| `ip-check [ID] [--category NAME -o FILE]` | 全部、分类或单项测试；最多同时执行 3 项 |
| `claude check [--details] [-o FILE]` | Claude 风险与出口 IP 质量摘要，按需展开完整报告 |
| `claude audit [--offline -o FILE]` | 检查当前终端和已记录的项目配置；离线模式不启动内核或请求检测网站 |
| `claude browser [--open] [--details] [-o FILE]` | 创建本机真实浏览器采样入口并等待报告 |
| `claude protect [on\|off] [--yes]` | 可逆保护、锁定节点、TUN/DNS/规则覆盖及实时异常流量拦截；开启时关闭已有内核连接 |
| `claude watch [--interval 1]` | 只读观察 Claude 相关请求的真实线路，同时输出共享 `protection_status` 接管状态及拦截记录 |

`config override check` 与 `apply` 可用 `-` 读取 stdin。`apply` 省略 `--state` 时沿用当前启用状态，仅传 `--state off` 会停用并保留已保存文本。草稿上限 128 KiB，校验和应用均沿用[全局覆写事务与保护限制](../subscriptions.md#全局-yaml-覆写)。`show` 默认遮盖识别到的凭据，控制密钥始终遮盖。若需用自己的编辑器完整修改，可用 `cor config override show --show-secrets > draft.yaml` 保存到私有位置，再校验并应用该草稿。

在交互终端运行 `cor config override edit` 可直接修改已保存的覆写，包括当前停用的覆写。按 `Ctrl+K` 校验，再用 `Ctrl+S` 应用。完整快捷键见[终端编辑](tui.md#设置与管理表单)。

`cor config get tailscale` 只显示本地配置中的开关偏好，默认关闭。该设置仅在 Android 生效，桌面端不启动此出站，也不通过 `config set` 修改它。

`config set` 支持 `mixed_port`、`lan_sharing`、`lan_proxy_when_off`、`lan_port`、`lan_password_required`、`lan_username`、`lan_password`、`secret`、`dark`、`theme_mode`、`appearance_style`、`theme_pack_disabled`、`language`、`accent_color`、`text_scale`、`hardware_acceleration`、`tray_speed`、`update_prereleases`、`update_check_interval_minutes`、`mihomo_update_interval_minutes`、`dns_override`、`fake_ip`、`fake_ip_exclusions`、`fake_ip_disabled_defaults`、`ipv6`、`udp`、`delay_interval_minutes`、`subscription_update_interval_minutes`、`node_sort`、`tui_node_sort`、`proxy_groups_paginated`、`profiles_paginated`。值先按 JSON 解析，否则视为字符串，例如 `cor config set ipv6 false`、`cor config set theme_mode dark`。`proxy_groups_paginated` 默认为 `false`，桌面与 Android 代理页默认显示全部代理组；设为 `true` 后启用代理组分页（桌面每页八组），不影响组内节点分页或 TUI。控制端口由后台自动选择并处理冲突，不提供手动设置；混合端口仍可修改。[局域网共享](../network-paths.md#局域网共享)用 `cor config set lan_sharing true` 开启，自动生成的密码用 `cor config get lan_password --show-secrets` 查看。枚举取值见 `config get`；模式、订阅、规则、全局覆写与保护必须使用各自命令，不能绕过校验与保护锁定。

`subscription_update_interval_minutes` 为远程订阅自动更新间隔，默认 60，允许 0–10080，0 关闭；不会更新本地 YAML，失败保留原状态，细则见[订阅自动更新](../subscriptions.md)。

`mihomo_update_interval_minutes` 为桌面端检查 Mihomo 新版本的间隔，默认 60，允许 0–10080，0 关闭。只提示新版本，不自动下载；固定使用某一版本时同样检查。内核管理页的「新版本提醒」开关修改同一设置：关闭写入 0，重新开启写入 60。纯 CLI 后台不执行该任务。

关闭 `dns_override` 会同时关闭 `fake_ip`，运行配置改用 `redir-host`，其他订阅 DNS 字段保留。`fake_ip_exclusions` 是自定义排除项的 JSON 字符串数组，最多 64 项，例如 `cor config set fake_ip_exclusions '["+.example.com"]'`；DNS 覆盖内置兼容项不占自定义额度。`fake_ip_disabled_defaults` 记录被移除的内置项，只接受内置域名，例如 `cor config set fake_ip_disabled_defaults '["+.tailscale.com"]'`；设置为 `[]` 可还原全部内置项，自定义列表保留。这两个数组均保存到设置，重启后继续生效；禁用客户端内置项不会删除订阅自身的同名过滤规则。桌面提供来源标注与一键还原，见[界面说明](../../crates/client-ui/README.md)。

桌面、CLI 和 Android 使用客户端管理的 DNS 且启用 IPv6 时，对 `weixin.qq.com`、`wx.qq.com`、`weixin.com`、`wechat.com` 及其子域过滤 AAAA 应答。此策略按域名生效，其他应用访问同一域名也会受影响。保留原有分流、全局 IPv6 和系统网卡设置。默认 Fake-IP 继续分配虚拟 IPv4；订阅设置了 `fake-ip-range6` 时，对上述域名使用真实地址以避免虚拟 IPv6 抢先应答。

关闭 DNS 覆盖且订阅已提供 DNS 时沿用订阅策略。自定义 hosts、优先命中的域名集合、指定网卡的 DHCP、独立直连解析器、应用自带解析或直接连接 IP 可能绕过过滤。具体边界见[微信域名解析](../agent-failures/network-recovery.md#微信域名解析)。

共享运行配置在订阅未指定 `dns.ipv6-timeout` 时，在 A 查询结束后额外等待慢 AAAA 最多 100 毫秒，与内核默认一致；开启 Claude 保护时为 1000 毫秒。超时后先用 IPv4 连接，AAAA 在后台继续查询并缓存。显式值不覆盖，原订阅不变。该等待不保证 IPv6 网络或节点可达，排查和验证边界见[IPv6 节点域名解析](../agent-failures/network-recovery.md#ipv6-节点域名解析)。

检测完成的退出码为 0，可用性与风险应读取报告字段，不能只看退出码。检测报告表示真实观察结果；单项检测失败记为 Failed，不将网络失败当作“可用”。浏览器采样需要用户打开本机入口，在没有真实浏览器的 SSH 会话中不会伪造 WebRTC/指纹结果。报告不读取 Claude 账户 Cookie、令牌或登录内容。项目审计使用 CLI 所在的当前工作目录和终端环境，不套用 GUI/后台启动时的环境。

`ip-check` 各服务可显示对应的同域探针出口；没有有效结果时保持未确认，JSON 的 `target_exit` 为空。通用出口查询直接显示查询结果。测量及隐私边界见[原生 IP 与平台检测](../../resources/ip-check/SOURCE.md)。

`dns` 的查询路径见[保护与 DNS](../claude-protection.md#dns-与-tailscale)。默认查询成功后，JSON 保留历史来源值 `core/proxy`，文本显示「内核 DNS」。

`diagnose` 不会启动后台或恢复 TUN；后台未运行时仍检查系统 DNS、无代理环境变量的系统路由 HTTP，以及 Linux 的示例目标路由。内核运行时再检查其 DNS、本地代理和 IPv4/IPv6 出口。`--host` 和 `--url` 可指定故障服务的域名与 HTTP(S) 地址；返回 401、403 等也只是 HTTP 状态，不表示该服务已可登录或正常使用。报告只列出常见代理环境变量是否存在，不显示其值。两个路径的结果、域名及路由可能不同；故障排查和手动刷新边界见[联网恢复](../agent-failures/network-recovery.md#长时间运行后的服务不可达)。

`network check` 接受域名或网址，分别检查 HTTPS 和 HTTP，优先采用已连通的 HTTPS；仅当 HTTPS 连接或 TLS 失败、HTTP 有响应时采用 HTTP。403、500 等响应仍证明已建立连接，不因此降级。自定义端口在两次检查中保留；未指定端口时分别使用 443、80。此选择仅用于本次诊断，不更改代理、订阅、浏览器或更新下载协议。

检查不会启动后台、跟随重定向或读取网页正文；报告只显示目标源站，不保存路径和查询参数。网站请求经当前内核混合端口，按该请求的本机连接识别实际链路和匹配规则，显示所采用协议的线路；连接过短、被拒绝或控制记录不可用时标为未确认，不用所选节点冒充结果。该线路仅适用于本应用本次请求，其他应用可能命中进程或应用规则。系统 DNS 可能返回 Fake-IP；保护开启或保护状态未知时不单独查询系统解析器。逐项 `success` 为 `true`、`false` 或 `null`（未确认），HTTP 响应不代表服务可用或登录成功。GUI/TUI 只保留当前结果，切页取消并清空，不写入检查历史。

出口查询请求 JSON 格式，并兼容纯文本 IPv4/IPv6；只有成功 HTTP 状态和有效 IP 才报告出口地址。错误页、缺少或无效 `ip` 字段、超大响应均报告检测失败，不把解析错误当作 IPv4/IPv6 网络不可用的证据。0.6.6 正式版的 CLI 曾请求纯文本接口后按 JSON 解析，可能出现 `trailing characters`；该现象须与真实连接、TLS 或目标服务错误分开排查。

保护开启会强制 TUN、UDP、加密 DNS 及广泛的 Claude 关联规则，可能影响共享服务；关闭按现有保护恢复机制还原此前配置。操作系统授权仍需用户同意。保护状态持久保存，重启后按原有机制恢复；节点、模式和网络覆盖设置在保护期间保持锁定。

## 维护与后台自启

| 命令 | 作用 |
| --- | --- |
| `geo status` / `geo update` | 查看或校验更新 Geo 数据 |
| `core list` / `core available` | 查看内置和已下载的 Mihomo 内核，或可添加的官方版本 |
| `core add VERSION` / `core remove VERSION` | 下载并校验一个版本，或删除未使用的版本 |
| `core use auto\|bundled\|VERSION` | 自动使用最新、使用内置或固定某一版本，运行中的内核会重启 |
| `core update` | 下载最新版本，并改为自动使用最新 |
| `update check` | 按已保存的更新通道检查；默认仅正式版 |
| `update download -o FILE` | 下载并校验当前平台安装包，不安装 |
| `update install --yes` | 下载并校验后安装；Linux 无窗口时在当前终端授权、等待结果并恢复原后台与内核运行状态。有窗口及其他桌面平台沿用系统安装助手 |
| `update status` | 不启动后台，读取本账户和数据目录中的最近安装结果；区分准备、安装中、成功与失败 |
| `autostart` | 查看或设置[自启动](#自启动)。Linux 为 `off`、`login`、`boot`，旧参数 `on` 等同 `login`；Windows 和 macOS 为 `on`、`off` |
| `service install --yes` | 只配置 CLI 后台的登录自启，不涉及桌面程序 |
| `service remove --yes` / `service status` | 删除或查询 CLI 后台登录自启 |
| `notify [MESSAGE]` | 与 Claude 拦截共用系统通知接口，默认“喵!” |
| `completion bash\|zsh\|fish\|powershell` | 输出上下文补全脚本；命令、选项、`config get/set` 键和常见枚举值由本地同步补全，不启动后台 |

内核命令完成后列出全部版本和实际运行的版本；选择规则、失败恢复和 TUN 授权见[内核更新边界](../security-boundaries.md#mihomo-内核更新与特权同步边界)。Claude 保护开启时只能查看 `core list`。

Geo 状态区分上游数据版本和本机上次成功手动更新的时间；没有本机记录时显示“暂无记录”。[应用升级后的 Geo 选择规则](../network-paths.md#应用升级后的-geo-数据)也适用于 CLI 启动的后台。

Geo 更新后后台因备份缺失无法启动时，启动恢复仅保留通过整组校验的当前数据，并保存原事务、清单及残余备份；不把此前更新记为成功。未通过校验时保留现场并报错，详见[Geo 恢复与启动](../agent-failures/downloads.md#geo-恢复与启动)。资源缺失报错会列出实际程序及资源查找目录，可核对完整安装位置或 `--resources PATH`，不要直接删除恢复记录。

后台请求超时或中断会取消尚未提交的订阅、Geo 和客户端更新下载；安装交接一旦开始，系统安装程序可能已经启动。慢网可用 `--timeout N` 延长请求等待，详见[下载任务](../agent-failures/downloads.md)。

### 自启动

桌面设置、终端界面和 `cor autostart` 是同一个选项。Windows 和 macOS 只有“后台自启动”开关，开启即登录后启动。Linux 有三项：

| 选项 | 登录桌面前 | 登录桌面后 |
| --- | --- | --- |
| 关闭（`off`） | 不启动 | 不启动 |
| 登录后启动（`login`） | 不启动 | 桌面程序在后台启动，恢复已保存的网络模式并显示托盘 |
| 开机即启动（`boot`） | CLI 后台启动，恢复已保存的网络模式 | 桌面程序在后台启动，接上已运行的后台并显示托盘，不重启内核 |

两种启动都不主动打开窗口，点击托盘或手动打开程序才显示。托盘在登录阶段最多等待 120 秒，最终失败才打开窗口提示。登录启动项都带 `--background`：Linux 使用用户 `.desktop`，Windows 使用当前用户登录任务，macOS 使用 LaunchAgent。

“开机即启动”同时写入登录启动项和 systemd 用户服务 `clash-of-rust-cli.service`，并为当前用户启用 linger，让服务在登录前运行。systemd 默认允许用户为自己启用，不需要管理员；已保存 TUN 模式但尚未授权时会先请求授权，因为登录前无法弹出认证。任一步失败都恢复原设置。改回其他选项时移除服务，只撤销由本程序启用的 linger；正在运行的后台保持到退出登录。从托盘退出会停止后台和代理，下次开机仍按设置启动；远程桌面断开不影响后台。在桌面中更新应用后由桌面程序接管代理，下次开机恢复由后台运行。登录前没有桌面环境信息，系统代理按设置时或最近一次打开桌面程序时的桌面写入；没有桌面的机器使用 TUN。

`service install` 只配置 CLI 后台的登录自启：Linux 使用同一个 systemd 用户服务但不启用 linger，macOS 使用 LaunchAgent，Windows 使用当前用户登录任务（无窗口入口启动 `cor`，系统受限时沿用原有注册表回退）。当前会话用 `cor start`；`service remove` 只取消自启，停止当前后台用 `cor stop`。已有这项服务的 Linux 用户在「自启动」中看到“登录后启动”，已自行启用 linger 的看到“开机即启动”。配置时记录可执行文件和数据目录，移动程序后应重新设置。卸载或更换安装目录前先执行 `cor autostart off`，对自定义 `--data-dir` 先执行 `cor stop` 和 `cor service remove --yes`；Windows 安装包也会清理默认目录的后台与当前安装的 CLI 自启项。

`cor update install` 支持 Windows 安装程序、macOS `.app`、Linux DEB 和官方 Arch x86_64 发布包。便携目录可下载后手动安装。更新前退出其他长时间运行的 CLI 查询进程，避免 Windows 可执行文件被占用。Windows/macOS 的系统授权可能需要图形会话；无人值守环境可使用 `update download`。

Fedora 和 openSUSE 的 RPM，以及使用旧 `pacman` 标记的 Arch 安装，仍交由对应的[包管理器](../workflows/versions.md#版本与更新通道)更新。此时 `cor update check` 的 JSON 用 `package_manager` 指出更新方式，`package` 为 `null`。

启用预发布通道后，若 GitHub 的预发布检查未完成，`cor update check` 会提示检查未完成，本轮暂不提供安装目标。JSON 此时附带 `preview_check_incomplete: true` 和本地化 `warning`。

新版 Windows 客户端更新支持交接闸门的安装包时，等待 UAC 不占用后台状态锁；授权后还会核对任务与窗口身份，再提交停机。旧安装包仍采用兼容交接，不能保证授权等待期间的状态查询立即返回，范围见[Windows 更新交接](../agent-failures/downloads.md)。

### Linux 纯命令行安装

没有桌面窗口时，`cor update install` 在当前终端通过 `sudo` 授权。DEB 由 `dpkg` 安装，官方 Arch 包由 `pacman -U` 安装。完成授权并复核后台、设置和数据目录仍匹配本次请求后，才停止后台并安装。授权失败、取消或安装交接已过期时保留原后台。root 直接安装。普通账户缺少权限时，用原账户通过 `cor update download --output FILE` 下载，再交管理员安装。将 `FILE` 换为带 `.deb` 或 `.pkg.tar.zst` 后缀的目标文件名。

终端会等待包管理器完成并报告实际结果，包管理器错误的有界尾部也写入安装记录，供诊断导出。安装成功后默认以原账户、原数据目录和资源路径启动后台与内核。已保存的代理方式保持不变，TUN 仍需正常授权。`cor update install --no-start` 保留原内核开关状态，原来运行的仍恢复、原来关闭的保持关闭。安装失败只恢复更新前状态。若已安装但启动失败，分别报告安装和启动结果。

需要启动内核且存在完全匹配的 systemd 用户服务时，更新后通过该服务启动。已启用、程序与数据目录完全匹配的同名服务，也可重新接管此前手动启动的后台；不会仅凭服务名启动其他配置或其他账户。恢复前后核对 unit 内容、启用状态、覆盖配置和后台 PID；服务被修改、禁用或移除时明确报错，不重建服务、不重复启动后台。重新安装后 TUN 授权仍在原终端完成。若按 `--no-start` 或安装失败恢复原来的关闭状态，只恢复不启动内核的后台，不通过默认启动内核的服务恢复。旧安装交接记录没有自动启动字段时保持原语义。

旧版更新器成功后只停止后台，随后手动 `cor start` 可能让后台运行于服务之外，并不说明 unit 已被删除。当前可用 `service status` 同时核对启用、运行与后台归属；Linux 的 `systemctl --user status clash-of-rust-cli.service` 可作为独立对照。使用新实现的更新器前开始的安装，不会追溯获得自动恢复能力。

成功结果中的 `error=false` 不触发故障反馈提示；实际失败仍附诊断命令。

`--yes` 只跳过应用确认，不跳过系统授权。没有交互终端时只尝试已有的 sudo 凭据／免密权限，失败即退出，不等待密码；交互终端可输入密码。安装输出写入 stderr，JSON 结果保留在 stdout。同一数据目录不允许并发终端安装。

授权和包管理器的取消、普通错误有恢复路径；强制杀死安装助手、断电、磁盘损坏及无法启动的半安装状态不能保证自动恢复。保留包管理器现场并查询 `cor update status`、`cor status`，不要把“助手已启动”当作安装成功。

更新相关变更在 CI 中按需执行[终端更新安装回归](../workflows/install-validation.md#平台范围)，覆盖无桌面授权拒绝、dpkg 失败恢复及真实候选包重装；交互密码输入仍需实际终端确认。

### 安装结果与更新设置

`cor config set update_check_interval_minutes 0` 关闭自动检查，`cor config set update_check_interval_minutes 60` 恢复默认；允许 0–10080 分钟，与 GUI“计划任务”保存同一设置。具体启动、调度及暂停语义见[自动检查更新](../workflows/versions.md#自动检查更新)。手动 `cor update check` 不受该间隔限制；纯 CLI 后台不额外启动自动检查任务。

图形及其他平台的 `update install` 返回“安装助手已启动”只说明已交接，不等于安装完成。使用同一账户及原有 `--data-dir` 参数执行 `cor update status` 查看结果；状态保存在数据目录 `update-install.json`，临时安装目录清理后仍可查询。Linux 终端安装也保存同一记录。安装失败会给出原因，准备或安装中不冒充成功。诊断报告的 `update_installation` 同步保留该结果。

`service status` 只读查询，不创建数据目录或启用服务。Linux 分别显示配置是否存在、登录自启、服务运行状态、MainPID、当前后台 PID，以及后台是否由该服务管理；“已安装/已启用”不代表正在运行，独立启动的后台也不等于服务失效。macOS 查询 launchd；Windows 保留登录任务开关与后台身份，未观测到服务状态时返回 `null`，不推断正在运行。配置不可读、用户总线不可达、查询超时或输出缺失时，只将受影响的状态标为“未确认”，分别保留 `config_error`、`service_error`、`backend_error` 和诊断入口，其余观测继续显示。JSON 保留 `installed`、`matches_current`、`path`（适用平台），增加 `enabled`、`active`、`main_pid`、`owner_pid` 和 `ownership`；查询不会执行 reload/enable/start。

使用 `cor config set update_prereleases true` 将预发布版纳入检查，默认 `false`。关闭时所有用户都以线上最新正式版为目标，即使本地为 `0.999.0` 等更高版本，也可检查、下载并确认返回正式版；版本相同时不重复提示。开启后才纳入预发布版，且只提供比本地更高的版本。GUI 与 CLI 共用此设置，细则见[更新通道](../workflows/versions.md#版本与更新通道)。

`update install` 先检查并显示实际目标版本，再确认安装；只有本次目标是预发布版时才附风险提示，开启预发布通道后安装正式版不会显示该警告。后台在下载前核对已确认的版本及预发布标记；候选改变时停止并要求重新确认，不静默换包。旧后台不支持此交接时会拒绝安装，先退出旧后台后重试。

设置保存在当前实例的数据目录 `settings.json`。`--data-dir`、`CLASH_OF_RUST_DATA_DIR`、普通用户默认目录和 root 自有目录是不同实例，不能假设它们共享更新通道或其他设置。桌面自动更新重启时会显式继承原数据目录；若更新后仍看到旧设置，先核对 `cor diagnose --offline --output cor-diagnose.json` 中的 `data_directory`，再比较同一目录的 `settings.json`。

检查更新遇到网络错误或附件暂未完整时，会重新获取发布信息，最多尝试 4 次，总等待不超过约 75 秒；仍缺少当前平台安装包或校验文件时会明确报错。

更新下载显示速度、已下载大小及匹配本次连接的实际节点链，回退直连会明确标注；控制接口无法确认出站时显示未确认，不用首页所选节点代替实际线路。`update download` 的进度写入 stderr，`--quiet` 可关闭。

```sh
cor completion bash > ~/.cor-completion.bash
# 生成 Bash 命令补全脚本并保存到当前用户目录。

source ~/.cor-completion.bash
# 在当前 Bash 终端启用补全；后续可加入 ~/.bashrc。

cor config set theme_mode <Tab>
# 补全 设置键；选定键后继续补全 system/light/dark 等已知值。

cor --json config get dns_override
# 以 JSON 读取 DNS 覆盖开关，便于脚本处理。

cor --jsonl connection list --watch --sort download-rate
# 持续按下载速度从高到低输出连接采样，每行一份 JSON。

cor ip-check --category AI -o ai-report.json
# 检测 AI 分类，完成后将完整报告保存到 ai-report.json。

cor claude audit --offline -o claude-projects.json
# 离线检查终端和已记录项目的 Claude 配置，保存报告，不启动内核或访问检测网站。
```
