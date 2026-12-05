# 双输出与预览工具 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在同一网页来源上分别编辑浏览器视口和 Spout 输出尺寸，支持本地平移、缩放及显式网页交互。

**Architecture:** 在来源模型中保存浏览器宽高、流宽高、同步开关。原生后端仍各拥有一个浏览器和一个发送端，按目标流尺寸拉伸整幅帧。工具层使用当前视图几何统一绘制、裁剪、手柄命中与网页输入，并接入本机视角存储。

**Tech Stack:** Rust、egui、C++20、CEF、WebView2、D3D11、Spout2、现有 PowerShell/Python Windows 测试工具。

**Spec:** [已确认设计](../specs/2026-12-04-output-tools-and-projects-design.md)。按推荐顺序，先落地[工程文件计划](2026-12-04-project-files.md)中的 `ProjectDoc`、`ProjectSession`、`ViewPose`、`ViewPair` 和 `WorkspaceKey`。

## Global Constraints

- 浏览器尺寸决定网页排版。Spout 的实际分辨率等于流尺寸，必须包含整幅图像和透明通道，不裁剪、不补边。
- 只有主动提交流宽高变化才解绑；两侧的同步按钮都恢复绑定。相同数值不能用来推断绑定状态。
- 一次真实尺寸提交或同步只产生一个历史步骤。Pan、Zoom、切工具和切视图均不入历史，不清空重做。
- 浏览器和流视图分别显示对应的帧。继续支持直接合成与缩略图回退、暂停、隐藏预览、取消拖动和不重建发送端的尺寸切换。
- 三个操作状态为浏览器 Main、浏览器指针、流 Main。手柄、焦点提示和横幅只在本地显示。

## Review Focus

1. 手动改回相同值仍独立，而尚未改值就释放或取消不会解绑（O1）。
2. 只有一帧的静态网页不再重绘时，改流尺寸也能发布正确画面；暂停则必须等恢复（O2）。
3. 直接合成失败时，浏览器缩略图不能误取已经拉伸或冻结的流帧（O2）。
4. 页面被放大、平移又裁剪，且 Windows DPI 与页内比例不同时仍点中正确控件；角点落在裁剪区外不能截走输入（O3、O4）。
5. 按住鼠标或键时切源、开对话框或失焦，释放只送回原来源；全局撤销不能吞掉网页内的编辑（O4）。

## 文件与职责

| 文件 | 职责 |
|---|---|
| `src/source.rs`、`src/output_geometry.rs`、`src/project.rs`、`src/history.rs` | 两套持久尺寸、同步转换、迁移、撤销 |
| `src/native.rs`、`src/lib.rs`、`src/runtime.rs`、`native/bridge.h`、`native/entry.cpp` | Rust/C++ ABI、来源运行与更新 |
| `native/{browser.cpp,webview2.cpp,graphics.h,graphics.cpp,cef_preview.h,cef_preview.cpp,desktop_preview.h}` | 捕获、发布、预览选帧和浏览器输入 |
| `src/transform.rs`、`src/ui.rs`、`src/ui/output_tools.rs`、`src/ui/page_input.rs` | 查看变换、模式工具栏、输入归属与手柄 |
| `tests/support/driver.rs`、`tests/receiver/main.cpp`、`tests/fixtures/output-tools.html`、`scripts/test_output_tools.py` | 同一浏览器与发送端的端到端验证 |

### O1　两套尺寸和可撤销的同步转换

**接口。** `src/output_geometry.rs` 定义 `Size { width:u32, height:u32 }`、`OutputView::{Browser,Stream}`、`SizeEdit::{Resize(OutputView,Size),SyncHere(OutputView)}`。在 `Source` 增加 `stream_size: Size`、`sizes_linked: bool`，保留现有 `canvas.width/height` 作为浏览器宽高唯一来源。`Source::edit_size(&mut self, edit: SizeEdit) -> Result<bool,String>` 返回持久模型是否改变。同步方向由按钮所在视图指定。

- [ ] 写状态表测试，至少包含 `assert_eq!(source.stream_size, square)`、`assert!(!source.sizes_linked)`（主动改流尺寸后即使两者再次相等）和 `assert!(source.sizes_linked)`（任一侧同步）。加入在相等但独立时单击同步、重复同步无变化、无效维度、序列化再读、旧工程缺少新字段、属性草稿和撤销回放。浏览器原尺寸 1920×1080，独立流 1080×1080，逆向同步后浏览器改到 1440×1080，流必须变为 1440×1080。
- [ ] 运行 `cargo test --locked --lib output_geometry`，记录转换测试失败。
- [ ] 实现尺寸与迁移。读取旧来源时用该来源实际的宽高初始化流宽高，默认同步；新格式校验同步时两套宽高相等。沿用 1–8192 像素边界。所有已应用的编辑（包括属性面板）走同一转换，保留帧率和页内比例。扩展历史字段合并，在回放时保持无关的未应用草稿。
- [ ] 运行 `cargo test --locked --all-targets`，检查绑定变化即使宽高不变也可撤销，且一次同步只产生一条记录。提交 `Model browser and stream sizes with explicit sync state`。

