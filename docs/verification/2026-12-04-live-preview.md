# Live browser resize on Windows

With local preview visible, the active page retains its JavaScript session and reflows during a corner drag. Spout holds the last published texture until the gesture commits. Escape restores the committed layout. Undo operates once per completed resize. With local preview hidden, the sender continues publishing at the committed size throughout the drag.

## Test conditions

Windows 11 Pro build 26200, Ryzen 7 7800X3D, RTX 5090 (driver 32.0.16.1088), 3840 × 2160 desktop at 150%. WebView2 Evergreen 158.0.4370.45 and CEF 150.0.25 (Chromium 150.0.7871.290). Baseline packages were staged from `f6ef61c`. All test hosts used disposable settings. Both engines used the same loopback responsive page for drag tests and the same local animated overlay for throughput.

## From pointer move to visible CSS reflow

A real Windows pointer moved the lower-right handle of a 1000 × 600, 30 fps page at page scale 1 across a CSS width breakpoint. The harness timestamps immediately before SetCursorPos, then samples a central desktop pixel through GetPixel until it turns green or one second elapses. After release both versions must show green. These are end-to-end screen samples. They include input dispatch, layout, composition and observation overhead. The comparison requested a one-second hold. Individual screen reads could extend the hold. The [raw drag samples](live-preview-2026-12-04/drag-screen-samples.csv) give the observed duration and receiver samples. Before the move the harness reads the active renderer path from host metrics. During the hold it waits 4 ms before each screen read. After confirming the cursor position and foreground window, it timestamps button-up immediately before sending the Windows mouse event and polls without a fixed delay. CPU samples bracket the hold. Each process-tree CPU read is timed at its midpoint and the CPU denominator uses the interval between those midpoints, recorded separately from the pointer hold. It excludes the test driver, receiver and Windows compositor. Each cell represents one gesture, so it cannot establish a typical or worst-case latency.

| Edition | Requested mode | Verified path | Baseline before release | Candidate move-to-visible (ms) | Hold CPU, old → new (cores) |
| --- | --- | --- | --- | ---: | ---: |
| WebView2 | GpuOverlay | GpuOverlay | Still purple | 76.23 | 0.165 → 0.165 |
| WebView2 | PixelOverlay | PixelOverlay | Still purple | 42.5 | 0.241 → 0.165 |
| CEF | GpuOverlay | GpuOverlay | Still purple | 126.12 | 0.231 → 0.225 |
| CEF | PixelOverlay | PixelOverlay | Still purple | 142.83 | 0.24 → 0.189 |
| CEF | Fallback | PixelOverlay | Unmeasured | 27.03 | 0.27 |

Additional forced-pixel CEF samples were 127.67 and 126.07 ms on the animated fixture, and 26.72 and 126.49 ms on a static page. All four verified the pixel delivery path.

### CEF paint defect found during measurement

Before `7e6645d`, a forced-pixel CEF candidate sometimes stayed purple until release. In one three-second hold the browser reported its new width at 40.63 ms. The window retained foreground for all 144 polls and the receiver held one frame. Another missed hold used both a physical screen pixel and a full composed-window bitmap. The bitmap contained zero green pixels and the center remained purple.

A [native callback trace](live-preview-2026-12-04/cef-stale-paint-trace.csv) identified the cause. CEF delivered the green CSS layout in an old 1000 × 600 software buffer after the requested size had become 900 × 649. No correctly sized paint arrived during that hold. The size check rejected the stale buffer. Once the newly laid-out area became static, Chromium could stop producing damage. The rejected frame never reached the sender.

A verification build then dropped the first eligible paint intentionally. Before the fix the screen stayed purple throughout a two-second hold. With the fix the same injected check passed five times, with first green samples at 126.27–243.43 ms. [Individual investigation runs](live-preview-2026-12-04/cef-paint-investigation.csv) include missed samples, foreground status, screenshot data where collected, and post-release results. On the old baseline one forced-pixel check also timed out waiting for green *after* release. An earlier three-second baseline repeat eventually showed green after release. The archived investigation used an end-of-hold sample taken before button-up and a 140 ms wait before post-release observation. Its archived intervals are labeled accordingly and do not establish an exact button-up-to-green latency. The release-only baseline has no meaningful pre-release latency.

A subsequent static-page test exposed the same issue on a separate code path. Undo saved the restored 1000 × 600 dimensions, but the external receiver stayed at 900 × 649 with the old green pixels. Commit `07d3cdf` also requests an eligible paint when history or the property editor changes the viewport. An [accelerated callback trace during an OBS-backed run](live-preview-2026-12-04/cef-accelerated-paint-trace.csv) later showed the same missing eligible paint in GPU mode. The requested size was 900 × 649. Only an old 1000 × 600 callback arrived during that held drag, with no fault injection.

