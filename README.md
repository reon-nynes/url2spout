# url2spout

A Windows x64 desktop app that turns web overlays into independent Spout2 video sources. Both Windows x64 editions use the same Rust/egui controls and D3D11 Spout publisher. Each running URL or local HTML page has its own sender.

## Run

Choose one portable executable.

| Edition | Executable | Browser |
| --- | --- | --- |
| WebView2 | **url2spout-webview2-portable.exe** | Smaller download. Uses the installed Microsoft Edge WebView2 Evergreen Runtime. |
| CEF | **url2spout-cef-portable.exe** | Includes its pinned Chromium runtime. Works without a WebView2 installation. |

Double-click the executable. The first launch verifies and expands its embedded runtime into `%LOCALAPPDATA%\url2spout\runtime\<payload-hash>`. Later launches reuse that build. One file is sufficient for distribution. The runtime cache, application preferences and browser profile live on each Windows account. Each update has its own runtime directory. The folder distribution is also available as a ZIP. Extract its full contents before starting `url2spout.exe`.

The WebView2 edition requires the [Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/).

Choose **Settings → Language → 简体中文** to switch immediately. The app remembers the choice. Source labels and sender names remain exactly as entered. The Windows file chooser follows the Windows display language.

1. On first launch, choose **New project** or **Open project**. In the project, choose **Add source**. Enter an address such as `example.com/overlay` or `localhost:3000`, or choose a local HTML file. Confirm with **Add source** on the right of the file picker button. Public hosts normally use HTTPS and local servers normally use HTTP. You can enter the scheme explicitly.
2. Adjust the sender name, output dimensions, frame rate, page scale or custom CSS. Select **Apply changes**.
3. Drag any corner of the centered preview to change the output size. Hold **Shift** to keep the starting aspect ratio or press **Esc** to cancel. The page reflows as you drag. The Spout feed holds its last committed frame and size until release. Release to apply the new dimensions as one undo step and resume output under the same sender name. If the source was already paused, release applies the dimensions locally. OBS receives the new size when you resume the source.
4. Select **Start output**, then choose the displayed sender name in your Spout receiver. Use **Copy name** when configuring a receiver manually. In OBS, add a Spout2 Capture source using an installed Spout2 receiver plugin.
5. **Hide preview** disables the in-app preview. With it hidden, dragging a corner keeps the current output running until release applies the new size. Esc leaves the size unchanged. **Pause all** freezes the published images while the pages continue running. **Stop output** releases a source. Closing the window keeps publishing in the system tray. Left-click the tray icon to reopen the window. To stop all outputs and exit, use the quit button in the window or right-click the tray icon and choose Quit.

**Undo** (Ctrl+Z) and **Redo** (Ctrl+Y or Ctrl+Shift+Z) follow source creation, duplication, deletion, start, pause, resume, stop, applied property changes and completed resizes across all sources. Pause all and Resume all each count as one step and restore the previous mix of playback states. Replay selects the affected source when it exists. Restoring a stopped or deleted browser reopens its address and cannot rewind its previous page session. Hover over either button to see its target source and shortcut. Text fields and numeric editors keep their own typing shortcuts. Global history pauses during a dialog or resize drag. Editing, undoing or redoing a URL keeps the running Spout sender registered, so OBS can stay connected to the same sender. The new address loads in the browser and may reset page state. Changing the sender name registers a new sender. Saved properties survive a restart, while history starts empty.

Hover over a source row to start, pause, resume or delete that source. Pausing freezes its published frame. Deleting asks for confirmation.

New sources default to 1920 × 1080 at 24 fps. The status bar reports the active frame path and successful publication count. For a laptop with multiple GPUs, configure the receiving application to use the same adapter as the sender. Animated pages, canvas size and the number of active sources determine rendering cost.

Use **Save project** to write applied edits to a versioned `.url2spout` file. The first save asks for a location. **Save project as** writes a separate copy and switches to it. A star beside the project name marks unsaved work. Apply any property drafts you want to include before saving. Creating or opening a different project, or quitting with unfinished work, gives you a chance to return. Your output continues during the prompt.

On launch, both editions reopen the most recently opened or saved project. If it cannot be loaded, you can create or open a project. **Import legacy sources** reads the old `sources.json` into an unnamed project and leaves the original intact. Language, theme, startup settings and recent project information live separately in `%LOCALAPPDATA%\url2spout\workspace-session.json`. The two editions keep cookies and site storage in their own browser profiles (`url2spout/Chromium` and `url2spout/WebView2`), so you may need to sign in once per edition. **Clear browser cache** clears cached resources. Saved source URLs can include private tokens, so treat a shared project file as sensitive.

## 中文快速开始

