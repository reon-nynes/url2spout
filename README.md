# url2spout

A Windows x64 desktop app that turns web overlays into independent Spout2 video sources. The Rust and egui controls manage one WebView2 page per active source. Windows Graphics Capture takes frames from each page’s composition visual on the Spout sender’s Direct3D 11 device. If visual capture is unavailable, the host can upload pixels captured from the browser. Both paths require a D3D11-capable adapter.

## Run

Install the [Microsoft Edge WebView2 Evergreen Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if your PC lacks it. The app uses the shared Windows runtime. Double-click **url2spout-webview2-portable.exe**. The first launch verifies and expands its embedded runtime into `%LOCALAPPDATA%\url2spout\runtime\<payload-hash>`. Later launches reuse that build. One file is sufficient for distribution. The runtime cache, source settings and browser profile live on each Windows account. Each update has its own runtime directory. The folder distribution is also available as a ZIP. Extract its full contents before starting `url2spout.exe`.

Choose **Settings → Language → 简体中文** to switch immediately. The app remembers the choice. Source labels and sender names remain exactly as entered. The Windows file chooser follows the Windows display language.

1. Choose **Add source**, paste an HTTP or HTTPS URL, or select a local HTML file.
2. Adjust the sender name, output dimensions, frame rate, page scale or custom CSS. Select **Apply changes**.
3. Select **Start output**, then choose the displayed sender name in your Spout receiver. Use **Copy name** when configuring a receiver manually. In OBS, add a Spout2 Capture source using an installed Spout2 receiver plugin.
4. **Hide preview** disables the in-app preview. **Pause all** freezes the published images while the pages continue running. **Stop output** releases a source. Enable close-to-tray in Settings to keep publishing after closing the window.

Sources default to 1920 × 1080 at 24 fps. The status bar reports the active frame path and successful publication count. For a laptop with multiple GPUs, configure the receiving application to use the same adapter as the sender. Animated pages, canvas size and the number of active sources determine rendering cost.

The app saves settings in the current user's Local AppData folder under `url2spout/sources.json`. WebView2 keeps cookies and site storage in a separate `url2spout/WebView2` folder. Existing CEF users keep their sources, CSS and settings and may need to sign in to overlays again. **Clear browser cache** clears cached resources. Saved source URLs can include private tokens, so treat a shared settings file as sensitive.

## 中文快速开始

1. 请先确认系统已安装 Microsoft Edge WebView2 Evergreen 运行时，然后双击 **url2spout-webview2-portable.exe**，首次启动时会在当前用户的本地应用数据目录解压运行文件。打开 **Settings → Language**，选择 **简体中文**。
2. 点击 **添加来源**，输入网址或选择本地 HTML 文件。在 **属性** 中设置输出尺寸、帧率、网页缩放和自定义 CSS，然后点击 **应用更改**。窗口较窄时，可从预览上方打开 **属性**。
3. 点击 **开始输出**，在接收软件中选择预览下方显示的 **Spout 发送端**。**隐藏预览** 仅关闭本地预览，**全部暂停** 会冻结所有活动输出。

## Build and test

Use PowerShell 7, Rust's stable x64 MSVC toolchain, Visual Studio 2022 Build Tools with Desktop development with C++, Windows SDK 10.0.26100 or newer, CMake, Git, curl and tar. The staging script uses the pinned WebView2 SDK from the local NuGet cache or downloads it, then checks out the pinned Spout SDK into `target/deps`.

```powershell
./scripts/stage.ps1 -Release
./dist-webview2/url2spout.exe
```

The release build produces `target/url2spout-webview2-portable.exe` and `target/url2spout-webview2-windows-x64.zip`. The independent Rust launcher is built from `portable/Cargo.toml`. It requires Rust 1.89 or later. The ZIP and single-file executable include WebView2 SDK, Spout and Noto Sans SC notices. Both use the installed Evergreen Runtime.

```powershell
cargo test --locked
./scripts/stage.ps1 -Release -Verification
./scripts/smoke.ps1 -Case GpuOverlay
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
