# 共享外观素材

[官网维护](../../website/README.md#内容与设计) · [客户端外观](../../docs/ui-theme-extensions.md)

极夜邮局使用同一套雪夜铁路像素插画、纯色猫标和邮局字标。官网构建从这里复制所需文件，客户端从 [SVG 示例主题包](examples/north-pole.cor-theme) 读取配色和五份插画。日常猫标从 [`icon-concepts`](../icon-concepts) 的透明纯色底稿生成。运行 `python3 -B scripts/prepare-assets.py icons` 即可同步 Windows ICO、桌面及 Android PNG，以及应用、系统代理和 TUN 托盘用的 RGBA。官网构建直接复用日常 `app.png`。

系统代理和 TUN 托盘只读取 `system.rgba` 和 `tun.rgba`。日常猫标与节日配图由官网构建复制到输出目录，源文件统一在 `resources/` 维护。

| 素材 | 设计与来源 |
| --- | --- |
| `cat-winter.png` | 以[高清猫标](../icon-concepts/app-blue-transparent.png)为底稿，用 OpenAI 图像生成工具绘制加大的红白帽子。猫身为纯蓝，帽子盖住画面左耳，右耳完整。透明 PNG 为 256 × 256。 |
| `wordmark-winter.webp` | 使用 OpenAI 图像生成工具绘制雪沿、暖白字形和松枝，把 `Clash of Rust` 中的小写 `f` 画成保留横画的拐杖糖。官网使用 960 × 189 透明 WebP。 |
| `winter-post*.webp` | 节日邮路概念稿的雪夜铁路首屏，提供桌面、缩略图及手机构图。 |
| `winter-{start,manual,terminal,guide,tools,station,versions}*.webp` | 使用 OpenAI 图像生成工具参考[网站原插画](../../website/src/art/README.md)制作雪夜版。每张包含完整图和同源手机缩略图。 |
| `winter-home-compact.png`、`postmark.svg` | 官网使用的雪村和邮戳。雪村取自极夜邮局概念稿。 |
| `examples/north-pole.cor-theme` | 客户端的邮局色板、像素插画轮廓、猫标与字标轮廓、松枝和邮戳，可直接导入，也可解压查看 SVG 和清单源文件。重新打包时仅写入实际文件条目，参见[制作提示词](agent-theme-prompt.md)。 |

品牌图保留透明边缘。复用前在实际显示比例检查帽子、字形和背景对比，插画裁切要保留画面主体。
