# GitHub Actions 缓存容量与耗时

[缓存范围与保留规则](cache-coverage.md) · [工作流索引](../workflows.md)

## 当前上限与保留预算

维护者授权在 **5 美元/月**的 Actions 预算内为缓存换代留出空间。2026-11-28 通过 GitHub API 将仓库 `max_cache_size_gb` 从 34 提高到 **38 GB**，已读回确认。GitHub 每仓库含 10 GB 缓存，超额每 GB 月 0.07 美元；账户预算还需计入适用的其他 Actions 用量。见 [GitHub 仓库缓存设置](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/enabling-features-for-your-repository/managing-github-actions-settings-for-a-repository)及[缓存计费](https://docs.github.com/en/billing/concepts/product-billing/github-actions)。

缓存按每小时占用峰值累计。以 30 天、720 小时计算，费用为 `Σ max(每小时峰值 GB − 10, 0) × 0.07 ÷ 720`。38 GB 整月占满约 **1.96 美元**；短于一小时也按该小时峰值计，跨两个计费小时可能同时计入。GitHub 计费中的 GB 为 2³⁰ 字节，与日志中的 GiB 相同。账户总费用以账单为准。

## 近期 CI 耗时依据

按[近期记录上限](../structure-review.md#近期记录上限)只保留最近 **5 个已审计的 CI 运行**，同一运行的重试合并，按运行编号倒序更新。

| CI | 实际缓存结果 |
| --- | --- |
| [CI 47666175412](https://github.com/Fu021/Clash-of-Rust/actions/runs/47666175412) | `d5c13ea0` 13/13。Windows、macOS 两架构及 Android 三 ABI 的 Rust 缓存均精确命中，Android 三组 Go 和 Maven 均复用；常规 Linux CI 按策略跳过。[同提交内存基准](https://github.com/Fu021/Clash-of-Rust/actions/runs/47666287682)精确命中 Linux x64 release 缓存。两轮预算均移除零项，12 条、18.03 GiB，全部属于 `main`。无缓存保存失败或超时。 |
| [CI 47662140419](https://github.com/Fu021/Clash-of-Rust/actions/runs/47662140419) | `8005656d` 13/13。Windows 两架构、macOS 两架构、Android 三 ABI 的 Rust、三组 Android Go 及 Maven 全部命中复用，常规 Linux CI 按策略跳过。[同提交内存基准](https://github.com/Fu021/Clash-of-Rust/actions/runs/47662215095)命中 Linux x64 release 缓存。两轮预算均移除零项，12 条、18.03 GiB，全部属于 `main`。无缓存保存失败或超时。 |
| [CI 47656980658](https://github.com/Fu021/Clash-of-Rust/actions/runs/47656980658) | `51257673` 13/13。Windows 两架构、macOS 两架构及 Android 三 ABI 的 Rust 缓存恢复了兼容基线，随后七个新键全部入库。Maven 新键入库，三组 Android Go 命中，常规 Linux CI 按策略跳过。[同提交内存基准](https://github.com/Fu021/Clash-of-Rust/actions/runs/47656980238)命中 Linux x64 release 缓存。预算作业清理七条旧代，33.54 → 18.03 GiB，剩 12 条均属 `main`。无缓存保存失败或超时。 |
| [CI 47647687697](https://github.com/Fu021/Clash-of-Rust/actions/runs/47647687697) | `fb47ddec` 13/13。Windows x64、macOS 双架构和 Android 三 ABI 的 Rust 新键均上传完毕并入库，Windows x64 新键为 5.11 GiB。Windows ARM64、三组 Go 和 Maven 复用，常规 Linux CI 按策略跳过。[同提交内存基准](https://github.com/Fu021/Clash-of-Rust/actions/runs/47647732284)精确命中 0.56 GiB 的 Linux x64 release 缓存。两轮预算作业共淘汰六条旧代，最终 12 条、16.93 GiB，均属 `main`。无预留失败或保存超时。 |
| [CI 47644670539](https://github.com/Fu021/Clash-of-Rust/actions/runs/47644670539) | `1b3ce787` 13/13。macOS 两架构和 Android 三 ABI 的 Rust 新缓存入库。Windows x64 恢复兼容缓存，新键在归档阶段触及 8 分钟上限，未入库，旧条目仍可用。Windows ARM64、三组 Go 和 Maven 复用，常规 Linux CI 按策略跳过。两轮预算作业合计淘汰五条旧代，最终 12 条、16.93 GiB，全部属于 `main`。其中 [Memory Benchmark 47644699260](https://github.com/Fu021/Clash-of-Rust/actions/runs/47644699260) 保存 Linux x64 release 缓存 0.56 GiB，独立于常规 Linux CI。 |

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
