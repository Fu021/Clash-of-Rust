# GitHub Actions 缓存容量与耗时

[缓存范围与保留规则](cache-coverage.md) · [工作流索引](../workflows.md)

## 当前上限与保留预算

维护者授权在 **5 美元/月**的 Actions 预算内为缓存换代留出空间。2026-11-28 通过 GitHub API 将仓库 `max_cache_size_gb` 从 34 提高到 **38 GB**，已读回确认。GitHub 每仓库含 10 GB 缓存，超额每 GB 月 0.07 美元；账户预算还需计入适用的其他 Actions 用量。见 [GitHub 仓库缓存设置](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/enabling-features-for-your-repository/managing-github-actions-settings-for-a-repository)及[缓存计费](https://docs.github.com/en/billing/concepts/product-billing/github-actions)。

缓存按每小时占用峰值累计，不按配置上限包月。以 30 天、720 小时计算，费用为 `Σ max(每小时峰值 GB − 10, 0) × 0.07 ÷ 720`。38 GB 整月占满约 **1.96 美元**；短于一小时也按该小时峰值计，跨两个计费小时可能同时计入。这只是缓存费估算，账户总费用以账单为准。

精简矩阵的 [CI 44712218319](https://github.com/Fu021/Clash-of-Rust/actions/runs/44712218319) 收尾从 22.40 降到 17.25 GiB；更早的多平台同时换代峰值曾达到 31.85 GiB。GitHub 计费中的 GB 定义为 2³⁰ 字节，与日志和脚本使用的 GiB 相同。继续观察缓存逐出、恢复耗时和账单，容量增加不能代替浪费排查。

## 近期 CI 耗时依据

提交 `107ddd2` 的冷 CI `43401803549` 从空缓存开始，耗时 35 分 41 秒；同提交暖 CI `43406564916` 耗时 17 分 31 秒。两轮共 12 项均通过。下表合计 Rust 缓存恢复、平台编译与测试、保存各步骤，Android 也包含 Go 和 APK 打包。runner 及排队条件会影响实测。

| 目标 | 冷填充 | 暖恢复 |
| --- | ---: | ---: |
| Windows x64 | 11 分 43 秒 | 1 分 14 秒 |
| Windows ARM64 | 11 分 32 秒 | 6 分 33 秒 |
| macOS Intel | 21 分 12 秒 | 4 分 18 秒 |
| macOS ARM64 | 12 分 11 秒 | 1 分 21 秒 |
| Linux x64 | 7 分 5 秒 | 30 秒 |
| Linux ARM64 | 7 分 19 秒 | 25 秒 |
| Android ARM64 | 11 分 7 秒 | 3 分 3 秒 |
| Android ARMv7 | 18 分 49 秒 | 2 分 42 秒 |
| Android x64 | 10 分 15 秒 | 3 分 14 秒 |

2026-11-21 修正 Windows 保存和恢复使用的源码回执路径后，[CI 44943304678](https://github.com/Fu021/Clash-of-Rust/actions/runs/44943304678) 两个 Windows 作业均恢复了已有缓存。「编译、测试与导出」步骤 x64 从上一轮的 11 分 58 秒缩短到 33 秒，ARM64 从 9 分 38 秒缩短到 4 分 36 秒。Maven 同轮命中，仓库缓存约 9.90 GiB。早期 Maven 缓存消失的原因仍缺少服务端逐出或删除记录。

2026-11-26 更新 Slint、Go 和 Gradle 后，[CI 45759645444](https://github.com/Fu021/Clash-of-Rust/actions/runs/45759645444) 13 项通过，耗时 40 分 40 秒。六个桌面 Rust 目标、两套 Linux 构建镜像和三个 Android Go 目标恢复缓存。Android 三个 Rust 目标和 Maven 缓存未命中，均重建并保存。最长步骤是 Android x64 编译，耗时 23 分 17 秒。收尾移除 8 条旧记录，缓存由 28.38 降到 17.57 GiB，保留的 19 条均属于 `main`。

`0.7.3` 的 [CI 45766776690](https://github.com/Fu021/Clash-of-Rust/actions/runs/45766776690) 13 项通过。macOS Intel 恢复了约 2.09 GiB 的 `main` Rust 缓存，编译、测试和候选包上传通过。本轮 Rust 缓存归档在压缩时达到步骤的 5 分钟上限，保留上一份可用缓存。预算作业将缓存从 32.05 降到 18.82 GiB，移除 9 条，余下 19 条均属 `main`。清理后的只读复查显示 0 条待清理。

正式版来源 `24a1c967` 的 [CI 45783249363](https://github.com/Fu021/Clash-of-Rust/actions/runs/45783249363) 13 项通过。九份 Rust 缓存均报告 `Cache up-to-date.`，包含 macOS Intel 和 ARM64。三个 Android Go 目标、共享 Maven 和两套 Linux 构建镜像均成功复用。[Memory Benchmark 45788967631](https://github.com/Fu021/Clash-of-Rust/actions/runs/45788967631) 的 Rust 缓存同样报告 `Cache up-to-date.`。两轮预算作业均无需移除条目，基准结束后共 19 条、19.19 GiB，均属 `main`，其中一条用于内存基准。

`70bd5c55` 的 [CI 45843335474](https://github.com/Fu021/Clash-of-Rust/actions/runs/45843335474) 13 项通过。macOS Intel 将 Rust 缓存保存时限增至 12 分钟，并用新键避开无法预留的旧键。该目标上传完整的 2.30 GiB，新键已在缓存清单中；其余八个 Rust 目标报告 `Cache up-to-date.`。Android 三个 Go 目标、Maven 和 Linux 双架构构建缓存均命中。预算作业移除旧 Intel 键，保留 19 条、19.26 GiB，均属 `main`。

Windows x64 在 [CI 46154880045](https://github.com/Fu021/Clash-of-Rust/actions/runs/46154880045) 的 Rust 后置步骤达到 5 分钟时限，随后两轮分别用约 2 分 30 秒和 4 分 12 秒保存。因耗时波动，该目标的步骤时限调至 8 分钟。[CI 46169658954](https://github.com/Fu021/Clash-of-Rust/actions/runs/46169658954) 13 项通过，Windows x64 用约 4 分 15 秒上传 2.86 GiB，已在 Actions 清单中核对新条目。另七组 Rust 写入成功，Windows ARM64、Android Go 与 Maven、两套 Linux 构建镜像命中。预算作业淘汰八项旧缓存，从 39.53 GiB 收敛到 21.09 GiB，余下 15 条均属 `main`。

`50df4460` 的 [CI 46236141952](https://github.com/Fu021/Clash-of-Rust/actions/runs/46236141952) 13 项通过。八组 Rust 缓存完整上传并入库，包括 macOS Intel 的 2.62 GiB。Windows ARM64、三组 Android Go、Maven 与两套 Linux 构建镜像命中复用。预算作业移除八条旧项，从 39.58 GiB 收敛到 21.09 GiB，最终 15 条均属 `main`。

预发布来源 `ffd0ce24` 的 [CI 46244146878](https://github.com/Fu021/Clash-of-Rust/actions/runs/46244146878) 13 项通过。九份 Rust 缓存均报告 `Cache up-to-date.`，三组 Android Go、Maven 与两套 Linux 构建镜像精确命中。预算作业无需移除条目，缓存保持 15 条、22.68 GiB，全部属于 `main`。Linux x64 安装验收再次在 Ubuntu 官方归档连接超时后切换到已验签的 OSU 镜像并通过。

`a87998f8` 的 [CI 46131889672](https://github.com/Fu021/Clash-of-Rust/actions/runs/46131889672) 13 项通过。九份 Rust 新缓存写入 17.67 GiB。Go、Maven 和两套 Linux 编译镜像命中。预算作业移除 8 条旧 Rust 缓存，收尾清单保留 `main` 的 14 条、19.26 GiB，其中没有本轮恢复过的 Maven 键。预算作业的删除列表没有该键，服务端未提供消失原因。按约 19.5 GiB 常驻和 17.7 GiB 一轮写入估算，两代重叠约 37.2 GiB。38 GB 仓库上限留出换代空间，预算作业仍按 30 GiB 目标收尾。

`a49947c5` 的 [CI 46134443632](https://github.com/Fu021/Clash-of-Rust/actions/runs/46134443632) 13 项通过。八份 Rust 新缓存写入，Windows ARM64 精确命中并复用；三份 Go 与两份 Linux 编译镜像命中，Maven 重建并保留。预算作业将 36.34 GiB 收至 19.48 GiB，移除 8 条旧项；最终 15 条均属 `main`。本轮未发现缓存保存失败。

`b7ee6456` 的 [CI 46253537122](https://github.com/Fu021/Clash-of-Rust/actions/runs/46253537122) 13 项通过。八份 Rust 新缓存入库，Windows ARM64、三组 Android Go 和两套 Linux 编译镜像命中。预算作业移除 7 条旧项，从 38.20 GiB 收至 22.47 GiB，剩余 14 条均属 `main`。共享 Maven 缓存精确命中后未出现在最终清单中，预算作业的删除记录未列该键。

`0592cad7` 的 [CI 46256582734](https://github.com/Fu021/Clash-of-Rust/actions/runs/46256582734) 13 项通过。九份 Rust 缓存完整上传并入库。共享 Maven 未命中后重建并保存，三个 Android Go 目标和两套 Linux 编译镜像命中复用。预算作业移除八条旧项，从 39.27 GiB 收至 22.73 GiB，最终 15 条均属 `main`。本轮未发现缓存保存失败。

`0b39f2de` 的 [CI 46452514419](https://github.com/Fu021/Clash-of-Rust/actions/runs/46452514419) 13 项通过。八份 Rust 新缓存入库，Windows ARM64、三个 Android Go 目标和两套 Linux 构建镜像命中复用。共享 Maven 命中后再次从最终清单消失，预算作业未记录删除该键。预算作业移除六条旧 Rust 缓存，从 38.23 GiB 降至 24.04 GiB，最终 14 条均属 `main`。

`ac9b0fac` 的 [CI 46468586913](https://github.com/Fu021/Clash-of-Rust/actions/runs/46468586913) 13 项通过。macOS ARM64 首轮在分配 runner 前取消，重跑后原生安装回归通过，3.27 GiB 新缓存已入库。其他七组 Rust、Windows ARM64 和共享 Maven 也完成写入，三个 Android Go 目标与两套 Linux 构建镜像命中。两轮预算作业共移除五条旧项，最终 16 条均属 `main`，含同提交内存基准缓存，共 26.16 GiB。

`11be8e5b` 的 [CI 46482357872](https://github.com/Fu021/Clash-of-Rust/actions/runs/46482357872) 前两轮 macOS ARM64 均因容量不足未获 runner，第三轮 13 项通过。九组 Rust、三组 Android Go、Maven 和两套 Linux 构建镜像全部命中。清单条目与前一提交相同，预算作业未移除任何条目。

官网同步提交 `e716e8c6` 的 [CI 46497963097](https://github.com/Fu021/Clash-of-Rust/actions/runs/46497963097) 13 项通过。Windows ARM64 未命中，重建后上传 688,673,965 字节，新条目 `11337546337` 已入库。其余八组 Rust、三组 Android Go、Maven 和两套 Linux 构建镜像均命中复用。预算作业删除一份旧 Windows ARM64 条目，缓存从 26.80 GiB 回到 26.16 GiB，剩余 16 条均属 `main`。日志无保存错误或超时。

官网配图提交 `6ae90988` 的 [CI 46557411678](https://github.com/Fu021/Clash-of-Rust/actions/runs/46557411678) 13 项通过。Windows ARM64 未命中，日志确认完整上传 688,701,921 字节，新条目 `11352930474` 已入库。其余八组 Rust、三组 Android Go、Maven 和两套 Linux 构建镜像均命中。预算作业删除一份旧 Windows ARM64 条目，缓存从 26.80 GiB 回到 26.16 GiB，剩余 16 条均属 `main`。日志无缓存保存失败或超时。

`a66bc9ae` 的 [CI 46586768719](https://github.com/Fu021/Clash-of-Rust/actions/runs/46586768719) 13 项通过。八组 Rust 缓存完整上传并入库，共 23.21 GiB。macOS Intel 的 3,500,215,847 字节对应条目 `11361433274`。Windows ARM64、三组 Android Go 和两套 Linux 构建镜像命中复用。共享 Maven 恢复成功，收尾清单已无该条目，预算作业未记录删除该键。预算作业删除六条旧缓存，从 40.65 GiB 收至 25.44 GiB。余下 14 条均属 `main`，无缓存保存失败或超时。

`7fb6a9e8` 的 [CI 46636294490](https://github.com/Fu021/Clash-of-Rust/actions/runs/46636294490) 两套 Linux 在 TUI 验收失败，编译已完成。九组 Rust 缓存和共享 Maven 均完整上传，三个 Android Go 目标与两套 Linux 构建镜像命中。预算作业删除六条旧项，从 40.02 GiB 降至 27.38 GiB，余下 15 条属于 `main`，无缓存保存失败或超时。

`9eb1796a` 的 [CI 46642945740](https://github.com/Fu021/Clash-of-Rust/actions/runs/46642945740) 13 项通过。九组 Rust、三组 Android Go、共享 Maven 与两套 Linux 编译镜像精确命中，按策略跳过保存。预算作业未删条目，15 条均属 `main`，总计 27.38 GiB，无缓存保存失败或超时。

`89342e0b` 的 [CI 46646586430](https://github.com/Fu021/Clash-of-Rust/actions/runs/46646586430) 13 项通过。九组 Rust、三组 Android Go、共享 Maven 与两套 Linux 编译镜像精确命中，按策略跳过保存。预算作业未删条目，15 条均属 `main`，总计 27.38 GiB，无缓存保存失败或超时。

`1374bd09` 的 [CI 46674839077](https://github.com/Fu021/Clash-of-Rust/actions/runs/46674839077) 13 项通过。八组 Rust 缓存完整上传并入库，Windows ARM64 复用已有缓存；三组 Android Go、共享 Maven 和两套 Linux 编译镜像恢复成功。Android ARM64 首次恢复中途出现 `Egress is over the account limit` 警告，清理中断的下载后重试成功，限额警告的上游原因未确认。预算作业删除四条旧项，从 38.12 降至 27.17 GiB，剩余 14 条均属 `main`。Maven 恢复后未出现在最终清单，预算日志未记录删除该条；原因未知。未发现缓存保存错误或超时。

`cff152e3` 的 [CI 46682849759](https://github.com/Fu021/Clash-of-Rust/actions/runs/46682849759) 在准备 Go 源码时达到 180 秒期限而失败；平台构建、缓存恢复与保存均未开始。预算作业未删条目，14 条均属 `main`，共 27.17 GiB。

`77219fc0` 的 [CI 46686214801](https://github.com/Fu021/Clash-of-Rust/actions/runs/46686214801) 13 项通过。八组 Rust 缓存完整上传并入库，Windows ARM64 复用已有缓存；三组 Android Go 和两套 Linux 编译镜像恢复成功。Maven 未命中，重建后上传 223,987,440 字节，新条目 `11391733438` 已入库。macOS Intel 上传 3,727,432,846 字节，新条目 `11392858951` 已入库。预算作业删除四条旧项，从 36.46 降至 27.41 GiB，剩余 15 条均属 `main`；未发现缓存保存错误或超时。

`f27cf823` 的 [CI 46704232505](https://github.com/Fu021/Clash-of-Rust/actions/runs/46704232505) 13 项通过。九组 Rust 和共享 Maven 新缓存全部入库，macOS Intel 新条目 `11398910703` 为 3.68 GiB。三组 Android Go 和两套 Linux 编译镜像恢复成功。预算作业删除四条旧 Rust 缓存，从 37.76 降至 28.67 GiB，剩余 14 条均属 `main`。ARM64 编译镜像命中后未出现在清单中，预算作业未记录删除该条，原因待确认。未发现缓存保存错误或超时。

官网外观提交 `c1ea1038` 的 [CI 46821780497](https://github.com/Fu021/Clash-of-Rust/actions/runs/46821780497) 13 项通过。八组 Rust 和 Linux ARM64 编译镜像新增条目已入库，Windows ARM64、三组 Android Go 与 Linux x64 编译镜像复用。Maven 恢复成功，收尾清单中未见该条目，预算日志未记录删除，原因未确认。预算作业删除六条旧项，从 46.23 降至 28.83 GiB，最终 14 条均属 `refs/heads/main`。未发现缓存保存错误或超时。

共享资源提交 `f36cdfaf` 的 [CI 46832263691](https://github.com/Fu021/Clash-of-Rust/actions/runs/46832263691) 13 项通过。八组 Rust 与 Maven 新条目均入库，Windows ARM64、三组 Android Go 和两套 Linux 编译镜像复用。macOS Intel 上传 3,953,058,181 字节，新条目为 `11433305563`。预算作业从 38.77 降至 29.03 GiB，删除四条旧项，剩余十五条均属 `refs/heads/main`。未发现保存失败或超时。

官网背景提交 `ae855e74` 的 [CI 46842857644](https://github.com/Fu021/Clash-of-Rust/actions/runs/46842857644) 13 项通过。九组 Rust、三组 Android Go、Maven 和两套 Linux 编译镜像均恢复命中，保存步骤未重传，无保存失败或超时。预算作业删除三条旧项，从 41.78 降至 29.03 GiB，剩余十五条均属 `refs/heads/main`。

`4ec175b2` 的[扩展 CI 46872690500](https://github.com/Fu021/Clash-of-Rust/actions/runs/46872690500) 七个作业因编译或测试失败。五份桌面 Rust 缓存完成上传并入库，Windows ARM64 精确命中。Android 三个 Rust 目标在编译完成前退出，未写入新缓存。三组 Android Go、Maven 和两套 Linux 构建镜像恢复成功。预算作业删除三条旧缓存，从 41.34 降至 29.96 GiB，剩余 14 条均属 `refs/heads/main`。

`684b69cd` 的 [CI 46879773338](https://github.com/Fu021/Clash-of-Rust/actions/runs/46879773338) 12/13。Android x64 已编译，外观测试夹具在启动时被订阅校验拦截。八组 Rust 和 Maven 新条目完整入库，Windows ARM64、三组 Android Go 与两套 Linux 编译镜像复用。预算作业删除四条旧项，从 40.22 降至 30.20 GiB，剩余十五条均属 `refs/heads/main`。未发现缓存保存失败或超时。

`61778dca` 的 [CI 46886215958](https://github.com/Fu021/Clash-of-Rust/actions/runs/46886215958) 13/13。八组 Rust 新条目均入库，Windows ARM64、三组 Android Go 与两套 Linux 编译镜像复用。Maven 恢复成功，但收尾清单没有该键，预算日志也未记录删除它。预算作业移除两份旧 macOS 缓存，从 37.95 降至 30.00 GiB，剩余十四条均属 `refs/heads/main`。未发现缓存保存失败或超时。

`88f40cfa` 的 [CI 47031323954](https://github.com/Fu021/Clash-of-Rust/actions/runs/47031323954) 13/13。九组 Rust 完整上传并入库，三组 Android Go 与两套 Linux 编译镜像命中。Maven 恢复成功，收尾清单缺少该条目，原因待确认。预算作业移除六条，从 44.37 GiB 降至 28.31 GiB，剩余十四条均属 `refs/heads/main`。未发现缓存保存失败或超时。

`663415f3` 的 [CI 47047968357](https://github.com/Fu021/Clash-of-Rust/actions/runs/47047968357) 复跑后 13 项通过。首轮共享 Maven 未命中，Maven Central 持续返回 HTTP 429，三个 Android 作业跳过。预算作业删除五条旧桌面 Rust 缓存，从 40.49 降至 20.98 GiB。三组 Android Rust 与三组 Go 的旧条目未出现在首轮收尾清单中，预算日志未记录删除它们。复跑重建并保存这六组缓存及共享 Maven，Maven 新条目 `11495323497` 为 223,987,795 字节。首轮五组桌面 Rust 新缓存均入库，Windows ARM64 和两套 Linux 编译镜像复用。末轮预算作业未再删除，保留 `main` 的 15 条、24.58 GiB，无旧代重复或缓存保存失败。

`5fab968c` 的 [CI 47080425358](https://github.com/Fu021/Clash-of-Rust/actions/runs/47080425358) 九个平台在 Clippy 检查退出，未写入该提交的 Rust 缓存。三组 Android Go 与两套 Linux 编译镜像恢复成功，共享 Maven 重建后保存。预算作业删除一条旧缓存，从 24.78 GiB 收至 24.58 GiB。

`098dac30` 的 [CI 47084142555](https://github.com/Fu021/Clash-of-Rust/actions/runs/47084142555) 六个桌面目标通过，三个 Android 目标因冷启动字段引用错误未写入 Rust 缓存。六组桌面新条目均完整上传并入库，macOS Intel 条目 `11506277231` 上传 4,771,497,795 字节。三组 Android Go 与两套 Linux 编译镜像恢复成功。Maven 精确命中，收尾清单中缺少该条目，预算日志未记录删除它。预算作业删除五条旧项，从 39.58 GiB 降至 25.53 GiB，剩余十四条均属 `main`。未发现缓存保存失败。

`d78ff801` 的 [CI 47090524742](https://github.com/Fu021/Clash-of-Rust/actions/runs/47090524742) 首轮 Android x64 宿主失联，七组 Rust 与共享 Maven 新条目入库，Windows ARM64、其余两组 Android Go 和两套 Linux 编译镜像命中。复跑 Android x64 编译完成，模拟器主题包专项失败，Rust 缓存仍完整上传 1,173,005,321 字节并写入条目 `11510545310`，Android x64 Go 缓存命中。两轮预算作业共删除七条旧项，最终十五条均属 `main`，共 25.98 GiB。

`6521e714` 的 [CI 47105569689](https://github.com/Fu021/Clash-of-Rust/actions/runs/47105569689) 13 项通过。八组 Rust 新条目入库，含 macOS Intel `11511427922` 和 Android x64 `11512389232`。Windows ARM64、三组 Android Go 与两套 Linux 构建镜像命中复用。共享 Maven 命中后未出现在清单，预算日志未记录删除该条目。预算作业删除四条旧项，从 37.11 GiB 收至 25.77 GiB，剩余十四条均属 `main`。未发现缓存保存失败或超时。

## main 基线与分支只读

2026-11-11 的 CI `42978665228` 和 Memory `42978712845` 均通过。保留策略按用途合并新旧键名，每个目标仅保存 main 最新代。开发分支直接恢复可用基线，省掉差异归档的全目录扫描、构建后比较与叠加成本。
