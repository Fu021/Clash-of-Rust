# 客户端主题与 Slint 扩展评估

[界面设计与审阅](ui-design.md) · [Slint 组件](../crates/client-ui/README.md)

本文记录桌面与 Android 的内置外观、纯数据主题包和 Slint 运行时扩展的可行性。需要扩展界面功能时，先为具体场景设计由宿主绘制的区域。

## 当前架构

- 桌面和 Android 固定使用 Slint 1.19.1。桌面窗口子进程（`clash-desktop-ui`）使用 Winit 后端，默认采用软件渲染器并在设置中提供可选的 FemtoVG GPU 硬件加速（驱动不支持或初始化失败时自动回退软件渲染）；常驻宿主进程不链接 GPU 渲染器。Android 用本地兼容补丁维护的 Activity 后端和 Skia OpenGL。两端分别在构建时编译 Slint 入口，产品依赖未包含运行时解释器。见[版本声明](../Cargo.toml)、[桌面界面依赖](../apps/desktop-ui/Cargo.toml)、[Android 依赖](../apps/android/native/Cargo.toml)、[桌面构建](../crates/client-ui/build.rs)和 [Android 构建](../apps/android/native/build.rs)。
- 两端共用 [`Theme` 和 `AccentPalette`](../crates/client-ui/ui/theme/palette.slint)中的背景、卡片、边框、文字、强调色、状态色和字号。图标多为随包 SVG，经 `colorize` 适配当前主题。布局、图标资源选择及少量直接指定的颜色仍分布在控件中，换主题时需复核这些位置。
- [设置](../crates/client-core/src/config/mod.rs)保存跟随系统、浅色或深色，以及独立的强调色和字号。原有配置通过 `theme_mode: None` 保留旧深浅偏好。桌面[宿主](../apps/desktop/src/application/presentation.rs)与[窗口进程](../apps/desktop-ui/src/process.rs)通过界面快照同步外观，Android 由[原生宿主](../apps/android/native/src/android.rs)更新共用 `Theme`。新选项可沿用各端外观保存入口。首期范围为桌面 GUI 和 Android，TUI 是否复用色板可独立决定，CLI 保持现有输出语义。

## 四种方案

