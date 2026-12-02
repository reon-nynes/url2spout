# WebView2 backend verification

Build `e20114b` uses the installed Evergreen WebView2 Runtime and publishes each source through its own D3D11 Spout sender. Testing used Windows 11 x64 build 26200, a Ryzen 7 7800X3D, an NVIDIA RTX 5090 and WebView2 Runtime 158.0.4370.45.

## Distribution

| Windows x64 build | Single EXE | Extracted app files |
| --- | ---: | ---: |
| Previous CEF release | 193,085,220 bytes | 452,977,695 bytes |
| WebView2 branch | 14,611,699 bytes | 23,689,531 bytes |

The WebView2 download is 92.4% smaller. These sizes cover the shipped app files and exclude the system-wide or per-user Evergreen installation and the browser’s per-user profile. The portable EXE has SHA-256 `32db6d382b687f4e936627ab96b56b2425d8a6ea0dbbb3febc486112794bebf0`. The folder ZIP is 14,030,579 bytes.

## Receiver and application checks

- A separate SpoutDX receiver verified moving 1920 × 1080 output with correctly ordered red and blue channels, fully transparent pixels and premultiplied half-alpha red on both the GPU and PNG pixel paths.
- A verification build forced Windows Graphics Capture initialization to fail. The sender switched to the pixel path and passed the receiver checks. A separate test injected a device-removed status, recreated the D3D11 sender and capture session, and verified that the receiver got fresh animation afterward. Physical adapter removal was outside this run.
- Live changes passed for pause/resume, custom CSS, reload, odd-sized 721 × 1279 output at 1.5× DPR, and stopping and reusing a sender name. A receiver-held Spout mutex froze the publication counter until the sender could write.
- Disk-cache clearing worked with zero sources and with active sources. A loopback server saw the cached asset fetched again. Cookies and local storage survived clearing and a full app restart.
- The release handled two sources, an external sender-name collision, minimize/restore, close-to-tray, receiver reconnect and clean quit. Its WebView2 renderer processes had integrity RID 0. Autostart followed the saved preference.
- The portable launcher passed cold start, warm reuse and repair of a missing UI DLL from a path containing Chinese characters. A separate single-file run loaded a loopback HTTP overlay and its relative stylesheet while a Spout receiver validated alpha and motion.
- The eight Rust tests, formatting check and Clippy with warnings treated as errors passed.

## Two simultaneous 1080p30 senders

Each receiver counted changes in an animated pixel marker for 60 seconds. The application preview was disabled in both conditions. CPU is logical-core equivalents for the host and its browser subprocesses. Summed working set can count shared pages more than once. The receivers and Desktop Window Manager are excluded. Results are from one run per window state on this machine.

| Control window | Changed frames, A / B | Received fps, A / B | CPU cores | Working set |
| --- | ---: | ---: | ---: | ---: |
| visible | 1800 / 1800 | 30 / 30 | 0.147 | 492.3 MiB |
| tray | 1800 / 1800 | 30 / 30 | 1.134 | 505.3 MiB |

Each process tree had eight processes throughout its interval. Closing to the tray preserved both feeds and increased CPU use by approximately one logical core. The earlier CEF comparison also observed higher host CPU use in the tray. The cause remains unverified.

Reproduce the timing with the production folder and verification receiver using `./experiments/webview2/measure.ps1 -Engine WebView2 -Seconds 60`. The [earlier CEF comparison](2026-12-01-webview2.md) uses the same fixture and receiver method.