### O2　浏览器视口、流发布与预览选帧

**接口。** 原生桥接使用同布局的 C/Rust 结构 `OutputSizes { browser_w, browser_h, stream_w, stream_h }`（四个 u32）。打开来源、提交设置、结束尺寸手势传递完整快照；进行中的浏览器视口 offer 保持原有合并机制。预览放置、移动及缩略图请求携带 `OutputView` 的稳定 ABI 值（浏览器 0、流 1），并纳入已放置预览的缓存键。Rust mock、两种宿主和导出入口同步升版，防止新旧表混用。

- [ ] 用 `tests/support/driver.rs`、新网页 fixture 和现有 receiver 新增 `DualOutput` 验证模式。网页给出四角不同颜色、一块透明区域和响应式断点；另提供静态版本。请求浏览器 1920×1080、流 1080×1080，断言接收端得到 1080×1080、四角及 alpha 正确，网页报告的视口未变。给静态页改流尺寸，必须在无额外网页动画时完成发布；暂停时保持原发布帧直至恢复。
- [ ] 在 `scripts/smoke.ps1` 接入新用例，先在旧发布路径运行，确认独立尺寸断言失败。实现时以 `./scripts/stage.ps1 -Verification -Release` 构建两个匹配的验证宿主。
- [ ] 在 `src/runtime.rs` 和双后端区分「浏览器视口变了」和「只改流尺寸」。发布统一调用 `Graphics::publish(stream_w,stream_h)`，浏览器不必为流缩放重载或重排。独立流变更可用现有完整帧再发布；浏览器视口变更复用既有防陈旧帧和取消保护。流拖动只在本地预演，输出按现有拖动规则保留上次提交帧，释放一次切换。暂停、忙碌的接收端、隐藏预览和 GPU 恢复均沿用原有重试/恢复语义。
- [ ] 在两种直接显示路径、设备恢复和 `Graphics::preview` 中显式选择帧。浏览器取最新浏览器帧；流取成功发布的完整帧并按流宽高显示。保持 GPU 路径，拖流手柄时在本地拉伸最后完整帧。若使用缓存纹理，避免把可变浏览器帧当作冻结的发布快照。两侧测试均覆盖直接显示和强制缩略图回退，利用暂时不同的浏览器内容/发布内容辨别取错帧。
- [ ] 分别运行 `./scripts/smoke.ps1 -Case DualOutput -AppDir target/cef-verification` 和 `./scripts/smoke.ps1 -Case DualOutput -AppDir target/webview2-verification`，配合新增测试内 GPU/像素两条路径检查及原有 live-resize 回归。提交 `Publish and preview independent full-frame stream sizes`。

### O3　Main 工具、本地视角、同步与拖动历史

**接口。** 在 `src/ui/output_tools.rs` 定义 `ToolMode::{BrowserMain,BrowserPointer,StreamMain}`。复用 P2 的 `ViewPose`、`ViewPair`。`src/transform.rs` 提供 `page_rect(area: Rect, pixels: Size, pose: ViewPose) -> Rect`、`zoom_at(...)` 和 `visible_handle_at(rect: Rect, clip: Rect, p: Pos2) -> Option<Corner>`，统一用于绘制和命中。工具切换本身不改模型。

- [ ] 在现有 egui 手势测试扩展 `zoom_keeps_point_under_cursor`、`pan_does_not_move_output`、`no_history_for_navigation`、`sync_copies_pose_in_button_direction`、`clipped_corner_cannot_start_resize`。断言缩放前后光标对应的网页坐标相同、独立时只改当前视角、同步时两个视图恢复同一位置。取消和原地释放后组合同按下前完全一致。
- [ ] 运行 `cargo test --locked --lib transform` 以及 `cargo test --locked --lib output_tools`，确认旧居中逻辑不能满足新用例。
- [ ] 在预览标题处放分段按钮，右侧放 Main、适配及当前侧同步按钮；指针入口在 O4 完整接通才启用。属性面板按侧明确标出实际宽高。平移用拖动增量，缩放以光标为锚点；将适配倍率和归一化中心接入 P2 自动保存。铺棋盘格只遍历可见区域。手柄和原有 Shift/Esc 手势优先于平移。切换或失焦时结束/取消已有手势。
- [ ] 在拖动开始时冻结初始尺寸与视角，预演只更新对应侧；释放后走 O1 一次提交，并用 O2 发布。同步命令一次更新宽高、开关和本地视角；模型改变才写历史。回放只还原工程参数，重新绑定时采用当前选中侧的当前视角。隐藏预览不增加读回。Pan/Zoom、适配及切工具不能调用工程保存。
- [ ] 运行 `cargo test --locked --all-targets`；扩展 `scripts/test_output_tools.py` 验证放大到 200% 后四角仍在 Spout 内，浏览器布局不变，已有重做仍可用，重开后视角恢复。重新运行 `./scripts/stage.ps1 -Verification -Release` 后执行 `python scripts/test_output_tools.py webview2 cef`。提交 `Add pan zoom and per-view transform tools`。