| 方案 | 平台与宿主接口 | 内存、卸载与维护 |
| --- | --- | --- |
| 内置主题 | 桌面和 Android 共用深浅色板，正式入口仍走各自已有渲染器。宿主只保存主题标识并传给 `Theme`。 | 随包增加少量色值和静态资源。退出主题时恢复默认样式，离开页面或关闭窗口后释放其装饰引用。主题更新随客户端发行。 |
| 用户主题包 | 由应用读取版本化清单和固定图片槽位，现有 Slint 组件渲染语义色板和装饰。见[主题包](#主题包)。 | 只加载当前主题的图像。导入校验失败保留当前主题，移除后回退到设备原有外观设置。格式兼容、资源上限、文字对比度和错误提示由应用维护。 |
| 受限界面扩展 | 宿主提供固定的卡片区域和少量组件，例如用脱敏的连接计数渲染一张只读卡片。扩展声明内容和动作标识，由宿主决定是否提供。现有 Slint 控件可直接渲染。 | 按可见页面创建，离开后释放模型、资源和订阅。需要维护组件约定、版本兼容和移除行为。若允许作者提供 `.slint`，还需单独验证解释器、嵌入、输入及隔离。 |
| 通用插件 | 需要项目自行提供可执行逻辑的运行环境、版本化宿主 API 和权限隔离。桌面与 Android 的平台约束、分发与生命周期都需单独验证。 | 运行时会增加包体与启动成本，停用必须能中止运行、撤销回调和释放状态。还需维护能力审批、更新兼容与诊断。等有明确用例并验证隔离与开销后再评估。 |

## 内置外观实现

1. [共享外观选择](../crates/client-core/src/config/appearance.rs)从本地日期、保存在设置中的风格和已应用的覆写原文解析当前外观。旧设置自动兼容。桌面和 Android 沿用原来的设置事务与界面快照。
2. [共用色板](../crates/client-ui/ui/theme/palette.slint)提供页面、导航、卡片和主操作所需的刷色。极夜邮局按官网的连续夜色、铜金边缘和铜红主操作渲染。雪村邮路、火漆开关、邮票齿孔与信封边饰进入[共用组件](../crates/client-ui/ui/theme/postal.slint)和实际页面。现有操作、焦点、状态与通知由原组件持有。窄屏及大字号按现有布局规则重排。
3. 让宿主使用已有前台更新时序判断外观。只为可见页面实例化装饰，无需新增驻留任务。桌面关窗继续释放整个窗口进程。官网由浏览器按本地日期切换静态外观，结束时恢复原昼夜偏好，客户端与网站的起止日需要一起检查。无脚本时使用既有网站外观。
4. 品牌素材见[共享外观素材](../resources/appearance/README.md)。日常猫标使用高分辨率纯色底稿生成各平台成品，节日猫标由主题包提供给客户端。分别在客户端 22/28px 及官网 30px 核对帽子、眼睛和轮廓，系统启动器和托盘使用日常成品。

按概念稿统一各端插画的色温、比例和纹理，从正式页面复查构图。官网铁路图为既有三路分流标牌留出位置，并为窄屏提供独立裁切；内页插画及页尾猫标随节日外观切换。客户端将同一套雪景用于首页与侧栏，正文保持现有信息层级。官网的 GUI/TUI 画面始终对应公开正式版，GUI 的浅深色缩略图与放大链接仍按昼夜主题切换。

首年节日窗口为设备本地时间 2026 年 12 月 20 日 00:00 到 12 月 27 日 00:00，包含起点，排除终点。窗口开始前，可通过已启用并保存的全局覆写首行通用预览指令（如 `# COR: PREVIEW christmas` 或 `# COR: PREVIEW all`）本地解锁预览，修改草稿或停用全局覆写时不生效；官网控制台可使用 `corPreview("christmas")` 开启预览、`corPreview()` 退出。到起点后无须预览即可选择，自动档在终点退出节日外观，用户显式选择跨重启继续保留。

「设置 → 外观 → 外观主题」进入共用的 [主题管理页](../crates/client-ui/ui/components/theme-manager.slint)。解锁前「跟随系统」跟随系统明暗；解锁后同一选项显示为「跟随系统与节日」，在节日窗口内自动应用节日外观。浅色和深色固定使用所选的日常外观。解锁后可以手动选择固定夜色的圣诞主题。强调色与字号仍在设置中调节。

## 主题包

在主题管理页导入 `.cor-theme` 文件，成功后立即应用并跨启动保持。客户端保留一个导入槽位。可以切回内置主题并保留该包，再点它的首页预览卡重新启用。替换会更新该槽位，删除会清除客户端副本并恢复最近选择的内置主题。原始文件留在用户选择的位置。「导出 Agent 提示词」保存[格式与制作说明](../resources/appearance/agent-theme-prompt.md)，可将文件和设计要求一起交给 Agent。

[极夜邮局示例包](../resources/appearance/examples/north-pole.cor-theme)约 346 KiB，内含 `theme.json` 和猫标、字标、雪景、松枝、邮戳五份 SVG。主题包管理随内置日期外观一起解锁，验证时可沿用既有覆写预览。日期和覆写预览通过同一个读取器加载此包。火漆、票据齿孔、布局、安全区、焦点和告警由已编译组件控制，官网仍使用自己的素材和域名入口。

[共用读取器](../crates/client-core/src/config/theme_pack.rs)只接受六个固定 ZIP 条目。压缩包上限 2 MiB，解压总量上限 3 MiB。读取器验证清单版本、色板对比、SVG 元素和属性，并限制节点数、路径复杂度和最终像素大小。脚本、CSS、Slint 标记、文件链接、外部资源与嵌入图片均不在格式内。SVG 经过校验后栅格化至固定图像槽位，导入成功时原子替换一份本地归档。导入失败保留当前外观。停用的包只保留已校验色板和至多 175 × 67 像素的插画预览，重新启用后加载完整素材。替换、移除和关闭窗口时释放不用的引用。

## Slint 能力与权限边界

- **已支持运行时加载。** `slint-interpreter` 1.19.1 能通过 `Compiler::build_from_source` 或 `build_from_path` 编译标记，取出导出的组件并创建实例。Rust 宿主可读写声明为公开的属性、传入模型并注册回调。组件使用自身的属性和导出全局对象，需由项目显式传入可见数据和可调用操作。[解释器编译器](https://docs.rs/slint-interpreter/1.19.1/slint_interpreter/struct.Compiler.html) · [组件实例](https://docs.rs/slint-interpreter/1.19.1/slint_interpreter/struct.ComponentInstance.html)
- **在现有界面内动态嵌入仍是实验能力。** `ComponentContainer` 和 `component-factory` 在 1.19.1 需要启用 `component-container` 实验特性，解释器的 `create_embedded` 属于内部接口。独立窗口和嵌入产品界面是两种实例化路径，后者还要处理布局、输入和生命周期。若只需要在现有页面插入有限控件，由宿主渲染结构化描述可避开该接口。[上游嵌入讨论](https://github.com/slint-ui/slint/issues/2390) · [1.19.1 解释器源码](https://docs.rs/crate/slint-interpreter/1.19.1/source/api.rs)
- **不注册业务回调仍需限制资源访问。** `set_file_loader` 是导入回调，返回 `None` 会继续使用默认文件系统查找。1.19.1 的编译和运行路径还涉及本地图片、字体资源和定时器。Slint 的 `Platform.open-url` 可在支持它的后端交给系统打开网址。单独限制导入或移除业务回调无法覆盖这些路径。[导入接口](https://docs.rs/slint-interpreter/1.19.1/slint_interpreter/struct.Compiler.html#method.set_file_loader) · [资源处理源码](https://docs.rs/crate/slint-interpreter/1.19.1/source/eval.rs) · [平台操作](https://docs.slint.dev/latest/docs/slint/reference/platform/) · [定时器](https://docs.slint.dev/latest/docs/slint/reference/timer/)
- **动态加载依赖各自的宿主接口。** 网页浏览器会执行动态加载的 JS，并提供 DOM 等页面接口。Slint 标记有自己的绑定、函数和回调。Slint 1.19 的 ES 模块支持供 Node.js 等 JS 宿主接入 Slint。当前 Rust 客户端要支持脚本，须自行提供执行环境和宿主接口。[HTML 脚本处理模型](https://html.spec.whatwg.org/multipage/webappapis.html#script-processing-model) · [Slint 1.19 发布说明](https://slint.dev/blog/slint-1.19-released)

受限界面扩展只接收经过明确允许的脱敏界面数据和有限动作。订阅 YAML、控制器密钥、配置写入、原始网络请求、文件路径、后台进程及系统授权均不应作为扩展接口。未来如允许用户编写可执行逻辑，需要验证应用进程以外的隔离、资源限额和停用恢复，尤其是 Android 未必能复用桌面进程模型。

## 验证边界

已核对产品依赖、外观设置调用链、上游 1.19.1 文档及本地同版源码。用现有 Slint Viewer 1.19.1 的 `--check` 在标准输入编译了两个独立样例。普通颜色属性编译通过，动态组件容器默认明确报实验特性错误，仅在显式开启该特性后静态通过。

每个新外观对照同一构建的默认风格，检查首开、反复切换和关窗驻留的 PSS。Android 另外检查前后台切换及纹理驻留。视觉验收包含桌面最小尺寸、Android 手机和平板、中英文、深浅色、大字号、焦点和各级提示，再核对保护期间切换和升级时恢复偏好。涉及日历时检查两端的起止日与恢复前台；涉及用户导入时检查损坏文件、超限输入、未知格式版本、移除回退和多轮导入后的内存趋势。解释器嵌入、用户插件隔离以及移动端运行时开销仍待验证。
