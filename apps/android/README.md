# Android 宿主

版本取自根 [Cargo.toml](../../Cargo.toml) workspace，[版本规则](../../docs/development.md#版本管理)统一维护。最低安装版本 Android 8.0（API 26），提供 ARM64、ARMv7 和 x86_64 包；iOS 仅为宿主占位。

## 兼容性与验证范围

最低安装版本不代表所有后续系统及厂商 ROM 已完成兼容验收。常规 CI 的完整代理/TUN 场景主要在 API 36 x86_64 模拟器执行；ARM 包完成编译、lint 和架构检查，仍需真机验证。

输入法兼容性、显示时序、键盘高度同步与验证边界统一见[输入法专题](../../docs/agent-failures/android-ime.md)。模拟器现象不能直接证明厂商 ROM 的故障原因，也不能以部分系统通过代替完整兼容验收。

常规 CI 与打包集成聚焦代理/TUN，按变更选择分流与诊断专项，不重复键盘或多版本截图。[Android Compatibility](../../docs/workflows/android-compatibility.md) 复用同提交成功 CI，在 Android 8.0～16 共 11 版本默认验证基础代理/TUN，发布前必需；应用列表截图与全版本诊断显式按需选择。历史[真实分流专项](../../docs/android-application-routing.md#范围与验证)不替代新提交验收；厂商 ROM、ARM 实机、真实网络、休眠与重启仍需单独验证。

## 结构

- `native`：Slint NativeActivity 入口、JNI、异步任务和界面模型；正式入口为 `crates/client-ui/ui/mobile/android/window.slint`。
- `app`：Android 生命周期、权限、文件选择、通知、应用枚举与分流持久化及前台 `VpnService`。应用内业务页面统一使用 Slint，不新增 Java 自绘页面；Java 保留系统能力桥接。关闭界面不等于断开 VPN。
- `core`：按 CI 依赖快照锁定的 mihomo Go 模块及 gomobile 桥接；使用上游 `cmfa,with_gvisor` 构建标签，路由与应用分流交给 `VpnService`，出站套接字经 `protect` 排除，避免进入自身 TUN。
- `crates/mobile-ffi`：不依赖 Slint、JNI 或 Android SDK 的共享会话、配置、订阅、规则和控制器操作。原生能力由 `NativeHost` 注入，iOS 可以另接宿主。

Android 各 ABI 作业各自执行移动会话和请求门禁的 Clippy、宿主单元测试及目标架构检查。选中移动界面回归时，x64 通过 `mobile-ui-tests` 功能运行软件渲染测试，Linux 宿主需提供 Fontconfig 和 FreeType 开发库。x64 继续运行模拟器集成，ARM64/ARMv7 真机验证单独进行，见 [CI 覆盖](../../docs/workflows/ci.md#测试覆盖)。

Activity 退出会取消其 Rust 会话并等待运行时清理完成，之后才允许下一份界面初始化；下载、查询及迟到结果不能跨会话写回。VPN 服务与该线程独立，销毁界面不会主动断开 VPN。后台无界面时的订阅调度边界见[自动更新](../../docs/subscriptions.md#自动更新)。

语言设置默认跟随系统，按 Android 系统语言列表依次匹配简体中文或英文，无法匹配时用英文；旧设置缺少该字段时采用相同规则。Slint 资源内嵌于原生界面，系统通知、VPN 和文件交互使用 Android 资源。后台宿主按设置文件身份、修改时间和大小缓存语言偏好，服务可在 Activity 关闭后独立读取；界面重新打开时应用保存的偏好，Claude 保护通知在发送时读取当前语言，无需重启保护。

Rust 宿主、Slint 和 Java 的目录与新增语言步骤见[翻译资源](../../docs/development.md#翻译资源)。

## 当前能力

「设置 → 网络 → Tailscale → 管理」默认关闭。开启后在浏览器登录，连上本应用的 VPN 即可用完整设备域名或 Tailscale 地址访问其他设备。无需另开 VPN。使用范围、分流优先级和退出方式见 [Android 的 Tailscale](../../docs/network-paths.md#android-的-tailscale)。

首页网络信息与服务状态沿用[跨端概览约定](../../docs/ui-design.md#首页与网络诊断)，共享结果分类与隐私处理；原生地址/DNS 通过已连接的非 VPN 网络回调读取，Activity 销毁时注销。概览不启动 VPN，不修改路由，隐藏或离开首页即取消网络探测。自动化验证范围见[CI 说明](../../docs/workflows/ci.md)，真实设备与厂商 ROM 的网络信息仍需对应现场验收。

已接入订阅管理、节点/测速、VPN/应用分流、连接、规则草稿、日志、网络诊断、IP/A÷检测、网络/外观设置及客户端更新。订阅自动更新默认 60 分钟，0 关闭，仅处理远程源且失败保留原状态，见[自动更新](../../docs/subscriptions.md)。字号跟随 Android 系统 SP 换算（含 Android 14 非线性缩放），不用桌面字号；卡片适应内容，保留最小触摸区域。

网络诊断与桌面、CLI/TUI 共用[网络工具箱](../../docs/network-tools.md)：手机从分组菜单进入工具，Pad 按宽度切换双栏；输入、参数与当前结果在同一张卡片，切页取消并清空，不保存历史。系统 Ping/追踪按设备能力报告缺组件或权限，保护限制沿共享业务执行。

应用分流支持全部应用、仅代理选中应用与排除选中应用，Slint 选择页提供搜索、系统组件开关、本机应用图标和批量选择，图标读取失败使用离线后备图标；默认保留可启动的预装应用。保存后重连生效，旧排除列表自动迁移；保护覆盖、空允许列表、版本截图及实际出站边界见[Android 应用分流](../../docs/android-application-routing.md)。

删除正在使用的订阅时，确认后自动切换到默认直连，再删除订阅及其规则；内核重载或文件提交失败会恢复原状态。默认直连配置不能编辑或删除，旧版内置配置会保留原 ID 并补齐标识；缺少内置配置时只补建，不覆盖已有订阅。添加和编辑订阅提交后立即显示保存状态，暂时锁定表单并阻止重复提交；失败保留输入供重试，成功返回列表。Claude 保护开启时，仍需先关闭保护才能删除当前订阅。

新订阅使用链接或本地文件二选一。选中文件后，可在同一表单移除文件并改用链接。切换规则的订阅时按订阅 ID 区分同名记录。VPN 连接或切换期间不能修改 IPv6；断开后可修改。

连接、规则与日志使用从顶部排列的虚拟列表，列表与筛选框适应可用宽度。手机使用五入口底栏，连接、规则、日志和三项检测从“工具”进入；Pad 完整侧栏直接列出这些页面，并用共享几何字标、圆角主画布和双栏概览。手机节点常规空间使用双列，过窄及大字号降为单列，触控区仍至少 48px。布局与浅深主题见[界面设计](../../docs/ui-design.md)，平台及交互边界见[移动界面说明](../../crates/client-ui/README.md#android--ios-界面)。

规则表单、校验及草稿与桌面共用语义；支持来源筛选、完整原文、长按拖动及边缘自动滚动，顶部控件随列表滚走。规则行与桌面统一信息顺序，订阅变化或重复规则等合成警告显示在列表顶部。右箭头打开详情、编辑与跨页移动，操作及布局见[规则界面](../../crates/client-ui/README.md#android--ios-界面)。Fake-IP 排除项紧接开关，来源和还原共用桌面语义。IP 结果支持搜索、筛选、详情和单项重测；更新可取消并清理未完成缓存，Release 说明用系统浏览器打开。

Geo 与安装包下载复用[共享下载约束](../../docs/development.md#修改前后都要检查)，先尝试内核代理，再按失败或持续慢速情况回退直连；不自动切换用户节点。Geo 下载期间继续使用旧数据，四个文件完整校验后统一安装并重载，失败恢复整组旧文件，保留 VPN、订阅与规则草稿；后台冷启动也恢复未完成事务。下载速度受实际节点、源站与网络影响，需用同一设备和下载任务验证。

下拉系统快捷设置并编辑磁贴，可添加 Clash of Rust 开关；首次需要 VPN 授权时会进入应用，后续直接连接/断开，包括应用进程已退出的情况；磁贴实时更新连接状态。

手动测速使用自动策略组自己的测试地址，完成后让内核按该组配置重新选优；测速结果直接更新列表。Claude 保护开启时按[操作权限](../../docs/claude-protection.md#操作权限)锁定网络修改，不能切换节点、编辑、更新或删除订阅；主题、强调色、字号和浏览仍可用。运行配置冻结自动组，关闭后恢复原订阅的自动策略。订阅校验由共享会话执行。

Claude 保护先取得系统 VPN 授权，再应用保护配置；等待授权或取消时保留原网络和 DNS，已取消操作不会因迟到的授权而连接。启用时固定当前具体节点，临时启用 VPN、IPv6、UDP、代理加密 DNS 与实时拦截，并覆盖应用分流；关闭后恢复原设置与应用分流。连接就绪后在有限时间内重试同一代理加密 DNS 路径，冷启动尚未完成时不立即判定失败。网络或授权失败会恢复；恢复记录持久化，后台服务冷启动先恢复未完成的配置事务。图标通知测试与拦截通知使用相同系统通知通道。

VPN 常驻通知同步标注 Claude 保护，关闭窗口或隐藏网速后仍更新；状态含义与刷新边界见[保护说明](../../docs/claude-protection.md#启用关闭与恢复)。

Android 不沿用桌面系统代理/提权服务，使用系统 VPN 授权与前台服务管理路由。订阅不能自行开启 TUN 或指定文件描述符；控制器固定在本机并使用随机密钥。关闭 IPv6 时不放行 VPN 外的 IPv6。VPN 必须保留内核 DNS 服务；关闭 DNS 覆盖会保留订阅上游与解析策略，缺少上游时才补共享默认值。

Fake-IP 开关、来源与还原见[配置说明](../../docs/cli/maintenance.md#配置诊断与检测)；保护期间锁定为临时开启，关闭保护恢复用户偏好。

VPN 重建先建立新接口，再释放旧接口。系统网络回调确认新接口、地址和全部预期路由就绪后，内核才开始收包并报告连接完成。授权仍有效时，新接口创建失败会保留原连接。

gVisor 的读取协程遇到一次读取错误或停止信号就会永久退出，不报错，接口和路由仍在。VPN 服务每秒检查一次：接口有包等待且约 3 秒没有读取进展时，再用协程栈确认读取协程已不存在，确认后用原描述符重新启动读取，不重建 VPN。60 秒内第 4 次退出时停止重试并提示：普通 VPN 断开，Claude 保护保持拦截。检测见 [`tun_reader.go`](core/tun_reader.go)，恢复见 `TunnelService.restoreReader`。

### 下载的内核

全局覆写启用预览的可选内核后，「设置 → 内核」可以下载、切换和删除它的版本，内置 Mihomo 不受影响。它作为子进程运行，运行配置首行的 `# cor-core:` 指明程序路径，由 `ActiveCore` 决定用哪个内核。

- **启动。** Android 10 起不能直接执行应用目录中的文件，改由系统的 `linker64`（32 位为 `linker`）加载；更早的系统直接执行。配置经标准输入传入，应用退出时子进程随之结束。
- **VPN。** 接口描述符只能在启动时继承，连接和断开 VPN 都会重启子进程。子进程的套接字无法逐个绕过 VPN，因此整个应用留在 VPN 外；从 Mihomo 切换过来时自动重建 VPN。
- **失败。** 切换失败会恢复原来的内核和连接。子进程意外退出时自动重启，VPN 连接期间的重试次数与读取协程相同。
- **限制。** 应用规则和 Tailscale 依赖内置内核，使用下载的内核时不生效，Claude 保护也不能开启。

默认接管 IPv4 和已启用的 IPv6。只有用户启用的[全局覆写](../../docs/subscriptions.md#全局-yaml-覆写)可以排除目标网段，订阅下发的 TUN 设置不改变系统路由。普通 VPN 按排除后的剩余网段安装路由，保留内部 DNS，最多安装 1024 条。更改接管范围前先断开 VPN，应用后重连。Claude 保护不使用排除项。Android 同一用户只能启用一个系统 VPN。

A÷检测支持网络、DNS、WebRTC 和自动浏览器采样，无需开启 Claude 保护。IP 注册与全球连通性自动并入检测，信誉使用公共查询，不提供密钥或带宽测速入口；报告标题、说明及来源与桌面共用规则，操作方式与隐私边界见[地区线索检测](../../docs/claude-region-detection.md)。开启 Claude 保护成功后自动检测，关闭或启动恢复时不自动打开浏览器。Android 不扫描 Claude Desktop、CLI 或桌面项目文件，也不提供桌面终端命令。保护线程停止或拦截失败等明确错误仍进入风险；控制接口实际恢复后清除暂时错误，保留历史异常记录。

内核运行时按设置页“计划任务”的分钟间隔自动检查更新，默认 60 分钟，0 关闭。两项计划任务只在缺少对应设置时取默认值，已保存的间隔不变。Claude 保护期间暂停，见[自动检查更新](../../docs/workflows/versions.md#自动检查更新)。也可手动检查；默认仅正式版，可开启“包含预发布版本”，安装预发布版前需阅读风险提示并等待 3 秒确认，确认页以红字提醒无法保证在保留数据的情况下恢复正式版。两个通道均只提示比本地更高的版本，不提供“返回正式版”或降级安装入口，见[更新通道](../../docs/workflows/versions.md#版本与更新通道)。Android 仍会拒绝较低 versionCode 的 APK；应用不会自动卸载或删除数据。按当前架构下载并验证 SHA256、包名、签名、版本与架构后交给 Android 安装界面确认，首次安装需允许应用安装更新。APK 保存在应用缓存，升级完成后清理。前台服务支持系统回收后的恢复，可在系统 VPN 设置中启用 Always-on VPN；厂商额外的电池限制可通过“电池与后台运行”调整，强行停止应用仍会中断连接。

从安装权限页返回时，Activity 重建后仍可续接同一份已确认的 APK；授权期间如果下载件被替换，需要重新确认。

## 本地构建

`scripts/android.py` 的 NDK 路径按 Linux x64 主机配置。准备 Rust、Go（版本满足 `core/go.mod`）、Temurin JDK 25、兼容 AGP 9.5 的 Gradle，以及 Android SDK 37.2、Build Tools 37.0.0、NDK 30.0.16248370 和 cmdline-tools 23.0。具体版本以[工具基线](../../.github/build-versions.json)为准，应用以 API 36 为 target。设置 `ANDROID_HOME`、`ANDROID_NDK_ROOT`，将 Go 的 bin 目录加入 PATH，并为目标 ABI 安装 Rust target：

```sh
rustup target add aarch64-linux-android
python3 scripts/android.py build --arch arm64
```

本地 Android Rust 产物默认写入 `target/mobile`，与桌面目录分离；可设置 `CARGO_TARGET_DIR` 指向其他独立目录。APK 输出到 `apps/android/app/build/outputs/apk/release/`；其他架构使用 `armv7` / `x64` 并安装相应 Rust target。本地构建可通过 `ANDROID_KEYSTORE_PATH`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS`、`ANDROID_KEY_PASSWORD` 指定自己的 PKCS12 签名；未签名的 Release APK 不能直接安装。密钥与密码不应提交到仓库。

Android 自动化测试按[平台编译边界](../../docs/development.md#平台编译边界)在 GitHub Actions 执行。本地构建产物按[磁盘管理](../../docs/workflows/local-development.md#本地-rust-构建与磁盘管理)清理。

## CI 与打包

使用 CI / Publish Release 时无需在本地安装 Android 工具链。

CI 在三个 ABI 编译、执行 Gradle lint，生成候选 APK、SHA256 及安装收据，校验签名、架构与 64 位 ELF 的 16 KiB 对齐；x86_64 模拟器验证授权/取消、后台、磁贴、应用分流及真实代理/TUN。字号、横竖屏与输入法截图保留手动专项，不随普通 CI 重复运行。Gradle 官方分发校验、三个 ABI 的离线 Maven 构建及 `android-report-*` 日志见 [CI 说明](../../docs/workflows/ci.md#android-工具与原包)。ARM 架构仍需真机验收。
成功 CI 上传 `build-android-{arm64,armv7,x64}` 与 `package-android-{arm64,armv7,x64}`。Publish Release 的 `check_only` 仅核验九组 CI 候选包、SHA256 及收据，不重新生成 APK、不申请模拟器、不发布；公开模式才取得发行签名并重签对应提交的实际 APK，x86_64 最终签名包再次运行代理/TUN 测试。APK 按架构提供，现代手机和平板通常选择 ARM64。

开发 CI 使用固定签名：`ANDROID_DEV_KEYSTORE`（base64 PKCS12）与 `ANDROID_DEV_KEYSTORE_PASSWORD`，别名 `cor-android-dev`。这些值只存 Actions Secrets；私钥不进入仓库或附件。无密钥的外部 PR 使用临时测试签名。正式发布另需 `ANDROID_KEYSTORE`、`ANDROID_KEYSTORE_PASSWORD`、`ANDROID_KEY_ALIAS` 与 `ANDROID_KEY_PASSWORD`，签名不同时不能直接覆盖已有 APK。

Slint 界面可用 `python3 scripts/preview-slint.py --mobile --platform android --check` 静态检查；固定数据预览不代替真实 VPN 测试。多版本页面与真实应用列表在 [Android Compatibility](../../docs/workflows/android-compatibility.md) 选择 `capture_screenshots`，复用成功 CI 的 APK。

## 连接超时排查

`[TCP] dial <节点或 DIRECT> ... i/o timeout` 表示该次出站连接未在期限内建立；`DIRECT` 是路由结果，不能仅凭超时认定 VPN 回环或真实 IP 泄漏。应保留完整脱敏行，区分业务目标与错误末尾实际拨号的节点地址、端口及 IPv4/IPv6。代理节点和 DIRECT 都超时时，分别检查目标可达性、底层网络、节点端口、DNS 结果与 VPN 套接字绕过路径，不能只据一条日志关闭 IPv6 或改成直连。当前 Go 出站钩子同时覆盖代理和 DIRECT，VPN 宿主在建立接口前注册 `protect(fd)`；真实网络结论仍需设备日志或隔离环境验证。
