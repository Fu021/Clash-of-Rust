# 运行、代理与日志

[CLI 入口](../cli.md)。下表命令省略 `cor` 前缀，通用参数和退出码见入口文档。

## 运行与代理

**日常使用请用 `cor start` 在后台运行。** `cor run` 仅用于前台调试，依赖当前终端；关闭终端或断开 SSH 会结束前台运行，不应用它代替后台启动。

| 命令 | 作用 |
| --- | --- |
| `start` | **推荐：后台启动内核，关闭终端后继续运行** |
| `stop` / `restart [--network-only]` | 停止、重启当前内核；可选择仅刷新网络 |
| `run [--no-core]` | **仅用于前台调试，关闭终端即停止；日常请用 `start`**。默认启动内核，`--no-core` 仅运行控制服务 |
| `status [--watch --interval 1]` | 当前版本、订阅、参考线路、模式、连接数及总速率 |
| `version` | CLI 版本、操作系统和 CPU 架构 |
| `mode [rule\|global\|direct]` | 查询或切换内核运行模式；切换后断开已有连接 |
| `proxy [system\|tun\|off] [--keep-ports]` | 查询或切换代理方式；`off --keep-ports` 仅停止接管系统，保留本地端口选路 |
| `env [--shell bash\|zsh\|fish\|powershell\|cmd] [--unset]` | 输出代理环境变量语句，不修改父终端 |

`proxy` 与 `status` 的代理方式来自后台实时快照，与桌面窗口一致；保存的启动偏好不代表当前系统代理/TUN 已经生效。默认状态合并内核、控制方、版本和代理/运行模式，以一行显示双向速率与连接数。单纯查询不启动后台或改写代理偏好；后台状态读取最多等待 5 秒，失败时明确显示状态读取失败。