1. 已安装 Microsoft Edge WebView2 Evergreen 运行时的电脑可使用 **url2spout-webview2-portable.exe**。也可选择自带 Chromium 的 **url2spout-cef-portable.exe**。双击所选程序，首次启动时会在当前用户的本地应用数据目录解压运行文件。打开 **Settings → Language**，选择 **简体中文**。
2. 首次启动时选择 **新建工程** 或 **打开工程**。在工程中点击 **添加来源**，输入 `example.com/overlay`、`localhost:3000` 等地址，或选择本地 HTML 文件，再点同一行右侧的 **添加来源**。公网域名默认使用 HTTPS，本地服务器默认使用 HTTP，也可自行指定协议。在 **属性** 中设置输出尺寸、帧率、网页缩放和自定义 CSS，然后点击 **应用更改**。窗口较窄时，可从预览上方打开 **属性**。
3. 拖动预览画面的任一角点可调整尺寸。按住 **Shift** 锁定原宽高比，按 **Esc** 取消。拖动时网页会实时重新排版，Spout 保持上一次提交的画面和尺寸。松开后应用新尺寸，生成一条撤销记录，同名 Spout 输出随即恢复更新。若来源原本已暂停，松开时仅在本地应用尺寸，恢复来源后 OBS 才会收到新尺寸。
4. 点击 **开始输出**，在接收软件中选择预览下方显示的 **Spout 发送端**。**隐藏预览** 仅关闭本地预览。此时拖动边角不会中断当前输出，松开后才应用新尺寸，按 Esc 可取消。**全部暂停** 会冻结所有活动输出。关闭主窗口会收起到系统托盘并继续输出。单击托盘图标可重新打开窗口；若要停止所有输出，可点击窗口中的 **彻底退出**，或右键点击托盘图标选择 **彻底退出**。

**撤销**（Ctrl+Z）和 **重做**（Ctrl+Y 或 Ctrl+Shift+Z）共用一份全局历史，支持添加、复制、删除、启动、暂停、恢复、停止、应用属性和完成缩放。全部暂停或全部恢复各算一步，撤销会恢复每个来源原先的运行状态。目标来源仍存在时会自动选中。恢复已停止或删除的来源会重新加载网页，不能还原之前的播放进度。将鼠标悬停在按钮上可查看目标来源和快捷键。文本框和数字输入框保留自身的撤销与重做快捷键。打开对话框或拖动预览角点时，全局历史操作暂时禁用。修改、撤销或重做网址时，正在运行的 Spout 发送端会保留原有注册名称，OBS 可继续接收同一发送端的画面。浏览器会加载目标网址，网页内部状态可能重置。更改发送端名称会重新注册发送端。重启后会保留已保存的属性，并清空撤销记录。

点击 **保存工程** 将已应用的编辑写入 `.url2spout` 文件，首次保存时选择位置。**工程另存为** 会写入并切换到副本。工程名旁的星号表示更改尚未保存。请先应用需要保存的属性草稿。下次启动会打开最近的工程。切换工程或退出时可取消操作，提示期间保持输出。**导入旧版来源** 可读取旧的 `sources.json`，原文件会保留。语言、主题和启动偏好独立保存在本机。

将鼠标移到来源行可开始、暂停或恢复该来源的输出。点击垃圾桶并确认即可删除该来源。

## Build and test

Use PowerShell 7, Rust's stable x64 MSVC toolchain, Visual Studio 2022 Build Tools with Desktop development with C++, Windows SDK 10.0.26100 or newer, CMake, Git, curl and tar. The staging script fetches the pinned CEF distribution, WebView2 SDK and Spout SDK. It reuses a matching WebView2 SDK from the local NuGet cache.

```powershell
./scripts/stage.ps1 -Release
```

One release build creates **both** portable executables in `target/` and matching `url2spout-cef-windows-x64.zip` and `url2spout-webview2-windows-x64.zip` folder distributions. The unpacked apps are in `dist-cef/` and `dist-webview2/`. CMake builds a shared Spout graphics library and two native hosts. The staging script builds the Rust UI DLL once and packages it with each host, its runtime files and license notices. The portable launcher requires Rust 1.89 or later.

```powershell
cargo test --locked
./scripts/stage.ps1 -Release -Verification
python scripts/test_project_session.py webview2 cef
./scripts/smoke.ps1 -Case GpuOverlay
./scripts/smoke.ps1 -Case GpuOverlay -AppDir ./target/cef-verification
./scripts/smoke.ps1 -Case PixelOverlay
./scripts/smoke.ps1 -Case Fallback
./scripts/smoke.ps1 -Case DeviceRecovery
./scripts/smoke.ps1 -Case Lifecycle
./scripts/smoke.ps1 -Case Profile
./scripts/background.ps1 -Tray
./scripts/test-portable.ps1
./scripts/benchmark.ps1
```

Receiver checks require a Windows graphics session with a D3D11-capable adapter. Lifecycle and profile checks use Python 3 for a temporary loopback web server. Benchmarks launch the normal app and measure actual sender publications and distinct received frames over 60 seconds per configuration. Test profiles, probe results and build products stay under `target`. The design and implementation plan are under `docs/superpowers`.

## License

url2spout is licensed under the GNU General Public License, version 3 only (`GPL-3.0-only`). Each portable edition includes the project license and the notices for its bundled components. [License text](LICENSE) · [Source code](https://github.com/reon-nynes/url2spout)

Project, dialog and source-row icons use the Line / Regular artwork from [Coolicons by Kryston Schwarze](https://github.com/krystonschwarze/coolicons/tree/f60bc6d693fb50092ee6970d9089f6961047bbec/icons/svg/line/regular).
