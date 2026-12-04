# GitHub Actions 缓存容量与耗时

[缓存范围与保留规则](cache-coverage.md) · [工作流索引](../workflows.md)

## 当前上限与保留预算

维护者授权在 **5 美元/月**的 Actions 预算内为缓存换代留出空间。2026-11-28 通过 GitHub API 将仓库 `max_cache_size_gb` 从 34 提高到 **38 GB**，已读回确认。GitHub 每仓库含 10 GB 缓存，超额每 GB 月 0.07 美元；账户预算还需计入适用的其他 Actions 用量。见 [GitHub 仓库缓存设置](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/enabling-features-for-your-repository/managing-github-actions-settings-for-a-repository)及[缓存计费](https://docs.github.com/en/billing/concepts/product-billing/github-actions)。

缓存按每小时占用峰值累计。以 30 天、720 小时计算，费用为 `Σ max(每小时峰值 GB − 10, 0) × 0.07 ÷ 720`。38 GB 整月占满约 **1.96 美元**；短于一小时也按该小时峰值计，跨两个计费小时可能同时计入。GitHub 计费中的 GB 为 2³⁰ 字节，与日志中的 GiB 相同。账户总费用以账单为准。

## 近期 CI 耗时依据

按[近期记录上限](../structure-review.md#近期记录上限)只保留最近 **5 个已审计的 CI 运行**，同一运行的重试合并，按运行编号倒序更新。

| CI | 实际缓存结果 |
| --- | --- |
| [CI 47151202329](https://github.com/Fu021/Clash-of-Rust/actions/runs/47151202329) | `90117e78` 13/13。Linux x64 与 ARM64 均重建容器和 Rust 对象，作业分别耗时 11:30 和 12:29，未恢复或保存跨运行缓存。Windows ARM64、Android ARM64 新缓存入库，macOS 两架构、Android x64 与 ARMv7、三组 Go 和 Maven 复用。Windows x64 恢复成功，新键预留失败，已有条目仍可用。预算淘汰两条旧代，16.93 → 15.20 GiB，剩 11 条均为 `main`，常规 Linux CI 零条。 |
| [CI 47140330799](https://github.com/Fu021/Clash-of-Rust/actions/runs/47140330799) | `0dbcc299` 全冷。八个平台通过，macOS ARM64 未分配 runner。预算只读，`main` 仍为 15 条、26.16 GiB，条目 ID 一致。 |
| [CI 47136333372](https://github.com/Fu021/Clash-of-Rust/actions/runs/47136333372) | `0dbcc299` 常规 13/13。各平台恢复兼容 Rust 缓存，Windows x64 在 5,217,021,634 字节归档开始上传时触发 8 分钟保存上限，其余 Rust 复用已有条目。Maven、三组 Go 和两套镜像复用。移除三条旧 Android Rust 缓存，29.16 → 26.16 GiB。 |
| [CI 47135132215](https://github.com/Fu021/Clash-of-Rust/actions/runs/47135132215) | `1a6102cb` 共同输入与网站验证失败，平台和 Maven 作业跳过。预算作业完成。 |
| [CI 47121402321](https://github.com/Fu021/Clash-of-Rust/actions/runs/47121402321) | `2584ad6e` 13/13。九组 Rust 入库，macOS Intel 4,772,694,605 字节，Android x64 1,178,063,564 字节。三组 Go 和两套镜像命中，Maven 重建并入库。删除五条，34.21 → 26.01 GiB，剩 15 条均为 `main`。无保存失败或超时。 |

### 2026-12-03 全平台冷构建

只保留最近 **1 组**可复现的耗时对照。`0dbcc299` 的常规 CI `47136333372` 与冷构建 `47140330799` 使用相同的锁定依赖、Geo 数据和 Linux 构建镜像输入。作业耗时从启动到完成，包含适用的测试与打包。冷构建整轮耗时 27 分 37 秒，Android ARMv7 最晚完成平台作业。macOS ARM64 未分配到 runner，按维护者决定保留缓存且未复跑。

| 目标 | 常规作业 | 冷构建作业 | 冷构建编译步骤 |
| --- | ---: | ---: | ---: |
| macOS Intel | 8:26 | 22:43 | 17:44 |
| macOS ARM64 | 3:52 | 未执行 | — |
| Windows x64 | 16:46（含 8:00 缓存保存超时） | 19:25 | 15:26 |
| Windows ARM64 | 11:55 | 16:18 | 11:52 |
| Linux x64 | 7:54 | 18:06 | 10:05 |
| Linux ARM64 | 6:07 | 13:15 | 8:23 |
| Android x64 | 9:26 | 20:25 | 13:28 |
| Android ARMv7 | 4:57 | 20:54 | 19:38 |
| Android ARM64 | 4:24 | 12:12 | 10:30 |
| 共享 Android Maven | 0:20 | 4:19 | — |

冷构建仍从本轮 Maven 附件向三个 Android ABI 分发依赖。Linux x64 与 ARM64 镜像分别用 3:12 和 0:38 构建，常规命中时分别为 0:31 和 0:23。本轮同时关闭了多类缓存，单类缓存对整轮耗时的影响需单独验证。