桌面首页、通知、托盘、终端界面与 `cor proxy off` 行为一致：默认让本地端口和[局域网共享](../network-paths.md#局域网共享)一并改为直连，并断开已有的节点连接，域名[按系统设置解析](../network-paths.md#关闭代理后的本地端口)；重新开启系统代理或 TUN 后恢复原来的运行模式。若同时开启了 `lan_sharing` 与 `lan_proxy_when_off`（关闭本机代理时保持共享），或显式运行 `cor proxy off --keep-ports`，则只停止接管系统，本地端口和局域网共享仍按当前运行模式选路（可配合 `cor env` 使用）。`cor start` 沿用上次的选择，`cor status` 与 `cor proxy` 会区分“本地端口直连”、“仅端口代理（局域网共享）”与“仅本地代理端口”。

换节点后，经过该策略组、仍走旧节点的连接会断开并从新节点重连，其他连接不受影响。桌面、托盘、终端和 Android 相同。

`status` 显示完整策略链，例如 `PROXY → AUTO → 节点`；全局模式从 `GLOBAL` 开始。规则模式标为“规则参考线路”，表示默认规则的当前选择，实际连接仍可能匹配其他规则，使用 `cor connection list` 查看逐连接的命中规则和线路。保护开启时显示固定保护节点；旧后台没有链路字段时仍显示末端节点。普通状态查询不会因为只读路由采样缺失而附加整段故障提示，真实后台错误仍保留诊断入口。

`cor node test --all` 或 `--group` 的本次结果全部失败时，后台用两个目标复测全部叶子节点，确认全部不可达后记录警告并保留代理模式；定时测速沿用同一入口。TUN 和系统代理下的更新均先代理、失败后独立 DIRECT，不要求关闭接管、切换订阅或全局模式。`cor proxy off` 只作为用户主动停止当前实例接管的可选操作，不是更新前提。Claude 保护、复测失败/超时或配置改变的边界见[联网恢复](../agent-failures/network-recovery.md#全部节点不可达时的更新与警告)。文本输出提供 `cor status`、可选停止接管及诊断命令，不把关闭警告当成恢复成功。JSON 输出保持原有测速格式。

Linux 的 GUI 与 CLI 共用只读 TUN 观察器：查询当前网络命名空间中两个示例目标的 IPv4/IPv6 路由，并在 250 毫秒预算内读取同一命名空间的 TUN 持有进程。默认只核对当前有效用户的进程；普通用户不能读取其他用户的 `/proc/<pid>/fd`，因此不会把权限不足伪装成“没有持有者”。需要跨用户核对时，Linux root 可显式运行 `sudo cor status --all-users`（`proxy` 只读查询、`stop` 和 `diagnose` 也支持），结果中的 `holder_scope`/`tun_holders.scope` 标明 `all_users`；文本输出会单独显示 TUN 持有进程摘要，即使当前实例本身也处于 TUN 模式。该标志只扩大只读观察，不会控制或关闭其他用户的内核。启用 TUN 后在短时间内重试采样；若 IPv4 样本仍经过物理接口，或内核启用 IPv6 时 IPv6 样本仍绕过 TUN，就报告覆盖失败并回退代理模式，不把“控制接口显示 tun=true”当成全机接管成功。本程序未启用 TUN、实际样本却经过 TUN 时显示外部接管提醒，附接口、能读取的 UID/PID、跨用户检查入口与诊断命令。本程序状态读取失败时只报告观察到 TUN，不推断外部归属。`stop` 不再笼统宣称全机网络恢复，停止后仍有外部 TUN 时同样提醒。

桌面窗口可见时每 30 秒观察一次，代理状态变化后重新观察；不在 UI 线程或引擎锁内扫描，不启动后台，也不自动关闭其他实例。提醒在各页保持可见，提供“导出诊断”和“新建 Issue”，观察到外部 TUN 消失后移除。正常状态不常驻说明。该机制目前仅覆盖 Linux；macOS、Windows 不根据缺失的 Linux 样本显示警告。

完整路由、不可采样原因及持有进程证据保留在 `--json` / `--jsonl` 和诊断报告中。`diagnose` 额外从当前数据目录的运行配置提取 `auto-route`、`strict-route`、`route-address`、`dns-hijack`、DNS 模式与 Fake-IP 段，便于核对订阅是否限制了接管范围；不输出 DNS 服务器列表、订阅凭据或控制密钥。样本不代表全部流量或实际连通性，持有进程不代表最初开启者；权限、进程退出及扫描预算可能导致部分结果。无权限读取时不猜测归属，由有权限的用户按下节导出报告。

`cor restart --network-only` 只对已运行的当前用户内核请求网络刷新：重新应用当前运行配置、刷新出站及 DNS 并关闭该内核的旧连接，不重新启动内核。操作会要求确认；脚本可显式加 `--yes`。其他用户和程序的连接，包括 SSH，可能受到影响。刷新完成只表示控制器已接受操作，并不证明目标服务恢复；中途失败时部分步骤可能已经生效，先用 `cor diagnose` 和 `cor status` 检查。

```sh
eval "$(cor env --shell bash)"
# 未使用 TUN 时，为当前 Bash 终端设置 HTTP/SOCKS 代理环境变量。

eval "$(cor env --shell bash --unset)"
# 删除上一步设置的代理环境变量。

cor status --watch --jsonl
# 持续输出 JSONL 状态，适合脚本采集；按 Ctrl+C 结束查询。

cor start --data-dir /path/to/server-data
# 使用独立数据目录启动后台，替换为自己的目录。

cor proxy tun --data-dir /path/to/server-data
# 为同一数据目录的后台开启 TUN；建议纯 CLI 的服务器使用此模式。
```

Linux 普通用户通过 DEB 的固定助手开启 TUN，首次在前台使用 polkit 完成管理员认证，交互终端注册原用户 `pkttyagent` 后调用 `pkexec`，SSH/非活动会话也可请求认证。授权后由原用户后台重启内核继承网络权限；重启前先完成所需授权。`sudo cor` 先授权固定助手再回到调用者；直接 root 自有实例无需 pkexec。具体命令、目录和宿主限制见[用户与授权](linux-users.md)。

Windows 使用安装包的网络服务，macOS 使用现有网络助手；首次安装或助手升级可能触发 UAC/系统授权。无人值守前应先在交互会话完成首次授权。系统代理作用于当前用户的桌面会话；建议 Server 等纯 CLI 环境使用已授权 TUN，无法使用 TUN 时再通过 `env` 配置需要代理的程序。

Linux 服务器可直接安装现有 DEB 并在 SSH 中使用 `cor`，无需启动桌面窗口或显示服务器。安装包仍含桌面组件及其依赖；只运行 `cor` 不会启动这些组件。日常使用 `cor start` 在后台运行，关闭 SSH 终端后仍可使用；仅需前台调试时才用 `cor run`。当前用户的登录自启见[后台自启](maintenance.md#维护与后台自启)。

## 连接与日志

`connection list/show` 不启动后台或内核。未运行时，单次列表返回空分页及 `offline=true`；按 ID 查看、持续观察或关闭连接会明确提示没有活动内核。持续查询中内核退出时停止并报错，不自动重启。查看详情仅在已有运行内核时补充目标解析。

| 命令 | 作用 |
| --- | --- |
| `connection list [--watch --interval 1]` | 连接域名、线路、流量、双向速度 |
| `connection show ID` | 完整字段。目标 IP 缺失时按需通过[内核 DNS](../claude-protection.md#dns-与-tailscale)补查 |
| `connection close ID` | 关闭一条连接 |
| `connection close --all --yes` | 关闭全部连接 |
| `logs [--follow --level warning --filter TEXT --limit 100]` | 不做终端宽度截断，按等级/文本过滤，可实时跟随 |

连接名称优先采用嗅探域名，JSON 的 `host` 与 `sniff_host` 分别保留原始域名和真实嗅探结果；未提供嗅探时 `sniff_host` 为空，不使用原始域名回填。`connection list --filter TEXT` 与 GUI、TUI、Android 共用域名、IP、规则、规则内容和代理链匹配，多词同时匹配；CLI 另保留按连接 ID 筛选。
| `logs clear --yes` | 清空有界缓冲区 |
| `logs export -o FILE` | 导出当前最多 500 条缓冲日志，控制接口密钥会替换 |

连接排序：`--sort name|rule|chain|upload|download|upload-rate|download-rate|start|none`，文本默认升序，流量/速度/时间默认降序，`--reverse` 反转。速度由两次真实计数采样计算，首次查询会等待一个采样周期；新建、计数重置或开始时间变化的连接速度显示“尚未采样”（JSON 为 null）。

日志 `--level` 为精确等级筛选：debug/info/warning/error/silent，不代表该级别及以上。`logs` 默认显示最近 100 条，`logs --limit 500` 和 `logs export -o FILE` 可取得当前缓冲的全部记录；缓冲最多 500 条、单条最多 1000 字符，不是磁盘历史日志库，已淘汰或截断的内容无法补回。`logs --follow` 通过短期租约保持内核日志采集，退出后自动释放；可将 `--jsonl logs --follow --limit 500` 的输出重定向到权限受限的文件，保存后续取得的日志，长时间采集须自行限制时长或文件大小。

通过 `cor start` 启动的 CLI 后台将自身 stderr 写入数据目录中的 `daemon.log`，Linux root 默认路径为 `/root/.local/share/clashofrust/daemon.log`；自定义 XDG、`CLASH_OF_RUST_DATA_DIR` 或 `--data-dir` 时以实际目录为准。该文件不保存完整内核日志，后台创建时超过 2 MiB 的旧文件会被移除，不提供历史轮转归档。`cor run` 前台输出和自行配置的 systemd 日志还取决于启动方式，不应把这些文件当作完整流量历史。

## 故障反馈与诊断报告

后台可达而内核已停时，`cor diagnose --output cor-diagnose.json` 仍读取后台日志、测速摘要和[任务历史](../diagnostics.md#日志采集和任务历史)，跳过依赖内核的探测。后台也不可达时用 `--offline` 读取本地记录。

测速阶段、结构化错误码与 Android 网络摘要见[内部诊断说明](../diagnostics.md)。错误码只随报告提供给维护者，日常输出不展示代码表；控制请求失败不会再被计为节点超时。

CLI 顶层操作/参数错误、结构化结果中的部分失败，以及读到的 error 级日志会提示导出报告；同一进程只提示一次，提示写入 stderr，不混入 JSON 结果。Ctrl+C 取消和管道关闭不要求提交故障报告。

桌面报错通知、对话框校验错误及外部 TUN 提醒提供“导出诊断”和“新建 Issue”；报错保持到手动关闭，正常成功通知仍自动收起。日志页始终保留诊断入口，供没有明确报错的异常行为使用。桌面先采集现场，再弹出系统保存窗口，默认文件名为 `cor-diagnose-<时间>.json`。保存后显示实际路径。后台未就绪或日志读取失败时仍保存其余现场并记录缺项。报告保留当前错误、最近 20 条界面报错和检测结果，不自动执行网络探测或修复。Android 的通知及日志页同样可导出诊断，使用系统文件选择器保存 `cor-diagnose.json`，另含系统版本、机型、VPN/内核状态及最近 20 条报错。iOS 只有共用界面原型，尚无可用的原生导出宿主。

Windows、macOS 和 Linux 每次导出诊断、普通日志或地区检测报告都可选择文件名和位置。桌面“新建 Issue”在诊断保存成功后打开反馈表。取消时不写文件、不打开网页，原错误保留。Linux 需要可用的桌面文件选择门户。命令行和 TUI 提示中的 `--output` 接受自选文件路径。

```sh
cor diagnose --output cor-diagnose.json
# 网络可检测时保存系统/代理检测、可读取的内核缓冲与本地现场。

cor diagnose --offline --output cor-diagnose.json
# 后台无法启动或需先保留 Geo 故障现场时，不连接后台、不发网络探测。
```

使用发生故障的用户身份，并沿用原来的 `--user`、`--data-dir`、`--resources`；`sudo cor` 的用户选择见[用户与授权](linux-users.md)。报告保存到应用数据目录之外，父目录须已存在。离线采集不会创建应用数据目录、初始化设置、启动后台、恢复 Geo 事务或改变网络；仅报告文件会写入。

报告包含版本、时间、程序与数据/资源路径、路由/TUN 持有进程、`daemon.log` 末尾最多 64 KiB、Geo 清单/事务、备份与恢复目录中的清单及文件名、大小、时间和采集失败原因。桌面和 CLI 的在线及离线报告都读取[内核最近启动及失败记录，并在 macOS 尝试采集当前用户的网络助手日志](../diagnostics.md#内核启动与-macos-网络助手)。在线导出另尝试读取内核缓冲最多 64 KiB；单项网络探测 15 秒、后台连接与日志查询各 5 秒超时，失败不丢弃其他已完成项目。目录清单和 JSON 分别有数量/大小上限，截断会明确标注；不读取大型 Geo 文件正文或替代完整校验。

日志替换可从本地设置、控制端点和订阅索引读取的凭据，并移除 URL 的认证、路径、查询及片段；这些原始配置不会输出。必要的凭据记录无法读取时不附后台日志。自动脱敏不能覆盖所有第三方内容，分享前检查域名、IP、路径和日志正文。反馈时提供脱敏后的错误、具体操作与发生时间，可附上检查过的报告。报告保存在本地，用户选择附件后由 GitHub 上传。

GUI 与 CLI 共用现场采集、大小上限与脱敏规则。GUI 的错误上下文和缓冲日志在凭据记录无法读取时也暂不附带，报告明确写出原因；报错详情不会因为导出成功而被替换成“故障已恢复”。GUI 的[“新建 Issue”按钮](../../crates/client-ui/README.md#通知与故障反馈)可打开[问题反馈表](https://github.com/Fu021/Clash-of-Rust/issues/new?template=bug-report.yml)，预填版本、系统、架构、内核状态和采集时间。填写复现步骤后，可在「诊断报告」栏附上检查过的 JSON。导出本身失败时仍可填写问题反馈，并注明失败原因。可重新选择可写位置。桌面保存窗口不可用时可使用上面的 CLI 命令。界面不再重复提供复制诊断或命令的按钮。程序启动失败、窗口无法打开或进程崩溃时可使用 CLI 离线报告；Android 已丢失的进程内缓冲无法补回。
