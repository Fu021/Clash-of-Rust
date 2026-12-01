# 客户端主题与 Slint 扩展评估

[界面设计与审阅](ui-design.md) · [Slint 组件](../crates/client-ui/README.md)

建议先在桌面和 Android 设置中增加独立的「主题风格」选项，以手动开启的圣诞主题验证同一套配色可以复用。社区分享有实际需求时，再开放纯数据配色导入。若用户需要增加界面功能，先为具体场景设计由宿主绘制的扩展区域。本文是方案评估。

## 当前架构

- 桌面和 Android 固定使用 Slint 1.19.1。桌面用 Winit 和软件渲染器，Android 用本地兼容补丁维护的 Activity 后端和 Skia OpenGL。两端分别在构建时编译 Slint 入口，产品依赖未包含运行时解释器。见[版本声明](../Cargo.toml)、[Android 依赖](../apps/android/native/Cargo.toml)、[桌面构建](../crates/client-ui/build.rs)和 [Android 构建](../apps/android/native/build.rs)。
- 两端共用 [`Theme` 和 `AccentPalette`](../crates/client-ui/ui/theme/palette.slint)中的背景、卡片、边框、文字、强调色、状态色和字号。图标多为随包 SVG，经 `colorize` 适配当前主题。布局、图标资源选择及少量直接指定的颜色仍分布在控件中，换主题时需复核这些位置。
- [设置](../crates/client-core/src/config/mod.rs)保存跟随系统、浅色或深色，以及独立的强调色和字号。原有配置通过 `theme_mode: None` 保留旧深浅偏好。桌面[宿主](../apps/desktop/src/application/presentation.rs)与[窗口进程](../apps/desktop-ui/src/process.rs)通过界面快照同步外观，Android 由[原生宿主](../apps/android/native/src/android.rs)更新共用 `Theme`。新选项可沿用各端外观保存入口。首期范围为桌面 GUI 和 Android，TUI 是否复用色板可独立决定，CLI 保持现有输出语义。

## 四种方案

| 方案 | 平台与宿主接口 | 内存、卸载与维护 |
| --- | --- | --- |
| 内置主题 | 桌面和 Android 共用深浅色板，正式入口仍走各自已有渲染器。宿主只保存主题标识并传给 `Theme`。 | 随包增加少量色值和静态资源。退出主题时恢复默认样式，离开页面或关闭窗口后释放其装饰引用。主题更新随客户端发行。 |
| 用户主题包 | 由应用解析带版本号的 JSON，只接受允许的颜色字段，由现有 Slint 组件渲染。首版可仅提供配色，后续有需求再开放指定插画位置。 | 只加载当前启用的色板。导入校验失败保留当前主题，删除启用中的主题时回退到内置默认。格式兼容、上限、文字对比度和错误提示由应用维护。 |
| 受限界面扩展 | 宿主提供固定的卡片区域和少量组件，例如用脱敏的连接计数渲染一张只读卡片。扩展声明内容和动作标识，由宿主决定是否提供。现有 Slint 控件可直接渲染。 | 按可见页面创建，离开后释放模型、资源和订阅。需要维护组件约定、版本兼容和移除行为。若允许作者提供 `.slint`，还需单独验证解释器、嵌入、输入及隔离。 |
| 通用插件 | 需要项目自行提供可执行逻辑的运行环境、版本化宿主 API 和权限隔离。桌面与 Android 的平台约束、分发与生命周期都需单独验证。 | 运行时会增加包体与启动成本，停用必须能中止运行、撤销回调和释放状态。还需维护能力审批、更新兼容与诊断。等有明确用例并验证隔离与开销后再评估。 |

## 圣诞主题的最小方案

1. 在外观设置加「主题风格」，首期提供「默认」和「圣诞」，默认选中「默认」。风格与系统深浅色、强调色、字号分别保存。旧配置缺少风格字段时使用默认，跟随系统时自动在所选风格的深浅两套配色之间切换。
2. 只替换 `Theme` 的背景、侧栏和卡片等中性色。浅色用暖白和浅杉绿，深色用墨绿和石墨色，界面继续使用用户选择的强调色。错误、警告、成功、代理和保护状态保留原语义和对比度。在首页一角放一处静态装饰，导航图标、托盘图标及应用标识复用现有资源。手机空间不足时省去装饰。
3. 用现有外观设置保存及刷新路线应用风格。只在对应页面展示时使用装饰资源，不设日历切换、常驻动效或后台轮询。切换失败或保存失败时保留原主题，可通过原入口回到默认。

