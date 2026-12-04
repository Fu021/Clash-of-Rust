# Agent 开发指南

## 文档与上下文

- 从[文档导航](docs/README.md)进入相关主题。行为变化同步权威文档；整理和整体重构按[结构复查](docs/structure-review.md)。保留有效证据、第三方来源和许可证。
- 通用文档记录行为及验证边界；本仓库 Issue 线索留在待办，状态以 GitHub 为准。

## 本地待办入口

- 开始、恢复任务和汇报 todo 前，按[本地待办](docs/agent-todo.md)检查队列、持续推进与交接。只在本地保留需求、公开证据、验证边界和接续条件。

## 开发约束

- 保留用户未提交内容。桌面与移动构建、Clippy、测试和缓存按[平台编译边界](docs/development.md#平台编译边界)隔离；改共享接口时检查各宿主、协议、界面及持久化调用者。
- 真实代理/TUN 测试只在可丢弃环境执行。平台授权、FFI 和特权变更按[边界维护](docs/development.md#ffi-与特权边界维护)审查。
- 开发、构建及预览期间按[占用锁协议](docs/development.md#仓库占用锁)持有共享锁，收尾、暂停或交接前主动释放。仓库级维护另行安排。

## 任务收尾与失败复盘

- 功能、Bug 修复和公开发布前执行[循环审查](docs/loop-workflow.md)。按改动选择验证，记录失败、未执行项与阻塞；其他提交的 CI 只作参考。
- 按[复盘索引](docs/agent-failures/README.md)核对同类风险，更新[最近复盘](docs/agent-failures/reviews.md)，按[记录上限](docs/structure-review.md#近期记录上限)轮转。

## Actions、提交与发布

- 维护者委派的修复和功能在 `main` 收尾，确认远端、diff 和验证后正常推送；用户指定的分支、审核及推送时机优先。禁止强推。遇分叉、冲突或权限异常保留现场。纯文档随功能更新。
- 按[验证范围](docs/development.md#按改动选择验证)跟进本次提交的适用检查至结束；按[Actions 跟进](docs/workflows.md#actions-跟进节奏)处理容量故障，CI 结束核对[缓存保存日志](docs/workflows.md#运行日志与耗时审查)。
- [发布核验](docs/workflows/release.md)默认 `check_only=true`，流程结束前固定来源分支。公开发布、签名、版本调整和额外工作流须维护者明确授权；已授权的兼容入口及回执见[发布门禁](docs/workflows/release.md#兼容性发布门禁)。
- 外部 fork、审核、权限和工作流改动遵守[贡献要求](.github/CONTRIBUTING.md#actions-与缓存)。他人的运行、日志、附件和缓存按该页处理。

## 文档与提交内容

- 不提交生成产物、历史截图、现场日志、个人 AI 配置或凭据。演示用虚构数据，公开证据脱敏。依赖和锁文件变更按[依赖维护](docs/development.md#依赖维护)处理。
