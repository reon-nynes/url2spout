# WebView2 capture experiment

A Windows x64 test host for comparing two independently named 1080p30 Spout outputs against the shipping CEF release. It loads the same Rust UI DLL (including its Chinese font), uses the same D3D11 Spout publisher, and uses the shared Evergreen WebView2 Runtime. The default application profile is separate from the CEF build. The host requires a Windows build supporting GraphicsCaptureSession.MinUpdateInterval, tested on Windows 11 build 26200. Install the Evergreen Runtime if it is missing.

Each WebView2 composition controller draws into its own Windows composition visual. Windows Graphics Capture obtains BGRA textures on the sender's D3D11 device. The capture hosts stay offscreen even while the egui control window is visible. The existing control window can be closed to the tray. Receiver timing uses changing pixels in the same local HTML fixture as the CEF benchmark.

This build is for evaluating the renderer. Cache clearing, device loss recovery and a software fallback are outside the experiment. Use the production CEF build for those capabilities.

## Reproduce

Run the following commands in PowerShell 7 from the repository root, in an interactive Windows graphics session with the Evergreen Runtime installed. Run the timed measurements sequentially to avoid competition between the two senders.

```powershell
./scripts/stage.ps1 -Release
./scripts/stage.ps1 -Release -Verification
./experiments/webview2/build.ps1 -Package
./experiments/webview2/measure.ps1 -Engine CEF -Seconds 60
./experiments/webview2/measure.ps1 -Engine WebView2 -Seconds 60
```

The measurements write `target/comparison-CEF.csv` and `target/comparison-WebView2.csv`. Each process tree is checked before and after sampling. CPU usage is CPU time divided by elapsed wall time, expressed in logical cores. Memory is summed final working set, which can count shared pages more than once. Receiver CPU and memory are excluded. Profiles and receiver evidence are written to unique test directories under the current user's Temp folder.
