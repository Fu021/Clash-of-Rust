# 更新、测速与跨用户 TUN 链路

[文档索引](README.md) · [内部诊断字段](diagnostics.md) · [下载回退与安装恢复](agent-failures/downloads.md)

## 各平台入口

| 操作 | Windows / macOS / Linux | Android |
| --- | --- | --- |
| 软件更新检查 | [运行时发现](../crates/client-runtime/src/update/discovery.rs)查询 GitHub API；正式版还可核对网页重定向 | [共享核心](../crates/client-core/src/update.rs)查询 GitHub API，不读取桌面代理设置 |
| 安装包下载 | [桌面下载器](../crates/client-runtime/src/update/mod.rs)，SHA256/长度校验后交平台安装器 | 共享核心下载器，校验后交系统安装页面 |
| Geo 更新 | [运行时入口](../crates/client-runtime/src/engine/assets.rs)读取桌面备用代理，调用共享核心 | 调用同一 [Geo 下载器](../crates/client-core/src/geodata/mod.rs) |
| 节点测速 | 本机 [控制 API](../crates/client-core/src/controller/mod.rs)让 mihomo 经指定节点探测 | 同一控制 API；内核出站另经 [Android socket 保护器](../apps/android/core/mobile.go) |

软件与 Geo 下载都使用[相同 HTTP/TLS 构建器及显式路线](../crates/client-core/src/subscription/routes.rs)、随包公共根证书、256 KiB 缓冲写盘和共享低速看门狗。未发现 Windows 专属限速；桌面安装包连接超时为 10 秒，Android 软件更新为 5 秒，Geo 各端为 10 秒。更新检查的请求预算和回退发现方式也不同，但 Windows/macOS/Linux 的安装包传输参数一致，不能用 Android 的超时差别解释桌面速度差异。

路线依次为内核代理、不同的系统代理、独立内核 DIRECT、系统网络，相同代理去重。桌面备用代理分别读取 Windows 当前用户 Internet Settings、macOS SystemConfiguration、Linux GNOME/KDE；不把环境代理隐式叠加进已经选择的路线。受管 mixed 入口都是本机 HTTP 代理，HTTPS 经 CONNECT；DIRECT 入口使用 `socks5h` 传递原域名，由内核解析并直连。没有应用层代理不代表绕过系统 TUN。

Geo 原先没有读取桌面备用系统代理，元数据及每个文件也各自创建客户端；现已补齐备用路线并复用同批连接池。缓冲写盘减少小网络块触发的磁盘任务。相关源码回归和桌面基础代理/TUN 已通过，证据见[最近复盘](agent-failures/reviews.md)；没有真实跨平台同时间下载对照，不能据此宣称已解决 Windows 慢速。

