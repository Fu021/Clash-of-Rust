# 桌面系统集成

[返回索引](README.md)。只读取与当前症状相关的章节；编号沿用历史复盘，便于引用。

## 系统代理状态与安全恢复

- **症状与根因：** 系统代理实际开启，GUI/托盘却显示关闭。整表精确比较把 macOS 非托管属性、网络服务增删，以及 Windows/GNOME/KDE 的绕过项变化当作失去代理所有权；退出时还可能直接丢弃恢复记录，留下本机代理。界面重建复用后台快照，本身不负责改写系统代理。`cor proxy` / `status` 曾直接输出持久偏好，实际代理变化后也可能与 GUI 不同。
- **修复：** 状态只比较托管路由字段，macOS 忽略新增或已删除服务，至少一个原服务仍存在才可判为持有。缺失/布尔/数值形式的关闭标志按同一语义比较；地址、端口或开关被改仍视为外部修改。macOS 只恢复仍匹配的服务，在偏好锁内读取最新字典并合并托管键，保留新服务、例外列表、PAC 地址等非托管属性；各桌面平台保留后来改动的绕过项，旧 GNOME journal 不接管 SOCKS。
- **助手升级：** macOS [助手协议与快照](macos-lifecycle.md)更新后，新操作要求新助手，避免 mihomo 文件未变时沿用旧 Rust 助手。旧协议只执行已有代理/DNS 清理，关闭 DNS 时省略新端口字段，兼容旧助手拒绝未知字段。修改助手行为须更新协议；清理不安装服务或弹授权，正常退出、所有者异常退出及启动恢复共用托管字段语义。
- **防回归与证据：** 纯逻辑回归覆盖辅助字段、服务增删、实际路由冲突及合并恢复；窗口重建投影回归覆盖后台实时状态与持久偏好不一致。GUI 与 CLI 从同一快照判定代理模式，原生集成验证实际关闭但持久偏好仍为系统代理时，两端一致显示关闭，随后可重新启用。现有 macOS 代理/TUN 集成场景实际修改例外列表，核对后台状态、关闭恢复及助手租约清理。物理网络切换、休眠及用户现场仍需实机核对；同提交 CI/打包结果记录在[最近复盘](reviews.md)与任务汇报。

## 静默自启动与托盘告警

桌面自启动通过 `--background` 请求隐藏窗口，手动前台启动保持显示。托盘异步初始化和重试。Linux 前台等待上限为 180 秒，后台为 240 秒，单次原生托盘创建限 15 秒。Fedora 45 ARM64 的 TCG 冷启动复验中，前台和后台分别用约 171 秒和 139 秒完成托盘注册。其他平台的前台预算为 5 秒，后台为 120 秒。Linux 在创建图标前查询会话 D-Bus 的 `IsStatusNotifierHostRegistered`。初始化失败后显示窗口与警告，后续内核启动成功仍保留该警告。托盘初始化期间关闭窗口会等待托盘，再次关闭可退出。

初始轮询已经收到的托盘错误曾被后续内核加载状态清掉；初始化时须单独保留托盘失败，清除临时内核占位状态不能连带清除真实宿主错误。该问题与“内核运行正常”可以同时存在，新增回归覆盖错误保留、成功通知不覆盖和关闭警告后诊断仍可读取。

