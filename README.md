# url2spout

A Windows x64 desktop app that turns web overlays into independent Spout2 video sources. The Rust and egui interface manages one offscreen Chromium page per active output. Compatible GPUs share frames through Direct3D 11. The compatibility path uploads Chromium's pixel buffers to a D3D11 sender.

## Run

Extract the entire Windows release ZIP into one folder and launch **url2spout.exe**. Keep the Chromium DLLs, data files and locales beside the executable.

1. Choose **Add source**, paste an HTTP or HTTPS URL, or select a local HTML file.
2. Adjust the sender name, output dimensions, frame rate, page scale or custom CSS. Select **Apply changes**.
3. Select **Start output**, then choose the displayed sender name in your Spout receiver. Use **Copy name** when configuring a receiver manually. In OBS, add a Spout2 Capture source using an installed Spout2 receiver plugin.
4. **Preview off** disables the in-app preview. **Pause outputs** freezes the published images while the pages continue running. **Stop** releases a source. Enable close-to-tray in Settings to keep publishing after closing the window.

Sources default to 1920 × 1080 at 24 fps. The status bar reports the active frame path and successful publication count. For a laptop with multiple GPUs, configure the receiving application to use the same adapter as the sender. Animated pages, canvas size and the number of active sources determine rendering cost.

The app saves settings in the current user's Local AppData folder under `url2spout/sources.json`. The separate Chromium profile preserves site sessions. **Clear browser cache** clears cached resources. Saved source URLs can include private tokens, so treat a shared settings file as sensitive.

## Build and test

Use PowerShell 7, Rust's stable x64 MSVC toolchain, Visual Studio 2022 Build Tools with Desktop development with C++, a Windows SDK, CMake, Git, curl and tar. The staging script fetches the pinned CEF and Spout SDK into `target/deps`.

```powershell
./scripts/stage.ps1 -Release
./dist/url2spout.exe
```

The portable archive is written to `target/url2spout-windows-x64.zip`. Chromium and Spout notices are included. The production executable uses CEF's sandbox-enabled Windows bootstrap.

```powershell
cargo test --locked
./scripts/stage.ps1 -Release -Verification
./scripts/smoke.ps1 -Case GpuOverlay
./scripts/smoke.ps1 -Case PixelOverlay
./scripts/smoke.ps1 -Case Fallback
./scripts/smoke.ps1 -Case Lifecycle
./scripts/smoke.ps1 -Case Profile
./scripts/background.ps1 -Tray
./scripts/benchmark.ps1
```

Receiver checks require a Windows graphics session with a D3D11-capable adapter. Lifecycle and profile checks use Python 3 for a temporary loopback web server. Benchmarks launch the normal app and measure actual sender publications and distinct received frames over 60 seconds per configuration. Test profiles, probe results and build products stay under `target`. The design and implementation plan are under `docs/superpowers`.