The release includes `b7dda4f`, which uses one retry path for both CEF render modes. A missing correctly sized frame gets a new paint request at 100 ms intervals, with one pending task and at most 30 requests per viewport. An eligible paint stops further invalidations. A queued callback can wake once, observe completion and return. [Verification traces](live-preview-2026-12-04/cef-eligible-paint-checks.csv) confirm that GPU and pixel modes requested another paint when needed, with no retries after an eligible frame unless the viewport changed again. This changes local frame recovery without releasing the sender hold.

## Steady-state preview, sender and CPU measurements

Each engine ran eight ten-second configurations at 1920 × 1080 and 30 fps. Each row below gives process-tree CPU in core equivalents over the receiver interval. The two-source cases report one total for the tree. The selected source was the only one shown. Preview off used energy saving, leaving the sender active. The receiver counted newly observed publications, so sender fps and received frames over ten seconds need not agree exactly.

| Edition | Capture path | Sources | Preview on, old → new | Preview off, old → new |
| --- | --- | ---: | ---: | ---: |
| WebView2 | GPU | 1 | 0.185 → 0.126 | 0.15 → 0.133 |
| WebView2 | GPU | 2 | 0.197 → 0.242 | 0.182 → 0.178 |
| WebView2 | Pixel | 1 | 0.32 → 0.307 | 0.409 → 0.369 |
| WebView2 | Pixel | 2 | 0.69 → 0.547 | 0.689 → 0.642 |
| CEF | GPU | 1 | 0.248 → 0.177 | 0.089 → 0.182 |
| CEF | GPU | 2 | 0.218 → 0.295 | 0.168 → 0.284 |
| CEF | Pixel | 1 | 0.347 → 0.249 | 0.378 → 0.322 |
| CEF | Pixel | 2 | 0.562 → 0.525 | 0.503 → 0.492 |

The four [raw datasets](live-preview-2026-12-04/) retain per-source sender fps, receiver count, CPU, working set and preview reads. Preview reads are an app-wide count repeated on each source row. The baseline counted completed thumbnail reads. The candidate counts attempts before entering the thumbnail API, including failed calls. Native attachment describes the selected local preview. Pixel delivery can still perform a browser readback, PNG encode/decode or upload for the sender even when this local count is zero.

| Edition | Capture path | Sender fps, old → new | Frames received in 10 s, old → new |
| --- | --- | --- | --- |
| WebView2 | GPU | 29.93–30.02 → 29.93–30.2 | 298–300 → 299–301 |
| WebView2 | Pixel | 7.72–9.7 → 7.74–9.37 | 78–98 → 78–94 |
| CEF | GPU | 29.57–30.06 → 29.92–30.05 | 274–301 → 281–291 |
| CEF | Pixel | 29.6–30.01 → 29.91–30.06 | 273–292 → 283–300 |

All 16 candidate configurations recorded **zero local thumbnail attempts** during the measured interval. Native attachment was present at every steady-state sample for the selected source with preview enabled and absent with preview hidden. Baseline visible runs counted 32–40 completed reads across the two editions. Hidden runs counted zero on both builds.

CPU varied in both directions. For example, one visible GPU source on WebView2 used 0.185 → 0.126 cores, while two used 0.197 → 0.242. WebView2's forced PNG path still delivered only 7.74–9.37 fps in these runs despite its native local preview. CEF's forced pixel path delivered 29.91–30.06 sender fps. Its two-source visible run used 575.1 MiB of process-tree working set versus 592.1 MiB at baseline. These are single end-of-run readings. Each reported build contributed one ten-second interval per configuration. No confidence interval, GPU utilization or general CPU improvement can be inferred. A native presentation failure or an open modal can invoke CPU thumbnails separately from pixel-mode sender capture. The matrix does not measure sustained cost in that state.

## Receiver, history and distribution checks

- The locked Rust suite passed 29 library, five configuration and two page tests. The Python timing and Windows process-tree checks also passed.
- The external SpoutDX receiver sampled the committed width, height, frame ID and a pixel during held drags. No intermediate dimensions reached it. After release, output used the saved size under the existing sender name. During a paused resize the receiver kept the old frame until resume. Desktop checks exercised alpha cutouts, corner handles, clipping, modal overlap, selection, minimizing, Escape and loss of focus.
- On both staged editions a real keyboard sequence edited source A, resized B, then selected A. The first Ctrl+Z selected B and restored its old dimensions. The next Ctrl+Z selected A and restored its URL and CSS. Redo restored both edits in order. Restart kept the saved values and cleared history.
- Independent GPU and pixel receiver tests checked alpha and motion. Background and close-to-tray tests exercised two senders, minimize/restore, reconnection, name collisions, autostart and clean exit. Both packed EXEs passed cold launch, warm launch and repair of a missing UI DLL with a Chinese test profile in an isolated Local AppData directory.