窗口自动打开但没有警告时，先区分未收到后台参数、初始化中、原生对象已创建和明确失败；没有托盘及启动证据不能直接断言超时。用户可在“日志 → 诊断”导出，无需先制造错误。字段与隐私边界见[桌面启动诊断](../diagnostics.md#桌面启动与托盘)；真实登录、COSMIC Wayland 及面板是否显示图标仍需对应环境验收。

COSMIC 的托盘由会话 D-Bus 的 StatusNotifier 宿主提供，不能单凭 Wayland 认定不支持。上游分别报告过[宿主已注册但调用不响应](https://github.com/pop-os/cosmic-applets/issues/1317)和[自启动时应用未注册、单独重启后出现](https://github.com/pop-os/cosmic-applets/issues/1528)；后者的登录时序竞争尚属报告者推测，不能作为本应用现场的已证根因。当前 [tray-icon KSNI 后端](https://github.com/tauri-apps/tray-icon/blob/tray-icon-v0.26.0/src/platform_impl/ksni/mod.rs)默认假设 SNI 可用，因此保留本应用的宿主检查，并联合核对实际注册项和启动事件；对象创建、宿主声明就绪及面板最终显示是三个不同证据。

Linux 的应用内自启动入口带 `--background`，普通应用菜单入口保持前台启动。迁移接受旧版生成条目，以及字段与随包菜单模板一致、指向当前可执行文件且无额外参数的菜单入口。菜单注释及其译文共用该模板。保留已带参数、隐藏、禁用、自定义、指向其他程序和损坏的入口。安装时的可执行符号链接须解析到同一个文件。自启动项为符号链接时，原子替换链接为权限 `0600`、带后台参数的普通文件，保留菜单目标。迁移在下次登录生效，本次仍按前台方式启动。COSMIC 可创建此类链接。见 [COSMIC 添加自启动应用](https://github.com/pop-os/cosmic-settings/blob/master/cosmic-settings/src/pages/applications/startup_apps.rs)。

诊断分别保留自启动链接、解析状态、后台参数和当前进程实际收到的参数；链接不可读不等于没有自启动。窗口显示仍需联合显示请求来源、托盘重试和 D-Bus 注册判断，CLI 离线导出可带上已持久化的两次启动记录。

## 断网启动与联网恢复

离线启动后代理持续 `unreach`、TUN 下 tailnet 不可达而重启恢复时，按[桌面联网恢复](network-recovery.md)排查默认路由、内核出站与 DNS；不要直接归因于 Fake-IP。实现、验证与设备验收边界均在该主题维护。

## 7. Linux 代理、TUN、DNS 与通知

**跨用户 TUN 与 CLI 反馈：** 当前用户的代理开关不能代表整个网络命名空间的路由；无示例 IPv6 路由也不能写成网络不可用。`cor status` / `proxy` 的 Linux 默认采样只核对当前有效用户，通过同一命名空间内的 TUN 描述符核对 PID/UID，进程标识同时核对启动时间，权限或预算不足只报告部分结果。Linux root 显式使用 `--all-users` 才跨用户扫描；该标志只扩大只读观察，不控制其他用户 TUN。它证明当前可读取的持有方，不证明最初开启者，不会替其他用户关闭 TUN。后台失联仍保留路由输出并返回错误；故障统一提示[导出诊断报告](../cli/runtime.md#故障反馈与诊断报告)，离线采集不走数据初始化或 Geo 恢复入口。回归应覆盖其他用户持有、不同命名空间、奇异进程名、扫描上限、凭据记录损坏、日志链接、缺失目录及导出后现场不变；本次验证见最近复盘。

**用户目录与无显示环境：** `sudo cor` 应在解析用户配置前降权并复用原用户后台；直接 root 保留独立目录。跨用户总览只读索引，不启动后台。polkit 的 SSH/非活动会话仍需 `auth_admin`，只授权固定安装助手；不能让用户 YAML 在 root 后台运行。回归需覆盖两用户同名订阅、环境白名单与管理员凭据隔离、sudo/指定用户操作、stdin/原样参数、文件 UID、后台复用、前台信号及退出恢复，见[用户与授权](../cli/linux-users.md)。Wayland compositor 错误来自桌面入口，服务器使用 `cor`，不通过为 root 配置显示服务器规避。有 X11 可用时，失效的 `WAYLAND_DISPLAY` 由界面进程在启动前移除。

**终端认证 cookie：** polkit 服务 active 和密码正确不代表 `pkexec` 内置代理可用。Ubuntu polkit 124 上以 `pkexec true` 复现 `No session for cookie`，普通用户 `pkcheck` 认证成功；同一终端独立注册 `pkttyagent` 后，`pkexec --disable-internal-agent true` 认证成功。与上游[代理 UID 修复](https://github.com/polkit-org/polkit/pull/423)一致，不能改成免密策略或把应用后台整体提权。交互 CLI 在原用户身份为当前 PID/启动时间注册短生命周期代理，通过 notify-fd 等待就绪，失败时不执行助手，退出时清理；授权后复核实际权限。启动和重启都在停止现有 TUN 前准备授权，避免升级覆盖助手后先停掉可用网络才发现认证失败。

**安装后 GUI 验证：** `sudo -u` 不创建 logind 登录会话，图形 polkit 代理会因 `No session for pid` 注册失败。测试使用隔离的临时 PAM 登录会话，验证进程归属、真实授权的取消与接受，并隔离用户和 D-Bus 配置；不注入批准规则。模拟环境中代理进程存活不等于已注册，仅对明确的 `No authentication agent found` 有限重试授权请求。GNOME 42 的 `--unsafe-mode` 是隐藏选项，不能仅凭 `--help` 判断；旧版需启用 `development-tools`，窗口结果也只能编码一次。GNOME 3.36 的 `get_pid()` 对 Wayland 不返回客户端 PID，隔离会话只能在恰好一个原生 Wayland 窗口和一个渲染进程时回退匹配，并以窗口稳定序号关闭；新版本仍核对客户端 PID。[打包 40827251291](https://github.com/Fu021/Clash-of-Rust/actions/runs/40827251291) 的 20.04 x64 窗口识别、ARM64 授权代理注册失败；修复后 `9f92c5f` 的[打包 40845419892](https://github.com/Fu021/Clash-of-Rust/actions/runs/40845419892)通过两架构验证。

**典型症状**

- 网络命名空间内无法连接测试上游，或 IPv6 TUN/路由不可达。
- 系统通知服务不可用，导致 Claude 保护测试失败。
- 端口冲突、权限不足、证书校验失败，或系统代理/TUN 未在失败后恢复。
- X11/Wayland/compositor 崩溃被误判为应用失败。

**代表证据**

- Claude 临时验证 [38630109555](https://github.com/Fu021/Clash-of-Rust/actions/runs/38630109555)：Linux 通知服务不可用，Windows/macOS IPv6 TUN 路由失败。
- 修复提交 `0745177`、`532a0cf`、`7bee44c`、`8419283`、`2fbd14b`、`f5374b6`、`c87afd1`、`9960618`。
- 桌面 GUI 修复提交 `84c3a2e`、`2efd99b`、`4a3d177`。

**首先检查**

- 测试会话是否启动 D-Bus、Xvfb/合成器和通知服务。
- TUN 地址范围是否避开协议保留段；IPv4/IPv6、TCP/UDP 和 DNS 是否分别验证。
- 失败路径是否恢复代理、路由、DNS、证书和临时规则。

**防回归**

- 只在可丢弃环境修改系统代理、路由或 TUN，不在用户当前网络会话中试验。
- 测试端口动态分配并检查 TCP/UDP 同时可用；不要固定占用易冲突端口。
- 对正常节点、保护节点和 DIRECT 候选分别断言，避免“有流量”被误当成“经过代理”。

## 8. macOS 应用身份、launchd 与打包

助手、应用身份、端口复用和安装后验证见 [macOS 生命周期](macos-lifecycle.md)；DNS 与 Tailscale 共存见 [macOS DNS](macos-dns.md)。

## 9. Windows 普通用户、服务与安装器

**典型症状**

- 非管理员原生检查超时，事件、管道或计划任务 ACL 拒绝访问。
- 安装/卸载文件被占用，`uninstall.exe` 清理出现 `WinError 5`。
- NSIS 标签缺失、Defender 签名更新占用或退出码异常。
- Windows Toast 未注册或排序指示未重绘。

**代表证据**

- CI [39625198442](https://github.com/Fu021/Clash-of-Rust/actions/runs/39625198442)、[39621393212](https://github.com/Fu021/Clash-of-Rust/actions/runs/39621393212)：非管理员原生检查超时。
- Publish Release [39784808500](https://github.com/Fu021/Clash-of-Rust/actions/runs/39784808500)：NSIS 打包失败。
- Publish Release [38595372576](https://github.com/Fu021/Clash-of-Rust/actions/runs/38595372576)：卸载器仍被占用，测试清理 `PermissionError`。
- Publish Release [38531074228](https://github.com/Fu021/Clash-of-Rust/actions/runs/38531074228)：Defender 签名更新失败。
- 修复提交 `257a03a`、`0ecd3a2`、`4bcc369`、`128c148`、`638a8e0`、`6cd64e8`、`8ba423b`、`1aaa1da`。

**首先检查**

- 测试是否以普通用户运行；安全描述符是否同时允许服务、事件所有者、管道和测试进程。
- 安装后验证是否等待安装器/卸载器进程真正退出，再删除临时目录。
- NSIS 宏、标签和版本参数是否与脚本一致。
- 安装退出码 `68` 对应替换旧文件前的写入预检失败。读取安装包所在目录的 `installer-failure.json`，按相对文件、阶段及 Win32 错误区分权限/只读、安全软件拦截、占用和空间不足；修改安装目录本身不能证明唯一根因。

**防回归**

- 不使用管理员权限掩盖普通用户失败；需要提权时只通过正式服务/安装入口。
- [原生接口](../security-boundaries.md#windows-服务通信与账户查询)的所有权说明必须覆盖失败出口：在释放临时输入或格式化错误前捕获线程错误码，按 API 契约托管输出指针；读取令牌结构前确认大小探测、实际返回长度、容量及对齐。借用句柄和当前进程伪句柄不能交给 `OwnedHandle`。
- 对首次授权、拒绝、重复安装、升级、卸载、文件占用和 Defender 忙重试保留回归测试。
- Defender 同时扫描最终安装包与已验证 CI payload 中的全部 EXE/DLL，记录引擎、平台、检测库版本及逐文件哈希；命中威胁、扫描失败或文件变化时拒绝上传。状态查询超时可有限重试，不能跳过版本证据或文件扫描；ARM64 曾在[打包 40805841630](https://github.com/Fu021/Clash-of-Rust/actions/runs/40805841630)超时。只扫描压缩安装器不足以核对用户报告的主程序告警，历史成功也不能证明当前文件为误报；排查与提交见 [Defender 告警](../workflows/release.md#windows-defender-告警)。
- 清理只删除本次 fixture，不触碰用户已有安装或网络配置。
- 独立 Mihomo 更新夹具的 mixed-port 同时预留本机 TCP/UDP；先尝试系统分配的 UDP 端口，冲突时在用户端口范围有界换端口，释放预留后才启动真实内核。Windows ARM64 曾连续 32 次拒绝将 TCP 动态端口绑定到 UDP，不能只从 TCP 动态范围重复取号。启动失败仍拒绝验收，保留内核日志。进入共存场景前清除上一故障对照的安装收据，避免启动失败被误附旧代码 68。预留不能消除交给子进程前的端口竞争，不以重跑或放宽更新、流量、进程和文件断言掩盖失败。
- Windows 夹具预留及 HTTP 来源在 bind 前设置 [SO_EXCLUSIVEADDRUSE](https://learn.microsoft.com/en-us/windows/win32/winsock/using-so-reuseaddr-and-so-exclusiveaddruse)，HTTP 来源禁用地址复用并拒绝与代理端口相同；每次探测使用 IP Helper 核对 TCP 和 UDP 均由独立 Mihomo 的 PID 持有。来源响应带本次独有标记，状态、完整字节和标记均须匹配。失败记录 HTTP 状态、长度、摘要、两个端口、来源所见路径及内核日志，便于区分未就绪、错服务和错误响应；不重试错误正文来掩盖失败。来源配置、线程或内核启动失败均释放已取得资源，只对已启动线程执行 shutdown/join。旧轮只有“未转发夹具内容”而没有响应证据时，不据此确定端口竞争或安装失败。
- 端口开始监听不代表独立内核已能转发。[Mihomo v1.19.33 的配置应用](https://github.com/MetaCubeX/mihomo/blob/v1.19.33/hub/executor/executor.go)先启动监听，再加载 provider、执行 GC，最后进入 Running；[隧道](https://github.com/MetaCubeX/mihomo/blob/v1.19.33/tunnel/tunnel.go)在此前关闭外部连接，[HTTP 入口](https://github.com/MetaCubeX/mihomo/blob/v1.19.33/listener/http/proxy.go)可因此返回空 502。夹具只在首次启动的 20 秒预算内，把“空 502、无来源标记且源站从未见请求”与连接尚未建立一并等待；保留尝试次数、前八条错误、最后错误和验证成功的摘要。错误正文、来源不符及其他状态仍直接失败；更新前后的正式探测不重试，更新后即使同样的空 502 也失败。源码证明存在该启动窗口，不据此补定缺少现场证据的历史故障或用户安装失败原因。
- 就绪分类须区分标记头缺失与值不匹配；空值或其他夹具标记都直接失败，不能因与预期不相等就当成尚未就绪。
- 按 [NSIS 参数规范](https://nsis.sourceforge.io/Docs/Chapter3.html#installerusage)，安装目录 `/D=` 与卸载目录 `_?=` 放在命令行末尾，路径含空格时也不加引号；Python 列表参数的自动引号不适用于此处。用含中文及空格的自定义目录验证实际安装、登记、更新与卸载。