### O4　指针工具与可靠的输入释放

**接口。** `src/ui/page_input.rs` 定义 `PageInput::route(&mut self, raw: &mut egui::RawInput, target: Option<InputTarget>, send: impl FnMut(u64, BrowserInput))`。`InputTarget` 包含源 ID、页面完整矩形、可见裁剪和 CSS 视口。使用带类型的 `BrowserInput`，在原生边界仅暴露本功能所用事件。新增输入入口时再次校验 ABI 版本，两种宿主和测试后端一起更新。

- [ ] 写输入路由测试并扩展 fixture，使按钮、文本框、滚动、拖动和快捷键能报告收到的事件。断言 Main 不向网页发事件，指针模式下网页内 Ctrl+Z 不进应用历史，拖可见手柄只触发一次切 Main 和调整，切源后只对旧源补发释放。比例测试取窗口 125%、网页 scale 1.5、视图 200%，包含裁剪与平移。
- [ ] 运行 `cargo test --locked --lib page_input`，确认失败；补上应用内「正在与网页交互」横幅和退出操作。指针在显示内容内进入浏览器，手柄/工具栏/弹窗在外层先命中；切工具时保持视角，Esc 退出指针。指针按下产生焦点，拖出边界仍向原来源发送释放。切源、暂停、停止、失焦、隐藏或打开对话框时清理按键、按钮、悬停与焦点。
- [ ] 在 `raw_input_hook` 中于应用快捷键前按所有者分发，CSS 坐标用完整页面矩形计算。用进程内协议向 CEF UI 线程和 WebView2 STA 线程传输入，分别复用宿主的线程调度，不开放远程调试。覆盖光标移动、点击、拖动、滚轮、修饰键、导航键、文本与粘贴，保证同一字符只插入一次。
- [ ] 重建验证宿主，运行 `cargo test --locked --all-targets` 和 `python scripts/test_output_tools.py webview2 cef`。同时抓取本地界面、网页事件及接收端像素，确认按钮触发后 Spout 内容变化而横幅从不入流。提交 `Route explicit pointer tool input to the active page`。

### O5　端到端验收与交付

**文件。** 完善 `scripts/test_output_tools.py`、`scripts/test_project_session.py`、`README.md`；在 `docs/verification/` 记录实测命令、后端、显示路径、页内 scale 和观察结果。脚本只在临时 profile、自己的窗口和接收端上操作。

- [ ] 在双后端的测试矩阵加入跨功能场景：已保存的工程改 CSS 并 **应用但不保存**，平移/缩放、退出时选不保存，重开必须恢复旧 CSS 和新视角。另存到另一目录后调整视角，两份工程的记录独立。读取工程文件字节、网页端事件以及接收端宽高，分别作为三个断言。
- [ ] 覆盖证据矩阵：两个后端各测 GPU 和 PixelOverlay、直接与缩略图路径、暂停后改尺寸再恢复、浏览器角点与流角点取消及提交、隐藏预览、两个方向重新绑定。运行现有 `scripts/test-live-resize.ps1` 和 `scripts/test_resize_history.py` 的对应回归，保留它们对接收端、无重启和未增加 CPU 读回的检查。
- [ ] 在 Windows 上运行 `cargo test --locked --all-targets`、`./scripts/stage.ps1 -Verification -Release`、`python scripts/test_project_session.py webview2 cef`、`python scripts/test_output_tools.py webview2 cef`。随后用 `./scripts/stage.ps1 -Release` 和 `./scripts/test-portable.ps1` 验证两份最终包（传入本次两份 portable.exe）。区分通过、失败和环境未测，不以编译成功代替 OBS/Spout 接收证据。
- [ ] 核对[设计的六个验收场景](../specs/2026-12-04-output-tools-and-projects-design.md#验收场景)，在 README 说明手柄优先级、尺寸同步方向、Pan/Zoom 的保存范围及退出提示。提交 `Verify project and output tools on both browser backends`。
