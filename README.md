# url2spout

A Windows x64 desktop app that turns web overlays into independent Spout2 video sources. Both Windows x64 editions use the same Rust/egui controls and D3D11 Spout publisher. Each running URL or local HTML page has its own sender.

## Run

Choose one portable executable.

| Edition | Executable | Browser |
| --- | --- | --- |
| WebView2 | **url2spout-webview2-portable.exe** | Smaller download. Uses the installed Microsoft Edge WebView2 Evergreen Runtime. |
| CEF | **url2spout-cef-portable.exe** | Includes its pinned Chromium runtime. Works without a WebView2 installation. |

Double-click the executable. The first launch verifies and expands its embedded runtime into `%LOCALAPPDATA%\url2spout\runtime\<payload-hash>`. Later launches reuse that build after checking the cached executable and DLL contents. One file is sufficient for distribution. The runtime cache, application preferences and browser profile live on each Windows account. Each update has its own runtime directory. The folder distribution is also available as a ZIP. Extract its full contents before starting `url2spout.exe`.

The WebView2 edition requires the [Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

Choose **Settings → Language → 简体中文** to switch immediately. The app remembers the choice. Source labels and sender names remain exactly as entered. The Windows file chooser follows the Windows display language.

1. On first launch, an empty, unsaved project opens automatically. Choose **Add source**. Enter an address such as `example.com/overlay` or `localhost:3000`, or choose a local HTML file. Confirm with **Add source** on the right of the file picker button. Public hosts normally use HTTPS and local servers normally use HTTP. You can enter the scheme explicitly.
2. Adjust the sender name, frame rate, page scale or custom CSS in **Properties**. Choose **Browser output** or **Stream output** to edit that side’s dimensions. Press Enter in a single-line field to apply that property. Drag **Page scale** for a live browser preview, then release to commit once. **Apply changes** still applies the full draft, including multiline CSS.
3. In **Browser output**, drag a visible corner to resize the page and see it reflow. In **Stream output**, drag a corner to stretch the whole image, including its alpha channel, to the receiver’s resolution. Hold **Shift** to keep the starting aspect ratio or press **Esc** to cancel. The receiver holds its last committed frame and size during a visible drag. Release commits one undo step under the same sender name. A paused source publishes the new size when resumed.
4. Select **Start output**, then choose the displayed sender name in your Spout receiver. Use the copy icon beside **Spout sender name** in Properties when configuring a receiver manually. In OBS, add a Spout2 Capture source using an installed Spout2 receiver plugin.
5. **Hide preview** disables the in-app preview. With it hidden, dragging a corner keeps the current output running until release applies the new size. Esc leaves the size unchanged. **Pause all** freezes the published images while the pages continue running. **Stop output** releases a source. Closing the window keeps publishing in the system tray. Left-click the tray icon to reopen the window. To stop all outputs and exit, use the quit button in the window or right-click the tray icon and choose Quit.

**Undo** (Ctrl+Z) and **Redo** (Ctrl+Y or Ctrl+Shift+Z) follow source creation, duplication, deletion, start, pause, resume, stop, applied property changes and completed resizes across all sources. Pause all and Resume all each count as one step and restore the previous mix of playback states. Replay selects the affected source when it exists. Restoring a stopped or deleted browser reopens its address and cannot rewind its previous page session. Hover over either button to see its target source and shortcut. Text fields and numeric editors keep their own typing shortcuts. Global history pauses during a dialog or resize drag. Editing, undoing or redoing a URL keeps the running Spout sender registered, so OBS can stay connected to the same sender. The new address loads in the browser and may reset page state. Changing the sender name registers a new sender. History keeps up to 16 MiB of edits and drops the oldest steps when it reaches that limit. A single edit larger than the limit clears the available undo steps. Saved properties survive a restart, while history starts empty.

Hover over a source row to duplicate it, start, pause or resume its output, or delete it. Pausing freezes its published frame. Deleting asks for confirmation.

New sources default to 1920 × 1080 at 24 fps. Hover over **Spout2** in the status bar to see the active frame path and successful publication count. For a laptop with multiple GPUs, configure the receiving application to use the same adapter as the sender. Animated pages, canvas size and the number of active sources determine rendering cost.

### Work with the preview

| Control | Effect |
| --- | --- |
| **Main** in either view | Drag inside the frame to pan, scroll to zoom around the pointer, or choose **Fit view** to recenter. These actions leave the stream and undo/redo history unchanged. |
| **Pointer** in Browser output | Click, drag, scroll or type in the live page. Text editing shortcuts go to the focused page. Visible corner handles take priority. Starting a drag on one returns to Main and resizes the browser in the same gesture. Esc or the active Pointer button leaves Pointer. Returning from Stream output restores the last browser tool. |
| **Sync to browser** in Stream output | Copy the browser dimensions and local view to the stream and link the sizes. Subsequent browser resizes also resize the stream. |
| **Sync to stream** in Browser output | Copy the stream dimensions and local view to the browser, reflow the page if needed, and link the sizes. |

New sources start linked. Committing a different stream size unlinks them. Manually entering equal dimensions leaves them independent until you use a sync button. The toolbar, handles and interaction banner stay on your screen.

### Save the project or just the view

**Save project** writes applied edits to a versioned `.url2spout` file. The first save asks for a location. A star beside the name marks unsaved project content. Apply property drafts you want included. If another window changed the file, Save preserves its edits. Use **Save project as** to keep a separate copy or confirm replacement in the file chooser. The app leaves a small `.url2spout-save.lock` file in the project directory to coordinate saves. Closing the main window hides it in the tray. New, Open and Quit (including tray Quit) ask **Save / Don't Save / Cancel** when leaving unfinished work. Cancel keeps the current output running. Don't Save discards the pending content changes.

Pan and zoom are saved automatically on this PC for each project path and source. They do not add a star, clear redo or cause a quit prompt. Linked views share a position. Independent views remember separate positions. **Save project as** copies the current views to the new project path and switches to it. Later navigation in either project leaves the other’s views unchanged. Local HTML paths are adjusted to keep referring to the same files when saving to another directory.

The status bar describes the hovered or keyboard-focused tool. Use the chain beside the width and height fields to keep their aspect ratio during manual edits. Settings also has a separate aspect lock for new-source defaults. The sync button in the preview toolbar controls whether the stream size follows the browser.

On launch, both editions reopen the most recently opened or saved project. With no recent project, the app starts in an empty unnamed project. If the recent file is unavailable, it also shows the load error and leaves the file untouched. **Import legacy sources** reads the old `sources.json` into an unnamed project and leaves the original intact. Language, theme, startup settings and recent project information live separately in `%LOCALAPPDATA%\url2spout\workspace-session.json`. The two editions keep cookies and site storage in their own browser profiles (`url2spout/Chromium` and `url2spout/WebView2`), so you may need to sign in once per edition. **Clear browser cache** clears cached resources. Saved source URLs can include private tokens, so treat a shared project file as sensitive.

## 中文快速开始

1. 已安装 Microsoft Edge WebView2 Evergreen 运行时的电脑可使用 **url2spout-webview2-portable.exe**。也可选择自带 Chromium 的 **url2spout-cef-portable.exe**。双击所选程序，首次启动时会在当前用户的本地应用数据目录解压运行文件。打开 **Settings → Language**，选择 **简体中文**。
2. 首次启动时会直接进入未命名工程，点击 **添加来源**，输入 `example.com/overlay`、`localhost:3000` 等地址，或选择本地 HTML 文件，再点同一行右侧的 **添加来源**。公网域名默认使用 HTTPS，本地服务器默认使用 HTTP，也可自行指定协议。在 **属性** 中设置输出尺寸、帧率、网页缩放和自定义 CSS。单行属性按回车确认当前项；拖动网页缩放可实时预览，松开后提交一次。**应用更改** 仍可提交全部草稿，包括多行 CSS。窗口较窄时，可从预览上方打开 **属性**。
3. 在 **浏览器输出** 中拖动可见角点可调整网页尺寸，页面随之重新排版。在 **流输出** 中拖动角点可拉伸整幅画面到接收端需要的分辨率，保留透明通道。按住 **Shift** 锁定原宽高比，按 **Esc** 取消。预览可见时，拖动期间 Spout 保持上一次提交的画面和尺寸。松开后生成一条撤销记录，同名发送端继续输出。已暂停的来源在恢复时发布新尺寸。
4. 点击 **开始输出**，在接收软件中选择属性面板中显示的 **Spout 发送端名称**。**隐藏预览** 仅关闭本地预览。此时拖动边角不会中断当前输出，松开后才应用新尺寸，按 Esc 可取消。**全部暂停** 会冻结所有活动输出。关闭主窗口会收起到系统托盘并继续输出。单击托盘图标可重新打开窗口；若要停止所有输出，可点击窗口中的 **彻底退出**，或右键点击托盘图标选择 **彻底退出**。

**撤销**（Ctrl+Z）和 **重做**（Ctrl+Y 或 Ctrl+Shift+Z）共用一份全局历史，支持添加、复制、删除、启动、暂停、恢复、停止、应用属性和完成缩放。全部暂停或全部恢复各算一步，撤销会恢复每个来源原先的运行状态。目标来源仍存在时会自动选中。恢复已停止或删除的来源会重新加载网页，不能还原之前的播放进度。将鼠标悬停在按钮上可查看目标来源和快捷键。文本框和数字输入框保留自身的撤销与重做快捷键。打开对话框或拖动预览角点时，全局历史操作暂时禁用。修改、撤销或重做网址时，正在运行的 Spout 发送端会保留原有注册名称，OBS 可继续接收同一发送端的画面。浏览器会加载目标网址，网页内部状态可能重置。更改发送端名称会重新注册发送端。重启后会保留已保存的属性，并清空撤销记录。

### 使用预览工具

| 控件 | 操作效果 |
| --- | --- |
| 两个视图中的 **主工具** | 在画面内拖动以平移，滚轮围绕指针缩放，**适配视图** 恢复居中全图。这些操作不会改变直播画面或撤销、重做记录。 |
| 浏览器输出中的 **指针** | 点击、拖动、滚动或输入可操作正在运行的网页。网页获得焦点时，其编辑框处理文本快捷键。可见角点优先，按住角点即切回主工具，并在同一次拖动中调整浏览器大小。按 Esc 或再点一次指针按钮即可退出。从流输出切回来会恢复上次使用的浏览器工具。 |
| 流输出中的 **与浏览器输出同步** | 将浏览器尺寸和视角复制到流侧，并恢复同步。此后流尺寸跟随浏览器变化。 |
| 浏览器输出中的 **与流输出同步** | 将流尺寸和视角复制到浏览器侧，页面按需重新排版，并恢复同步。 |

新来源默认同步。主动提交流尺寸变化会解除同步。此后即使手动改成相同尺寸，也要点击同步按钮才会恢复绑定。手柄、工具栏和交互提示仅在本地显示。

### 保存工程和视角

点击 **保存工程** 将已应用的编辑写入 `.url2spout` 文件，首次保存时选择位置。工程名旁的星号表示有尚未保存的工程内容。请先应用需要保存的属性草稿。关闭主窗口只会收进托盘。新建、打开其他工程或彻底退出（包括从托盘退出）时，若有未完成的编辑，会提示 **保存 / 不保存 / 取消**。取消后继续当前工作，输出保持运行。选择不保存会放弃未保存的内容修改。

每个工程路径、每个来源的平移和缩放会自动保存在本机。只改变视角不会出现星号，不会清空重做，退出时也不会提示保存。同步时两侧共用视角，独立时各自记忆。**工程另存为** 将当前视角复制到新路径并切换到副本，此后两份工程的视角可分别调整。另存到其他目录时，本地 HTML 的相对路径会随之调整，仍指向原文件。下次启动会打开最近的工程。**导入旧版来源** 可读取旧的 `sources.json`，原文件会保留。语言、主题和启动偏好独立保存在本机。

底部状态栏显示当前控件的操作提示。宽高右侧的链条用于手动编辑时锁定宽高比。设置内的「新来源默认值」有独立的宽高比锁。预览工具栏的同步按钮决定流尺寸是否跟随浏览器。发送端名称可在属性面板中复制。

将鼠标移到来源行可复制来源、开始、暂停或恢复该来源的输出。点击垃圾桶并确认即可删除该来源。

## Build and test

Use PowerShell 7, Rust's stable x64 MSVC toolchain, Visual Studio 2022 Build Tools with Desktop development with C++, Windows SDK 10.0.26100 or newer, CMake, Git, curl and tar. The staging script fetches the pinned CEF distribution, WebView2 SDK and Spout SDK. It reuses a matching WebView2 SDK from the local NuGet cache.

```powershell
./scripts/stage.ps1 -Release
```

One release build creates **both** portable executables in `target/` and matching `url2spout-cef-windows-x64.zip` and `url2spout-webview2-windows-x64.zip` folder distributions. The unpacked apps are in `dist-cef/` and `dist-webview2/`. CMake builds a shared Spout graphics library and two native hosts. The staging script builds the Rust UI DLL once and packages it with each host, its runtime files and license notices. The portable launcher requires Rust 1.89 or later.

```powershell
cargo test --locked --all-targets
cargo test --locked --all-targets --features verification
./scripts/stage.ps1 -Release -Verification
python scripts/test_browser_loading.py
python scripts/test_cef_sdk.py
python scripts/test_project_session.py webview2 cef
python scripts/test_output_tools.py webview2 cef
./scripts/smoke.ps1 -Case DualOutput -AppDir target/webview2-verification
./scripts/smoke.ps1 -Case DualOutput -AppDir target/cef-verification
./scripts/smoke.ps1 -Case GpuOverlay
./scripts/smoke.ps1 -Case GpuOverlay -AppDir ./target/cef-verification
./scripts/smoke.ps1 -Case PixelOverlay
./scripts/smoke.ps1 -Case Fallback
./scripts/smoke.ps1 -Case DeviceRecovery
./scripts/smoke.ps1 -Case Lifecycle
./scripts/smoke.ps1 -Case Profile
./scripts/background.ps1 -Tray
$editions = 'webview2','cef'
./scripts/test-portable.ps1 -Executable ($editions | ForEach-Object { "target/url2spout-$_-portable.exe" }) -Archive ($editions | ForEach-Object { "target/url2spout-$_-windows-x64.zip" })
./scripts/benchmark.ps1
```

Receiver checks require a Windows graphics session with a D3D11-capable adapter. Run the physical desktop checks one at a time with the test window unobstructed. They use temporary projects, profiles and named receivers. Benchmarks launch the normal app and measure actual sender publications and distinct received frames over 60 seconds per configuration. In the source checkout, the [two-edition acceptance results](docs/verification/2026-12-04-output-tools.md) give the commands, tested paths and limits.

## License

url2spout is licensed under the GNU General Public License, version 3 only (`GPL-3.0-only`). Each portable edition includes the project license and the notices for its bundled components. [License text](LICENSE) · [Source code](https://github.com/reon-nynes/url2spout)

Project, dialog and source-row icons use the Line / Regular artwork from [Coolicons by Kryston Schwarze](https://github.com/krystonschwarze/coolicons/tree/f60bc6d693fb50092ee6970d9089f6961047bbec/icons/svg/line/regular).