The physical UI suite also had setup-only misses. In a CEF static-page run the preview did not return after switching from a stopped source. Metrics still showed it detached and no resize gesture had started. A separate attempt timed out during initial window fitting while the receiver already had the 1000 × 600 static picture. Neither attempt measured drag latency. One extra OBS-backed run stopped before its first drag because another HWND covered a planned click. The final harness waits for initial visible pixels, checks the sidebar selection and refuses to click through another window. The original causes of the setup timeouts were not established.

The two release ZIPs contained byte-identical copies of their staged hosts, Rust UI DLL and bilingual README. The CEF host DLL also matched, and each single-file EXE contained the corresponding ZIP byte for byte. [Package SHA-256 values](live-preview-2026-12-04/packages.csv) identify the final ZIPs and single-file EXEs. The visible-preview timing and steady-state measurements above were taken before the hidden-preview fix in `595aa2f`. The fix changes hidden drags only. Those measurements were not repeated on the repacked apps.

In separate checks on both final ZIP extracts, the animated sender remained at 1000 × 600 through each hidden drag. WebView2 showed 18 distinct sampled pixel colors before Escape and 17 before release. CEF showed 18 in each hold. Escape preserved the original dimensions. Release changed the receiver to 900 × 649 and preserved the browser session. The fake runtime also verified one normal native resize, save and undo entry on release, zero on cancellation, and preservation of manual Pause.

OBS core 33.0.3 with Off World Live Spout2 plugin 1.15.0 was exercised again against each final staged release in an isolated harness. One pinned receiver source stayed configured throughout 1000 × 600 → 900 × 649 → 1000 × 600 → 900 × 649 → 1000 × 600 on each GPU edition. The check observed the plugin's dimensions across repeated drags and restorations with no reselection. It did not open the OBS GUI or touch the user's profile. The separate SpoutDX receiver sampled dimensions and pixels throughout each hold.

## Reproduce

Run the following in PowerShell 7 on a Windows desktop with Python 3. Give the visible tests an unobstructed foreground window and leave the pointer and keyboard idle. The timing harness uses only the Python standard library. Run the commands sequentially so the benchmarks have exclusive access to the test desktop.

~~~powershell
cargo test --locked
python scripts/test_resize_timing.py
python scripts/test_desktop_probe.py
./scripts/stage.ps1 -Release
./scripts/stage.ps1 -Release -Verification
foreach ($e in 'webview2','cef') {
  ./scripts/benchmark.ps1 -AppDir "dist-$e" -Seconds 10 -Report "target/$e-candidate.csv"
  foreach ($mode in 'GpuOverlay','PixelOverlay') {
    ./scripts/test-live-resize.ps1 -Edition $e -FrameMode $mode -BreakpointOnly
    ./scripts/test-live-resize.ps1 -Edition $e -FrameMode $mode
    ./scripts/smoke.ps1 -Case $mode -AppDir "target/$e-verification"
    ./scripts/smoke.ps1 -Case LiveResize -FrameMode $mode -AppDir "target/$e-verification"
  }
  python scripts/test_resize_history.py $e
  ./scripts/background.ps1 -AppDir "dist-$e"
  ./scripts/background.ps1 -AppDir "dist-$e" -Tray
}
./scripts/test-live-resize.ps1 -Edition CEF -FrameMode Fallback
./scripts/test-live-resize.ps1 -Edition CEF -FrameMode PixelOverlay -StaticFixture
./scripts/test-live-resize.ps1 -Edition CEF -FrameMode PixelOverlay -StaticFixture -DropCefPaint -AppDir target/cef-verification
./scripts/test-portable.ps1
~~~

To verify the repaint sequence directly, set `$env:URL2SPOUT_TEST_TRACE_REPAINT='1'` in a test shell. Run `./scripts/test-live-resize.ps1 -Edition CEF -AppDir target/cef-verification -FrameMode GpuOverlay -BreakpointOnly -StaticFixture -DropCefPaint`, then repeat with `PixelOverlay`. The harness checks that retries occur only while a viewport is waiting for its first eligible paint.

To repeat the comparison, preserve a separate release build of `f6ef61c`. Run that checkout's original benchmark against its staged binaries for ten seconds per configuration, saving each engine's CSV before the next. For baseline latency, run the current desktop harness with `-BreakpointOnly -ExpectReleaseOnly -AppDir <old-distribution-directory>`. The previous implementation can only cross the breakpoint after release.

For the optional OBS check, extract the OBS Studio 33.0.3 x64 portable ZIP and the win-spout 1.15.0 x64 portable plugin ZIP into the same private directory. Pass that directory as the third argument to `python scripts/test_obs_resize.py webview2 dist-webview2 <directory>` and repeat with `cef dist-cef`. This check uses OBS 33's native ABI and an isolated configuration directory. It does not require running OBS Studio.
