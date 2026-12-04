# 工程文件与查看状态 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 新建、打开、保存和另存独立工程，能恢复上次会话，查看状态静默保存，任何取消或写入失败都不打断当前输出。

**Architecture:** 分离工程内容、本机偏好和按工程保存的会话状态。先在磁盘临时目录中验证边界，再把经校验的打开操作和统一退出流程接入真实 UI。此计划完成后，即使继续使用现有预览，也可以独立交付工程管理。

**Tech Stack:** Rust、serde、serde_json、tempfile、eframe/egui、rfd、Coolicons、PowerShell 和现有 Windows 桌面测试设施。

**Spec:** [已确认设计](../specs/2026-12-04-output-tools-and-projects-design.md)。随后执行[双输出与工具计划](2026-12-04-output-tools.md)。

## Global Constraints

- 不新建默认工程。工程切换不改变全局语言、主题或自动启动偏好。关闭主窗口仍收进托盘。
- Pan 和 Zoom 静默保存，不写工程、不入历史、不清空重做。工程保存只保存已应用内容。
- 所有可能放弃草稿或未保存编辑的入口必须可取消。新工程准备好且用户完成选择前，当前工程继续直播。
- 保留现有旧文件、稳定的来源身份，以及中英文界面。工程 JSON 带版本。文件写入失败时保留原件。

## Review Focus

1. 另存为跨目录或盘符后，本地 HTML 仍指向原文件，URL 查询和片段不丢失（P1）。
2. 有脏 CSS 时静默写视角，工程字节和原保存点均不动；只读工程仍可恢复视角（P2）。
3. 删掉来源后新建来源不得继承旧视角；撤销删除后恢复原来源身份（P1、P2）。
4. 隐藏在托盘时退出再取消，不会停流、退出或重复弹窗（P3、P4）。
5. 普通保存、另存为和退出中的保存失败均不可推进待执行动作；未应用的属性不能被默默提交或丢弃（P3）。

## 文件与职责

| 文件 | 职责 |
|---|---|
| `src/project.rs`、`src/source.rs`、`src/config.rs`、`src/lib.rs` | 新工程格式、旧配置导入、地址解析、偏好入口 |
| `src/workspace_state.rs`、`src/ui/project_session.rs` | 本地视角与播放恢复、当前工程和离开操作 |
| `src/ui.rs`、`src/ui/lifecycle.rs`、`src/tray.rs`、`src/language.rs`、`src/ui/chrome.rs` | 工程工具栏、弹窗、草稿、托盘、中英文名称 |
| `tests/projects.rs`、`tests/workspace_state.rs`、`scripts/test_project_session.py` | 文件级、会话状态、真实桌面回归 |

### P1　工程格式、导入与可移动的本地网页

**接口。** 在 `src/project.rs` 定义 `ProjectDoc`、`PreparedProject { doc, missing_assets }` 和 `ProjectStore::{read(path: &Path), import_legacy(path: &Path)} -> Result<PreparedProject,String>`（两个关联函数）。`ProjectStore::write(doc: &ProjectDoc, from_dir: &Path, path: &Path) -> Result<(),String>` 原子写入。建议工程扩展名 `.url2spout`。版本 1 保存来源和影响工程输出的设置；来源持久标识与现有运行 ID 区分，复制来源分配新标识，撤销删除还原旧标识。旧 `sources.json` 保留原有专用解码器。

- [ ] 在 `tests/projects.rs` 写临时目录测试，覆盖整目录移动、另存为、跨盘转换、重复来源标识、未知版本和缺失素材。关键断言为 `assert_eq!(before_url, after_save_as_url)`、`assert_eq!(legacy_bytes, fs::read(old_path).unwrap())`、`assert_ne!(original_key, duplicate_key)`。缺失 HTML 返回报告，损坏 JSON 返回错误。
- [ ] 运行 `cargo test --locked --test projects`，确认新接口缺失或针对路径的断言失败。
- [ ] 实现读取、导入和写入。将结构校验与素材可用性检查分开。将工程基准目录一路传给运行和验证入口，不能修改进程当前目录。新工程未命名时记录初始解析目录；首次保存、另存为时按实际目标重写本地路径。保留网络地址、文件 URL 参数和锚点。
- [ ] 重跑上述测试及 `cargo test --locked --test pages --test config`，新旧地址测试都通过。提交本任务文件，提交说明为 `Add portable project documents and legacy import`。

### P2　查看状态与工程保存点分离

**接口。** 在 `src/workspace_state.rs` 定义 `ViewPose { center_uv: [f32; 2], zoom_over_fit: f32 }`（默认居中，倍率 1 表示初始适配）、`ViewPair { browser, stream }`、工程键 `WorkspaceKey`。提供 `set_views(&mut self, key: &WorkspaceKey, source_key: &str, pair: ViewPair)`、`views(&self, key: &WorkspaceKey, source_key: &str) -> ViewPair`、`flush(&mut self) -> Result<(),String>` 和 `copy_workspace(&mut self, from: &WorkspaceKey, to: &WorkspaceKey)`。工程键使用本机规范化路径或临时会话身份。此接口供第二份计划直接使用。