## Slint 能力与权限边界

- **已支持运行时加载。** `slint-interpreter` 1.19.1 能通过 `Compiler::build_from_source` 或 `build_from_path` 编译标记，取出导出的组件并创建实例。Rust 宿主可读写声明为公开的属性、传入模型并注册回调。组件使用自身的属性和导出全局对象，需由项目显式传入可见数据和可调用操作。[解释器编译器](https://docs.rs/slint-interpreter/1.19.1/slint_interpreter/struct.Compiler.html) · [组件实例](https://docs.rs/slint-interpreter/1.19.1/slint_interpreter/struct.ComponentInstance.html)
- **在现有界面内动态嵌入仍是实验能力。** `ComponentContainer` 和 `component-factory` 在 1.19.1 需要启用 `component-container` 实验特性，解释器的 `create_embedded` 属于内部接口。独立窗口和嵌入产品界面是两种实例化路径，后者还要处理布局、输入和生命周期。若只需要在现有页面插入有限控件，由宿主渲染结构化描述可避开该接口。[上游嵌入讨论](https://github.com/slint-ui/slint/issues/2390) · [1.19.1 解释器源码](https://docs.rs/crate/slint-interpreter/1.19.1/source/api.rs)
- **不注册业务回调仍需限制资源访问。** `set_file_loader` 是导入回调，返回 `None` 会继续使用默认文件系统查找。1.19.1 的编译和运行路径还涉及本地图片、字体资源和定时器。Slint 的 `Platform.open-url` 可在支持它的后端交给系统打开网址。单独限制导入或移除业务回调无法覆盖这些路径。[导入接口](https://docs.rs/slint-interpreter/1.19.1/slint_interpreter/struct.Compiler.html#method.set_file_loader) · [资源处理源码](https://docs.rs/crate/slint-interpreter/1.19.1/source/eval.rs) · [平台操作](https://docs.slint.dev/latest/docs/slint/reference/platform/) · [定时器](https://docs.slint.dev/latest/docs/slint/reference/timer/)
- **动态加载依赖各自的宿主接口。** 网页浏览器会执行动态加载的 JS，并提供 DOM 等页面接口。Slint 标记有自己的绑定、函数和回调。Slint 1.19 的 ES 模块支持供 Node.js 等 JS 宿主接入 Slint。当前 Rust 客户端要支持脚本，须自行提供执行环境和宿主接口。[HTML 脚本处理模型](https://html.spec.whatwg.org/multipage/webappapis.html#script-processing-model) · [Slint 1.19 发布说明](https://slint.dev/blog/slint-1.19-released)

主题导入可先只读用户主动选择的单份 JSON。宿主校验格式版本、字段、颜色和大小，主题本身只提供颜色值。若以后引入图片，由宿主核对来源、格式、尺寸与解码大小，再把图像传给 Slint。扩展初期只接收经过明确允许的脱敏界面数据和有限动作。订阅 YAML、控制器密钥、配置写入、原始网络请求、文件路径、后台进程及系统授权均不应作为扩展接口。未来如允许用户编写可执行逻辑，需要验证应用进程以外的隔离、资源限额和停用恢复，尤其是 Android 未必能复用桌面进程模型。

## 验证边界

已核对产品依赖、外观设置调用链、上游 1.19.1 文档及本地同版源码。用现有 Slint Viewer 1.19.1 的 `--check` 在标准输入编译了两个独立样例。普通颜色属性编译通过，动态组件容器默认明确报实验特性错误，仅在显式开启该特性后静态通过。

后续如获准实现内置主题，比较同一构建中默认与圣诞风格的窗口首开、反复切换和关窗驻留 PSS。Android 另外验证前后台切换后的应用进程及纹理驻留。视觉验收覆盖桌面最小尺寸、Android 手机和 Pad、中英文、深浅色、大字号、焦点与各级提示，并检查保护期间切换外观及升级后恢复偏好。若开放用户导入，再验证损坏文件、超限输入、未知格式版本、移除回退和多轮导入后的内存趋势。现阶段未测产品界面内嵌、真机兼容、隔离有效性或新增开销。