Android VPN 由系统建立接口和应用范围，内核新 socket 通过 `protect(fd)` 绕过自身 VPN。普通 Rust 请求与内核出站不是同一个 socket；仅应用分流、系统 DNS 和 VPN 状态也可能改变前者的系统网络路线。保护器失败计数保留在[诊断](diagnostics.md#android-现场)，不以 VPN 图标或内核运行为成功依据。

## 应用升级后的 Geo 数据

桌面后台和 Android 内核下次冷启动时，比较随安装包提供的 Geo 数据和本机数据。设置里的“数据版本”显示上游标签和发布时间。比较以清单中的上游发布时间为准，只有随包数据的发布时间严格较晚且四个数据库的大小和 SHA256 均通过校验时，才连同清单作为一组切换。时间相同、缺失或无法解析时保留通过校验的本机数据。

启动先恢复中断事务。随包数据损坏或切换失败时保留可验证的本机数据；本机数据缺失或损坏时，用通过校验的随包数据修复。Claude 保护开启或 Android 保护恢复尚未完成时，冷启动保留有效的本机数据，只修复不可用的数据。“本机上次更新”仍记录成功完成的手动 Geo 更新。

## 测速与下载为何不能直接比较

单节点测速通常访问 `https://www.gstatic.com/generate_204`，自动策略组可能采用订阅自定义目标；测速请求的控制客户端超时 10 秒、传给内核的探测超时 5 秒，各类测速共用 10 个并发名额。内核（[`URLTest`](https://github.com/MetaCubeX/mihomo/blob/v1.19.35/adapter/adapter.go)）经节点向测速目标发 HEAD；默认 `unified-delay` 取同一连接上第二次请求的耗时，即“本机 → 节点出口 → 测速目标最近机房 → 原路返回”的一个往返，第二次请求失败时内核静默改用含握手的首次耗时（尤其在使用 `http://` 测速地址且被链路劫持时更易触发）。客户端默认每项探测向内核发 1 次请求，遇到偶发内核超时（HTTP 504）时静默重试 1 次（批量测速延后到本轮末尾，不占用正常节点的主队列），全部节点失联的双目标复测不再额外重试超时。这个值不是本机到节点的网络延迟：服务器探针测的是监控点到节点的 ping 或 TCP 时延，不含节点到测速目标一段；中转节点的出口在落地机，落地机到测速目标更近时可能比单测入口节点更低。`unified-delay` 的复用连接测量与新连接、安装包下载速率也是不同指标。控制请求不读取系统代理，测试由内核指定的节点执行，不能拿下载器的 DIRECT 回退解释一次节点延迟。

手动测速一个含有普通节点和子策略组的组时，普通节点与子组的探测可以并行，普通节点的超时及重试不会挡住无依赖的子组回显。依赖自动组当前选中节点的探测，须等待自动组选优。自动组、普通节点及其重试共用同一个并发上限。

同一节点名称不足以证明实际出站一致。软件更新进度只有匹配到自身 TCP 地址、源端口和目标对应的控制器记录后才显示出站；匹配失败保持未知，不使用当前选中节点代替。下载以 20 秒窗口检查速度，排除写盘、哈希及进度回调等响应块处理时间：低于 32 KiB/s，或曾在 5 秒样本中达到至少 256 KiB/s、此后降至 128 KiB/s 以下且不足峰值四分之一时，先在同一路线重连一次，再尝试后续路线。最后一路重连后允许慢网继续；一次慢速尝试与后续成功可能用了不同路线。

安装包、Geo 与订阅下载遇到持续低速、超时、连接重置或响应体中断时，每条路线最多重建一次连接，再沿上述顺序回退；Geo 重连使用新连接池，新连接交给自动策略组重新选择实际节点，不把下载绑定到最初选择的节点。安装包与 Geo 等待响应头最多 30 秒，订阅保留更短的单次请求期限。重试从头下载，丢弃本次部分文件；完整请求拒绝 HTTP 206 部分响应，安装包和 Geo 重新校验长度与 SHA256。摘要错误、磁盘权限或无效元数据不在同一路线重试。所有路线均失败时结束并保留错误，取消仍可立即终止；这些边界不能证明公网自动节点切换必然恢复。

APT 等外部程序的流量由 mihomo 转发，不经过上述下载器。连接页可以关闭选中的单条连接；若外部程序支持重试，它会自行决定是否重新建立连接。普通 TCP 流量可能是上传或长时间空闲的会话，不能仅凭低速判断其是否卡住，也不能保证断开后应用会自动重试。

TLS 握手提前关闭的 `UnexpectedEof` 也属于上述有界重连。[当前 hyper-rustls 连接器](https://github.com/rustls/hyper-rustls/blob/v/0.27.10/src/connector.rs)会再包一层 `io::ErrorKind::Other`，因此分类同时检查具体 I/O 错误内部的包装，不能只遍历通用错误来源或按错误文字匹配。证书校验、权限及数据完整性错误不会因此变为同路线重试；这修复恢复路径遗漏，不解释首次 TLS 断开的原因。

比较需固定版本、内核、目标文件与节点，记录代理模式、下载路线/实际出站、DNS 地址族、重定向目标、首字节、总耗时和落盘耗时，再分别比较 mixed HTTP、SOCKS 与系统网络；不关闭证书校验。GitHub CDN、运营商、IPv6、MTU、安全软件及已建立连接仍是候选，未经同时间证据不归因为某个操作系统。

现有[桌面 CI 回环测速](workflows/ci.md#桌面代理回环测速)可区分 HTTP、CONNECT/TLS、SOCKS 和落盘代价，并对复用客户端的连续下载重复十轮；结果限于 runner 本机，不经过用户节点或公网 CDN，不能代替 Windows/macOS 实机复现。共享源码回归另注入 TLS 握手 EOF、等待响应头超时、持续零碎低速数据及 Geo 响应体截断，核对错误原因保留、低速期限不被零碎数据重置、有界重连、旧文件与暂存清理；可控故障验证不等于已经复现用户的首次触发条件。

## 局域网共享

「设置 → 网络 → 局域网共享」的管理页供同一 Wi-Fi、有线网络或本机热点中的其他设备使用代理，默认关闭。对方需要在 Wi-Fi 或应用的代理设置中手动填写界面显示的地址、端口、用户名和密码，HTTP 与 SOCKS5 均可。

- 共享使用独立的 `cor-lan` 监听器，默认端口 7898，与混合端口冲突时自动后移。混合端口仍只监听 `127.0.0.1`，不使用 mihomo 的 `allow-lan`：后者会同时开放 SOCKS UDP，该入口既不校验密码，也不检查来源地址。
- 只监听 IPv4 TCP，不提供 SOCKS UDP。QUIC、游戏和语音等 UDP 流量不会经过共享代理。
- 首次开启时生成 12 位随机密码，用户可以修改或关闭。关闭前需在风险提示中等待 3 秒再确认，命令行须确认或传入 `--yes`。关闭后只接受回环、`10/8`、`172.16/12`、`192.168/16` 和 `169.254/16` 来源，同一网络中的任何人都能使用此代理，还可能经代理访问本机仅监听回环的服务。
- 订阅和全局覆写不能开启共享，也不能放宽来源限制。Claude 保护期间暂停共享，关闭保护后恢复。
- 保存时检查新端口是否被占用。之后才被其他程序占用时，内核只在日志中报告监听失败，本机代理不受影响。
- 界面只列出私有 IPv4 地址，跳过 VPN、容器、虚拟机和蜂窝网卡。客户端不修改系统防火墙，对方无法连接时需自行放行共享端口。
- Android 须保持 VPN 连接。应用分流只适用于本机应用，其他设备的连接按规则选路。

## 路由排除与直连

[全局覆写](subscriptions.md#全局-yaml-覆写)的 `tun.route-exclude-address` 按目标 IP 排除 TUN 自动路由。Windows、macOS 和 Linux 交给 mihomo，Android 由 VpnService 设置剩余路由。客户端不会默认排除任何 Tailscale 地址或 UDP 端口。

规则页的 `GEOIP,Private,DIRECT,no-resolve` 只对已进入内核并命中地址库的流量选择直连。排查 Tailscale 时先看连接的实际目标和最终代理链。访问虚拟地址时，目标可能落在 [Private 地址表](https://raw.githubusercontent.com/MetaCubeX/meta-rules-dat/meta/geo/geoip/private.list)包含的 `100.64.0.0/10` 内。建立隧道的[外层 UDP](https://tailscale.com/docs/reference/faq/firewall-ports) 可能发往公网对端或 STUN 服务器，排除虚拟网段不会匹配这些目标。

## 跨用户路由检查

TUN 不按启动账户自动隔离。同一网络命名空间中，是否接管某 UID 取决于路由、UID/mark/接口等条件；[mihomo UID 限制](https://wiki.metacubex.one/config/inbound/tun/#include-uid)可改变范围。另一用户的 TUN 开着，既不能证明本用户已被接管，也不能证明本用户一定绕过。

[主机观察器](../crates/client-runtime/src/platform/host_network.rs)同时保留普通 IPv4/IPv6 查询和当前有效 UID 的 TCP/443 查询，后者用于普通覆盖检查。导出诊断另补 root 或 `SUDO_UID` 的对照及策略规则，不以另一用户身份发送请求。查询只读取路由，不修改 DNS、Tailscale、防火墙或任何用户的 TUN。

只用同 UID、TCP、443 的有效样本判断该样本；无法查询、元数据不匹配或权限不足保持未知，不借用 root 或普通样本冒充当前用户结论。旧报告没有 UID 样本时仍可读取普通路由。普通查询进 TUN、当前 UID 的 TCP 查询走物理网卡时记录 `tun_current_uid_route_bypass`，提示核对策略；不自动清除 UID 限制或重启外部实例。

启用 `auto-redirect` 时 TCP 可能经包过滤器标记/重定向，`ip route get` 看不到完整转发链；启动门禁保留原普通路由检查，不仅凭 UID TCP 样本回滚。`tun_configuration.auto_redirect` 用于辨别这类报告。任何路由样本都不等于真实 HTTPS 成功，不覆盖所有目标、源端口、带 mark/绑定网卡的 socket、旧连接或历史状态。长期 TLS 故障仍须结合同时段应用错误、DNS、控制响应与内核日志核对，见[网络恢复](agent-failures/network-recovery.md#长时间运行后的服务不可达)。