- [ ] 在 `tests/workspace_state.rs` 构造两个同运行 ID 的工程、已另存的新路径、只读工程和损坏的单条视角记录。断言 `assert_eq!(project_bytes_after, project_bytes_before)`、`assert_eq!(reopened.views(&key, id), last_pose_pair)`；改新路径视角后旧路径仍保留原值。删除后新来源读到默认视角。
- [ ] 运行 `cargo test --locked --test workspace_state`，确认测试尚不能通过。
- [ ] 将应用偏好、最后成功的工程路径和每工程的播放恢复记录保存到 profile 下，视角保存在 profile 的独立状态文件。工程只读时仍可写本机状态。视角变动采用合并写入，建议空闲 300 ms 后刷盘；切源、切工程、收进托盘、正常退出立即刷。单条损坏记录回退到适配视图，写入失败保留待写数据并提示。成功另存后才复制会话记录。
- [ ] 重跑测试；增加断言验证仅更改视角不会改变保存点，撤销回原工程内容后不再显示修改标记。提交 `Separate local workspace state from project saves`。

### P3　新建、打开、保存、另存与退出共用会话控制

**接口。** 在 `src/ui/project_session.rs` 定义 `ProjectSession`，保存当前路径、已应用文档和成功保存的快照。`is_dirty(&self) -> bool` 比较文档内容。离开动作使用 `PendingAction::{New, Open(PreparedProject,PathBuf), Quit}`；提供 `request_action(action)` 和 `resolve_prompt(choice)`，其中 `choice` 为保存、不保存、取消或返回草稿。所有 UI 入口走同一个控制器。

- [ ] 写同模块状态测试。以运行中的 A 和打开候选 B 为例，逐一取消文件选择、缺失素材确认、草稿处理、保存对话框；注入保存失败，断言 `assert_eq!(active_path, path_a)`、`assert!(native_events.is_empty())`，历史和草稿保持。成功时只停 A 一次，B 只恢复自己的运行来源。覆盖“仅有草稿”“草稿加已应用的编辑”“撤销到保存点”“未命名工程首次保存”。
- [ ] 运行 `cargo test --locked --lib project_session`，确认失败来自待实现的会话转换。
- [ ] 接入 `src/ui.rs` 新建/打开/保存/另存及启动流程。无最近工程时给空入口，不写默认文件。普通保存允许草稿留在界面；离开前有草稿时提供返回编辑或明确放弃草稿，独立处理已应用修改。结构损坏时不切换；素材缺失时列出来源，直播中先确认。成功保存后才更新路径和快照，另存成功时同步重定位当前内存文档。替换工程才清空历史。排查 `App::save`、撤销回放、生命周期和 `on_exit` 的所有旧自动保存入口。
- [ ] 修改 `src/tray.rs`，让用户真正退出的请求进入同一确认流程；从托盘发起时显示窗口，取消后清除本次退出请求。保留直接收进托盘行为。运行 `cargo test --locked --lib`，更新与旧自动保存绑定的测试期望，保留来源操作与回放断言。提交 `Route project changes and quit through a cancellable session`。

### P4　工程按钮、方形关闭按钮与桌面回归

**接口。** 在 `src/ui/chrome.rs` 实现 `project_toolbar(ui, ...) -> Option<ProjectCommand>` 和共用的 `close_button(ui, ...) -> egui::Response`。覆盖已有 egui 小窗、属性窄屏和工程提示，不更改系统文件对话框。

- [ ] 新建 `scripts/test_project_session.py`，用临时 profile 启动实际窗口和 Spout 接收端。用桌面输入触发新建、保存、另存、打开、托盘退出/取消、方形 ×。断言保存/另存文件内容、行为提示、可见窗口、接收端连续性以及重启后的最近工程。仅 Pan/Zoom 的桌面用例在第二份计划补齐。
- [ ] 先运行 `python scripts/test_project_session.py webview2` 记录旧 UI 无该操作；落地 Coolicons 新建、打开、保存、另存和关闭资源，沿用 `assets/coolicons/LICENSE.txt`。提供中英文提示、可访问名称、整块命中和焦点样式；方形 × 在保护编辑的对话框一律等同取消。未保存提示的操作区在右下角，从左至右排列三个等高按钮「保存 / 不保存 / 取消」；验证三者的位置、初始保存焦点、Enter 和 Esc。系统另存为保持不变。
- [ ] 更新 `scripts/background.ps1`、`benchmark.ps1`、`test-portable.ps1`、`test_live_resize.py`、`test_resize_history.py` 和 `experiments/webview2/{measure.ps1,smoke_portable.py}` 中启动用的旧默认工程种子。使用有名测试工程和最近路径；测试“工程没改”时检查持久化内容，测试未保存编辑时查运行状态。保存/重开场景显式点保存。为旧格式只保留专门的导入测试。
- [ ] 运行 `cargo test --locked --all-targets`、`./scripts/stage.ps1 -Verification -Release` 和 `python scripts/test_project_session.py webview2 cef`。新脚本默认从 `target/<engine>-verification` 启动，使用同次构建的 receiver。人工各核对一次中英文、只读工程和窄屏关闭按钮。记录结果，更新 README 的启动/保存说明，提交 `Add project controls and verify desktop persistence`。
