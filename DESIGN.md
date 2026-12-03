# Clash of Rust 设计基线

[界面设计与审阅](docs/ui-design.md) · [Slint 组件](crates/client-ui/README.md) · [官网设计与维护](website/README.md#内容与设计)

Clash of Rust 的核心任务是连接、选线、导入订阅和排查流量去向。界面优先让用户看到当前状态、找到可用操作，并在需要时展开完整信息。

## 主参考

采用 Linear 的层级和对齐方法作为主参考。参考文件为 VoltAgent `awesome-design-md` 的 Linear 分析，格式版本 `alpha`，固定于修订 `e06a96660396d741d0c106c8972172254dafbdc2`。[参考文件](https://github.com/VoltAgent/awesome-design-md/blob/e06a96660396d741d0c106c8972172254dafbdc2/design-md/linear.app/DESIGN.md)

各页沿同一对齐线组织侧栏、页头、工具栏、内容和详情。用表面明度、细分隔线和间距体现层级，当前选中、键盘焦点和主要操作分别有清楚的视觉反馈。桌面与平板按空间展开列表或详情，手机沿相同的内容优先级逐项显示。[Linear 应用设计说明](https://linear.app/now/how-we-redesigned-the-linear-ui)

## 项目视觉与组件

- 客户端使用暖中性底、陶土默认强调色、已有独立状态色和随包字体。浅色、深色与内置外观共用语义变量。画布、侧栏、表面、边框和文字由 [Slint 色板](crates/client-ui/ui/theme/palette.slint)管理。
- 关键操作使用主按钮。列表内同类操作与次要操作使用较低强调的状态。当前选择、键盘焦点、悬停、禁用和错误在各自组件中表达。小号按钮文字的配色按 [WCAG 普通文字 4.5:1](https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html) 检查。
- 代理与订阅共用工具栏的对齐和按钮层级。连接、规则和日志保持可纵向扫读的列表，详细字段进入详情。移动端常规触控区至少 48px，长文字与增大字号时以换行或降列组织内容。平板系统栏避让作用于内容，框架背景和分隔线连续贯通。
- 官网使用蓝猫、像素铁路、本项目字标与既有字体。下载入口、入门路径、教程目录和真实软件画面承担导航和说明，品牌插画与正文各有足够空间。网站颜色和排版由 [CSS 变量](website/src/site.css)管理。
- 官网首页保留内存区底部与终端区上下缘的像素抖动过渡，延续像素铁路插画的视觉风格。具体区块布局见[官网设计与维护](website/README.md#内容与设计)。
- 终端界面以清晰的选中行、上下文操作提示和键盘路径表达同样的交互层级。

界面改动使用真实组件或浏览器渲染，代表场景优先看桌面浅深色、窄屏大字号、平板安全区及官网双语布局。详细尺寸、交互与检阅方法见[界面设计与审阅](docs/ui-design.md)。
