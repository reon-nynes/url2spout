# WebView2 capture experiment

The paired CEF and WebView2 measurements are recorded in [the original comparison](../../docs/verification/2026-12-01-webview2.md). The WebView2 host now builds from `native/webview2.cpp` using the regular staging script. The benchmark uses two independently named 1080p30 Spout outputs from identical animated HTML fixtures.

## Reproduce

Run the following commands in PowerShell 7 from the repository root, in an interactive Windows graphics session with the Evergreen Runtime installed. The release build stages both engines. To compare a historical build, pass its folder with `-AppDir`. Run the timed measurements sequentially to avoid competition between the two senders.

```powershell
./scripts/stage.ps1 -Release
./scripts/stage.ps1 -Release -Verification
./experiments/webview2/measure.ps1 -Engine CEF -Seconds 60
./experiments/webview2/measure.ps1 -Engine WebView2 -Seconds 60
```

The measurements write `target/comparison-CEF.csv` and `target/comparison-WebView2.csv`. Each process tree is checked before and after sampling. CPU usage is CPU time divided by elapsed wall time, expressed in logical cores. Memory is summed final working set, which can count shared pages more than once. Receiver CPU and memory are excluded. Profiles and receiver evidence are written to unique test directories under the current user's Temp folder.
