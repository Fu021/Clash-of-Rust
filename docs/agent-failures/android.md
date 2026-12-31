# Android 工具链与 VPN

[返回索引](README.md)。只读取与当前症状相关的章节；编号沿用历史复盘，便于引用。

## 5. Android 工具链与原生依赖

**典型症状**

- SDK/NDK 下载包损坏：`Error on ZipFile unknown archive`。
- Skia、HarfBuzz 或 Chromium 源站 503，Git 结果不完整。
- Gradle lint、aapt2 元数据、GLES 依赖、Java/Rust 类型或 Android API 限制导致编译失败。

**代表证据**

- Android CI [39984691528](https://github.com/Fu021/Clash-of-Rust/actions/runs/39984691528)：NDK 28.2 archive 损坏，`sdkmanager` 返回非零。
- Android CI [39032112812](https://github.com/Fu021/Clash-of-Rust/actions/runs/39032112812)、[39004271043](https://github.com/Fu021/Clash-of-Rust/actions/runs/39004271043)、[39002539543](https://github.com/Fu021/Clash-of-Rust/actions/runs/39002539543)：三种 ABI 的编译或 lint 错误。
- CI [38966108986](https://github.com/Fu021/Clash-of-Rust/actions/runs/38966108986)：Android Clippy 拒绝可合并 `if`。
- CI [45084537617](https://github.com/Fu021/Clash-of-Rust/actions/runs/45084537617)：Android 宿主测试通过后，目标 Clippy 发现参数数量问题；64 位 ABI 另因类型布局触发枚举体积告警。
- CI [45087169971](https://github.com/Fu021/Clash-of-Rust/actions/runs/45087169971)：目标 Clippy 通过后，AndroidTest 的 Javac 发现恢复用例把 `Context` 传给要求 `MainActivity` 的到期助手。
- CI [44522461401](https://github.com/Fu021/Clash-of-Rust/actions/runs/44522461401) 初次尝试的 Android ARM64 在 AGP classpath 解析时报告 40 个 Maven 坐标找不到，同提交单作业复跑通过。随后抽查 Kotlin、annotations 和 Guava 的 POM 地址返回 HTTP 200，原 runner 的 HTTP 状态未知。[共享 Maven 缓存](../workflows/ci.md#android-工具与原包)先验证实际任务所需依赖，再供三个 ABI 离线构建。
- 修复提交 `3fe26d8`、`023b126`、`4827013`、`65f3962`、`65446a7`、`7a24898` 等 Android 依赖与 native host 修复。

**首先检查**

- `scripts/android.py`、Gradle 配置、NDK/SDK 版本、Go module、Rust target 和构建标签是否一致。
- 下载缓存是否完整并校验；失败后是否清理不完整压缩包和 Git 源。
- 模拟器 SDK 下载遇到损坏压缩包或暂时断网时，可用独立 SDK 用户缓存有限重试；新版 CLI 的 `gzip decompression failed: Peer disconnected` 和旧入口准备 SDK 包时的 `Premature EOF` 属于下载截断。后者须有 `An error occurred while preparing SDK package` 上下文，不能把任意 EOF 或外层 `Failed to write to file` 当成允许重试的原因。空间不足、无效包及其他非暂时错误立即失败，重试后仍须运行真实 VPN/TUN 测试。证据：[不发布打包 40801455733](https://github.com/Fu021/Clash-of-Rust/actions/runs/40801455733)、[CI 43887915509](https://github.com/Fu021/Clash-of-Rust/actions/runs/43887915509)、[CI 44164914340](https://github.com/Fu021/Clash-of-Rust/actions/runs/44164914340)。
- Android target 是否遵守 stable Rust、[应用配置](../../apps/android/app/build.gradle.kts)的最低系统版本、[固定工具基线](../../.github/build-versions.json)和 16 KiB ELF 对齐要求。命令行工具 23 已弃用 `sdkmanager` 包装入口，使用包内原生 `android sdk install`；缺少原生工具的旧 runner 仅在引导时保留兼容入口。
- Java 25 下 APK 签名与验证所用的 Conscrypt 需要显式原生访问授权；`apksigner` 包装器会为 `-J` 后的参数再加一个 `-`，使用 `-J-enable-native-access=ALL-UNNAMED` 传入 Java 的双横线选项。不能用关闭 warning 代替授权与真实签名校验。

**防回归**

- 三种 ABI 都要编译；x86_64 还要运行模拟器集成测试。
- JNI 类型以锁定依赖的实际定义为准；当前 `jni-sys` 的 `jboolean` 是 Rust `bool`。宿主测试不编译仅在 Android 启用的入口，不能代替三个目标的交叉编译。
- Android 专属代码须在各目标执行严格 Clippy；不同 ABI 的类型布局可能触发不同告警，宿主检查不能替代目标检查。
- 新增 native 依赖必须固定来源、版本和校验，并保留许可证。
- 不把桌面端 feature、线程或文件系统假设带入 Android 宿主。

### APK 覆盖安装

内置更新在下载完成时核对大小和 SHA256，通过后原子保存；交给系统前再检查包名、签名、版本和 ABI。浏览器手动下载不经过应用内校验。重试安装缓存时不会重新计算 SHA256；不能凭系统安装器单个错误码判定下载损坏或签名不一致，应比较实际文件摘要及系统安装日志。

公开 `0.7.2-fix.3.network-toolbox` 与 `0.7.2-fix.4.network-inspection` 的三种 ABI、共六份 APK 已核对公开 SHA256。v2/v3 证书 SHA256 均为 `8a8000ccf5f1ff08b48f06f730bc663dbf78f7cc9f4463be58e2d2232df57dcc`；`versionCode` 从 `1000735` 增至 `1000747`，清单除版本名和版本号外一致。fix.4 发布 `43737598475` 的三种 APK 均通过 `apksigner verify`。这些证据排除两版公开包换证书及版本号倒退，不能解释用户现场一次 `-999` 后重试成功的原因；未在用户设备复现。

## 6. Android VPN、DNS 与系统 UI 时序

**典型症状**

- 真实代理/TUN 测试没有观察到 TUN 连接，或 VPN 重建期间出现直连窗口。
- 快捷磁贴未渲染、冷启动状态错误，或读取系统 UI 设置被拒绝。
- 模拟器连接异常、路由未就绪、DNS 不可用。

**代表证据**

- CI [39028411244](https://github.com/Fu021/Clash-of-Rust/actions/runs/39028411244)、[38993577546](https://github.com/Fu021/Clash-of-Rust/actions/runs/38993577546)：真实 TUN/模拟器连接失败或超时。
- CI [39771203085](https://github.com/Fu021/Clash-of-Rust/actions/runs/39771203085)：快捷磁贴未被 System UI 渲染。
- CI [39005660080](https://github.com/Fu021/Clash-of-Rust/actions/runs/39005660080)：target SDK 36 读取受保护设置触发 `SecurityException`。
- 修复提交 `a706150`、`0f7d6a3`、`a2efffa`、`7cd86ae`、`bd23c5b`、`ee44de5`。

**首先检查**

- 新 `VpnService` 接口、地址和默认路由是否已由系统回调确认，再启动 kernel packet readers。
- 重建时先停止旧读包器，但保留原系统描述符到替换成功；旧接口被系统撤销后才停止读包，可能让读循环先异常退出。替换被拒绝需恢复旧读包器和原 IPv6 参数，不能只把 `connected` 改回 true。实际连续切换与失败保留回归见[应用分流](../android-application-routing.md#按应用指定出口)，控制面就绪仍不能代替流量验收。
- 新 VPN 请求成功交给系统后立即清除上次启动错误，不能等异步 `onStartCommand` 才清除，否则重试期间仍会读到上次拒绝。系统拒绝接收新请求时保留原错误；回归先触发拒绝并验证原连接可用，再验证新请求清除旧错误和实际流量。
- 测试是否设置 direct-only 负对照；若直连也能通过，测试结论无效。
- 快捷磁贴是否通过可访问的系统 UI/广播状态验证，而不是读取普通应用无权访问的 `Settings.Secure` 键。

**防回归**

- 覆盖首次授权、拒绝、取消后的迟到授权、已授权、VPN 重建和关闭清理。
- 关闭界面不得停止 VPN；套接字必须绕过自身 TUN。
- Activity 重建须在旧窗口终止时释放 EGL surface，再初始化新界面并附加现有内核，避免重复重载；验证新界面实际渲染及 VPN 配置未变。[CI 40745218037](https://github.com/Fu021/Clash-of-Rust/actions/runs/40745218037) 出现 `EGL_BAD_ALLOC`；Slint 1.19.0 已包含先前回移的[上游生命周期修复](../../vendor/slint-android-activity/PATCHES.md)，本地仍保留 surface、密度及输入法兼容处理，升级须由后续模拟器与设备复验。
- [CI 45118051413](https://github.com/Fu021/Clash-of-Rust/actions/runs/45118051413) 在 VPN 运行中重建 Activity 后读到启动错误状态，诊断却只记录了首页按钮。Android 可在重建时保留原窗口及焦点，渲染器在恢复或取得新 surface 时读取系统已有焦点。验收应在修复设置前等待实际错误按钮，点击后核对会话次数、内核、VPN 及实际 TUN 流量。
- 不能只串行化渲染线程而放任旧移动运行时退出：旧手动下载及已排队结果仍可能在新会话开局后写盘。NativeActivity 的会话工作线程现在由退出守卫持有，窗口正常退出或错误返回均先发取消信号、丢弃会话 future，再等待运行时和阻塞写入清理完毕，最后释放旧 UI 生命周期；VPN 服务独立保留。源码回归覆盖未完成写入的取消、下一会话打开前的清理及已退出线程再次关闭；真实旋转、后台重建和厂商 ROM 仍须按当前提交证据验收。
- [打包 40813504181](https://github.com/Fu021/Clash-of-Rust/actions/runs/40813504181) 的 x64 模拟器第二次 VPN 重建后，系统仍报告路由与 TUN 描述符存在，但真实 TCP 连接超时；同任务单独复验通过，具体原因尚未确认。不能用控制面状态或延长等待替代流量验证，失败时保留接口计数及原始诊断。[CI 52377286670](https://github.com/Fu021/Clash-of-Rust/actions/runs/52377286670) 的 Android 16 再次出现同类现象，推断为 gVisor 读取协程静默退出，现会[自动恢复](../../apps/android/README.md)并记录原因。触发原因仍未知，880 轮专项和约 5200 次重建都没有自然复现。再次出现时先看测试附件的 `background-stall` 和诊断中 `tun_reader` 的 [`detail`](../diagnostics.md)：`stop=0` 查读取错误，`stop=1` 查谁发了停止信号，`closed`/`replaced` 查描述符误关。测试主动注入的停止不算自然复现。
- [兼容验收 52697618002](https://github.com/Fu021/Clash-of-Rust/actions/runs/52697618002) 的 Android 12L 在 `tun1`、`tun0` 依次就绪后，测试线程静止到 270 秒超时，服务刷新、界面和内核转发均正常。停在 `verifyClaimedRecoverySettlesBeforeRetry` 与 `tunResolvesAndCarriesHttp` 之间。当时系统向应用回写 DNS 结果报 `Broken pipe`，与旧隧道迟到的数据写进 DNS 套接字相符，该缺陷已由 `0b91ba7d` 修复，但线程为何一直挂起没有证据。同提交重跑 20 轮未复现。用例超时后现会保存线程栈（附件 `*-threads.txt`）和 18081 端口的连接状态，再次出现时据此定位，不以重跑通过代替结论。
- Android 13 的 [分流验收 42849495890](https://github.com/Fu021/Clash-of-Rust/actions/runs/42849495890) 和 `42859725218` 中，隔离请求收到 HTTP 响应，控制器限时查询仍缺少相同源端口，旧证据未能区分连接生命周期与观测问题。探针改为确认握手：隔离源站等待客户端完成精确连接核对后才发出末字节；客户端按字节读取有界响应头，禁用观测请求缓存。仍要求源端口、TUN 类型、目标端口和指定出站全部匹配，收到响应或看到旧连接均不能当作通过。`3ff9550` 的 `42876368177` 已在包括 Android 13 的 11 个版本通过两项真实网络测试，回执与原始日志核对一致；范围见[分流验收](../android-application-routing.md#范围与验证)。
- Android 9 的 `42859725218` 曾点入系统 VPN 设置而未进入分流页。入口坐标来自当前窗口的共享几何观测，并在窗口有焦点、布局稳定后点击；不能复用更新栏出现前的旧坐标。源码回归覆盖手机、平板横竖屏及更新栏出现／消失；`42876368177` 的 Android 9 页面、滚动截图和真实分流均已通过，不能由此推断厂商 ROM 或真机。
- [兼容验收 50477081674](https://github.com/Fu021/Clash-of-Rust/actions/runs/50477081674) 开启截图、诊断和分流专项后，十个版本的手机横屏设置页都把分流入口排在视口下方，测试直接点击后失败；Android 16 在日志页刚切换时点击导出诊断，应用没有收到请求。入口先等布局稳定，再滚入内容视口后点击。[下一轮横屏截图](https://github.com/Fu021/Clash-of-Rust/actions/runs/50484198518)中，Android 12L 至 16 的选择应用按钮中心仍在窗口内，却落在编辑器视口下方的系统导航区。点击前按控件所属的滚动区域检查可见性，注入点击后仍须断言选择器打开。可选专项长期未开时不会暴露此类问题，发布前须开启并以当前提交的运行结果为准。
- 测试辅助状态必须有稳定来源，等待状态变化而不是固定 sleep。
- 应用分流先通过公开 `PackageManager.getApplicationInfo` 核对安装状态，再交给 VPN Builder；不能只依赖 Builder 的 `NameNotFoundException`。[CI 42587460890](https://github.com/Fu021/Clash-of-Rust/actions/runs/42587460890) 在仅选中模式建立 VPN 后仍保留不存在的包名；[AOSP 的 `verifyApp`](https://android.googlesource.com/platform/frameworks/base/+/master/core/java/android/net/VpnService.java#785) 未处理 Binder 查询返回空值，可能不抛文档所述异常。回归核对三种模式的真实路由、卸载清理、有效选择保留，以及全部选中项失效时拒绝建立 VPN。
- VPN 授权测试不能把无障碍 `ACTION_CLICK` 返回成功当作对话框已关闭；要等应用窗口实际恢复前台与焦点，再发起下一次授权，避免连续拒绝/允许误点正在退出的旧窗口。证据见 [CI 40161810492](https://github.com/Fu021/Clash-of-Rust/actions/runs/40161810492) 的 Android x64 logcat。
- Android 13 起，首次连接 VPN 可在 VPN 同意框之后立即弹出通知权限框。[CI 45114870782](https://github.com/Fu021/Clash-of-Rust/actions/runs/45114870782) 的 Android 16 模拟器在这一步被通知权限框接管焦点。测试在普通 VPN 连接前单独授予并核对通知权限，仍通过系统 VPN 对话框授权，等待应用恢复焦点并验证真实连接。
- 基础用例最后会撤销授权以回归 Activity 重建后的迟到确认。[CI 45120950809](https://github.com/Fu021/Clash-of-Rust/actions/runs/45120950809) 的基础用例通过，之后两项因沿用该授权失败。测量诊断和应用分流检查当前权限，缺少时各自通过系统对话框取得授权并等待窗口恢复。
- VPN 对话框出现与同意／取消检查使用同一个临时无障碍配置。Android 12L 的[兼容验收](https://github.com/Fu021/Clash-of-Rust/actions/runs/45124664583)记录系统窗口已显示，但等待方此前未启用交互窗口枚举。按 [Android API 约定](https://developer.android.com/reference/android/accessibilityservice/AccessibilityServiceInfo#FLAG_RETRIEVE_INTERACTIVE_WINDOWS)启用该标志，查询时按 VPN 对话框的系统包名过滤，不要求其窗口一直有焦点；结束恢复原标志。保留系统按钮、Activity 重建、授权回调和真实连接断言。
- [Android 14／15 兼容验收](https://github.com/Fu021/Clash-of-Rust/actions/runs/45132174428)在保护重试前读到 `live=false` 的缓存快照，直接读取 `notice_revision` 触发 `JSONException`。采集基准和验证刷新均使用实时快照；拿到实时快照后仍要求字段存在，拒绝授权后的通知版本必须递增。
- Android 8.0／8.1 的系统文档保存器在宿主已暂停后仍可能未取得窗口焦点。诊断专项 `43024366989` 已写出 JSON，但返回键早于保存器显示，8.0 日志明确记录 `Dropping event due to no window focus`。操作前按实际解析的保存器包等待前台应用窗口焦点，退出时有界处理返回层级，再严格等待宿主焦点和 Slint 几何恢复；不以固定延时或文件已写出代替完整恢复验收。
- 焦点等待失败时同时检查宿主生命周期与模拟器系统窗口。[打包 40524184066](https://github.com/Fu021/Clash-of-Rust/actions/runs/40524184066) 的 Google Messages、[打包 41812352411](https://github.com/Fu021/Clash-of-Rust/actions/runs/41812352411) 的 SystemUI/Google 服务均曾在应用外出现 ANR，挡住已 `RESUMED` 的应用焦点；不能改写应用生命周期或删除焦点断言。后者冷启动时 CPU 压力约 89%、负载约 17.5；可丢弃模拟器改为 4 GiB RAM、至多使用宿主的 4 个 CPU，并保存窗口、Activity、电源诊断；显式传入 `-no-metrics`，避免后续交互式遥测确认。`2ac829d` 的 CI `41823452467` 与不发布打包 `41828458776` 均通过真实代理/TUN 和授权检查；这不能认定旧 ANR 的唯一根因或代替实机验收。
- 保护校验放在共享会话，在下载、保存或重载前拒绝订阅编辑、更新和网络设置修改；显示设置按[操作权限](../claude-protection.md#操作权限)单独持久化，不重载内核。界面禁用按钮只提供反馈，不能代替业务校验。
- 网络开关同步移动协议、宿主投影、持久化与预览；依赖项被规范化关闭后要有重新开启入口。回归覆盖 DNS 覆盖关闭、重开、Fake-IP 手动恢复和重启保留，见[移动会话测试](../../crates/mobile-ffi/src/lib.rs)。

### 测速夹具的连续 HEAD 请求

隔离 HTTP 源站需要正确支持 HEAD：返回与 GET 一致的状态和长度、完全不发正文，并允许同一 CONNECT 隧道内连续请求。只测试 GET 不能覆盖实际测速；锁定的 [Mihomo URLTest](https://github.com/MetaCubeX/mihomo/blob/v1.19.33/adapter/adapter.go)在统一延迟模式会连续发送两次 HEAD。Python 默认的未实现方法响应是 501 并关闭连接，可能使第二次探测耗尽请求时限，不能改成重试测量或放宽节点成功数来掩盖。

`72a09bf` 的 CI `44046382419` 在认证恢复后的组测速记录一项 `node_timeout` 和一项预期的离线节点失败；前面的无 VPN、有 VPN 与认证拒绝均符合断言。原始日志存在第二次 HEAD 读取失败，原夹具通过 socketpair 的直连及 CONNECT 两种回归均明确返回 501。补充 HEAD 后同一连接连续两次 HEAD、随后 GET 的回归通过，并保留原握手末字节、成功/失败计数及导出回执断言；真实模拟器结果仍以修补提交为准。此证据不证明应用下载、签名或用户设备存在同样故障。

### 输入框有光标但软键盘不显示

十版本、51 轮的截图与接口对照及当前修复见[输入法专页](android-ime.md)。API 31/32 已复现系统报告显示却未绘出键盘，移除动画回调明显改善；本地一并修复字段切换时序、跨版本键盘高度同步、旧版系统栏误判及字段滚动避让，仍待新补丁的 Actions 和 MIUI 实机验收。不能把历史模拟器采集成功当作全面兼容或正式修复通过。

Android 8.0/8.1 的[应用分流截图](https://github.com/Fu021/Clash-of-Rust/actions/runs/42651167579)曾在 `keyboard_inset=0` 时吞掉返回键，未出现放弃修改提示。`InputMethodManager.isAcceptingText()` 只说明输入连接接受文本，不能判定键盘是否可见；Android 10 及以下按窗口可见区域扣除稳定导航栏判断，Android 11 起读取 IME insets，只有确认可见才消费返回键。

### Geo 与安装包下载

- 逐块同步写盘和直接覆盖活动 Geo 文件会让慢网、UI 卡顿与安装中断互相放大；活动文件破损还会影响内核重启。下载应复用[共享缓冲与慢速/断流约束](../../crates/client-core/src/download.rs)，Geo 按整组暂存、校验、事务安装，重载失败恢复旧文件。
- Android Geo 更新不能调用会重建 VPN 的启动路径；只重载内核配置，保留 VPN、订阅、设置及规则草稿。回归见[移动会话](../../crates/mobile-ffi/src/lib.rs)和[Android 宿主](../../apps/android/native/src/android.rs)。
- 旧 Geo 文件与清单不一致时，不能用旧清单校验作为安装新数据的前提；Android 曾逐个补齐缺失文件，可能形成混合版本。新文件仍须完整校验，事务备份独立记录旧文件实际哈希及缺失状态，失败按原样回滚；旧版事务日志仍须可恢复。设备现场成因需要日志或文件证据确认。
- 桌面和 Android 共用提交边界：更新及重载成功后原子标记已提交；标记前失败恢复旧文件及更新时间，标记后备份清理失败不能误报更新失败或再次回滚，下次恢复时重试清理。旧清单没有更新时间时显示暂无记录。

## 保护状态与风险分类

停止的原生保护线程仍可能返回错误快照，不能仅在 `enabled=true` 时读取它；普通关闭则保留原异常历史。控制接口不可用、拦截失败等明确错误应与桌面一致归风险，不混入其他线索。共享监控仅在真实控制请求成功后清除暂不可用错误，历史拦截、关闭失败与通知失败仍保留。回归覆盖停用失败快照、正常关闭保留历史、非法快照以及断连后恢复不丢拦截记录；验证范围见[最近复盘](reviews.md)。

VPN 常驻通知归前台服务所有，不能依赖 Activity 投影或只依据已保存的保护开关。复用原有刷新和共享状态判定，JNI 仅返回轻量状态码；网速关闭、内核重载忙碌或计数失败不阻止保护标注更新，完整异常留在保护详情。通知回归纳入已有 `ProxyTunTest`，覆盖启用/待确认/异常/关闭与速度开关，不另起模拟器测试。

窗口刷新失败或快照无法解析时必须撤下旧成功状态，恢复有效观测后才可显示绿勾；拦截任务结束时共享快照保留历史并报告停止，不能永远沿用最后的 `connected=true`。
