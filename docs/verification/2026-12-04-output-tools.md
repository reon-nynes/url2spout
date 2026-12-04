# Project and output tools on Windows x64

## What ran

The initial desktop and OBS matrix ran at `5331d53`. The final review changed Home settings, legacy import checks and clipboard shortcut ownership. The application and release packages finished at `cdff6e5`. The normal and verification Rust configurations each passed 106 tests (75 library and 31 integration). Both verification hosts ran optimized builds. The release packages were built separately with verification disabled.

The desktop ran Windows 11 Pro build 26200 on an NVIDIA GeForce RTX 5090 with driver 32.0.16.1088, at 3840 × 2160 and 144 DPI (150%). WebView2 used Evergreen 158.0.4370.45. CEF used 150.0.25 with Chromium 150.0.7871.290. Each physical suite used its own project and profile, a unique sender name and the real Windows desktop. The webpage observation server listened on loopback. The OBS check loaded libobs 33.0.3 and win-spout 1.15.0 into a separate test process with a temporary configuration.

The [Chinese unsaved-project prompt](output-tools-2026-12-04/unsaved-project-zh.png) shows its three right-aligned controls and the initial Save focus. The [selected run output](output-tools-2026-12-04/desktop-results.txt) records both sets of size observations, capture paths, real Pointer results, history replay and OBS transitions. The [package manifest](output-tools-2026-12-04/packages.csv) gives the exact size and SHA-256 of each Windows x64 deliverable.

The [final project and Main/Pointer run](output-tools-2026-12-04/desktop-ebbb569.txt) exercised both engines at `ebbb569`. It included Home settings and rejection of an unrelated JSON file while the original receiver continued to animate. The final change at `cdff6e5` handled two clipboard shortcut triggers being held simultaneously. Both release-mode verification hosts passed the physical Pointer suite again. The two-key permutations were checked with injected keyboard state, without using the system clipboard. The [final-build results](output-tools-2026-12-04/desktop-cdff6e5.txt) include the two Pointer runs and all eight production launches.

## Six acceptance scenarios

| Scenario | Observations and assertions |
| --- | --- |
| 1. Browser reflow and independent stream size | Browser corner drags crossed the responsive page's breakpoint, changed its reported viewport and turned its visible center green before release. A stream-only change kept a 1920 × 1080 CSS viewport while Spout received 1080 × 1080. The external receiver sampled red, green and blue corners, premultiplied half-alpha yellow and a fully transparent center. The static test then published 640 × 480 without a new browser capture. |
| 2. Independent dimensions and both sync directions | With the stream at 1080 × 1080, changing the browser to 1600 × 1080 left the stream independent. Manually making both 1600 × 1080 still left them independent. After either sync button, a browser edit changed both to 1920 × 1080 even after stream-side pan and zoom. The measurements below also check release, Redo and compact sync with unequal starting sizes. |
| 3. Page input and visible handles | At page scale 1.5, a 960 × 540 browser reported a 640 × 360 CSS viewport. At 200% preview zoom after panning, each page reported trusted pointer, drag, keyboard and wheel events. Form undo restored its text. The held keys and mouse buttons were released to the original source on switch and minimize. The page got no mouse-down from a visible handle drag. One undo returned to the saved geometry. The independent receiver compared every byte of the 640 × 480 stream across the Main-to-Pointer switch and then saw the button change color. The clipped-handle boundary also has a deterministic geometry test. |
| 4. Quiet view persistence, dirty discard and Save As | Navigation alone left file bytes and write time unchanged. Clean quit needed no confirmation. Restart restored the same 200% zoom and on-screen mark. Applying CSS turned the browser's computed corner color and the 1080 × 1080 received corner cyan. After further zoom and pan, Don't Save followed by restart produced a new page instance with the original red style, original project bytes and the later local view. Saving to another directory copied that view. After fitting the copy, reopening each file reproduced its own zoom and physical marker bounds, with both files byte-for-byte unchanged. The project dialog test separately validated the rebased local HTML paths. |
| 5. Redo, save point and equal-size relinking | Repeated zoom and pan between Undo and Redo preserved the pending stream resize. Undo back to the save point cleared the star and allowed direct quit. With both dimensions equal, a single Undo reverted each sync to Independent sizes, a Redo restored Sizes linked, and Undo returned to independent again. The same page instance and fixed-name receiver stayed connected throughout the size and history sequence. |
| 6. Dirty live project and destructive transitions | A continuous receiver checked 1920 × 1080 dimensions and changing pixel values across cancellation of Save As, New, an invalid Open, access-denied Save, hiding to tray, and tray Quit followed by Cancel. The last path, project bytes, dirty flag and output survived. A confirmed switch cleared history. The suite checked both languages and keyboard focus and dismissal of the three-button prompt. |

### Page and receiver dimensions on both hosts

For each row the test first waited for a timestamped frame of the expected size from the named Spout receiver. Only then did it issue a unique challenge to the page. The page read its viewport after receiving the challenge and echoed the token with its dimensions. A queued report or a previous token could not satisfy the check. The observer pinned the original fixture document before the size sequence. A new document request or a report from another instance invalidated the observation, even if the original page later answered. One receiver stayed connected throughout the stream-handle and history sequence. Another stayed connected throughout the two compact-toolbar syncs and their undos.

| Completed action | Browser CSS viewport | Received Spout texture |
| --- | --- | --- |
| Release the stream corner | 1920 × 1080 | 1008 × 976, matching the committed UI size |
| Undo the stream resize | 1920 × 1080 | 1080 × 1080 |
| Redo the same resize | 1920 × 1080 | 1008 × 976 |
| Compact Browser output → Sync to stream | 1080 × 1080 | 1080 × 1080 |
| Undo, then compact Stream output → Sync to browser | 1920 × 1080 | 1920 × 1080 |
| Undo either compact sync | 1920 × 1080 | 1080 × 1080 |

Each host returned 15 distinct challenge responses across these size and history sequences. Four focused regressions exercised late reports, replay of an old token, a new document while waiting for the receiver, and overlapping document sessions. The first CEF challenge run stopped at the foreground guard before CSS interaction. Its separate full rerun passed Main and Pointer.

The subscriber also checked the square frame and its four corner colors before release. Esc canceled a stream drag without changing the project bytes or save point.

## Capture, preview and external receivers

Capture mode and local preview are independent. `GpuOverlay` is the hardware capture path and `PixelOverlay` is the forced pixel-buffer path. Both can use direct composition for local display. In `DualOutput`, the driver deliberately rejected a placement with a missing HWND, sampled the fallback thumbnail and then placed and sampled the direct visual in a real window. During pause, the browser was cyan while the frozen stream remained red. Resume delivered cyan at the newly committed dimensions. The external receiver checked actual Spout pixels at each phase.

| Check | Page scale | WebView2 | CEF |
| --- | --- | --- | --- |
| Static DualOutput, GPU and pixel capture | 1 | Passed, paths 1 and 2, 11 and 26 publications | Passed, paths 1 and 2, 7 and 6 publications |
| Visible Main, direct and thumbnail preview | 1 | Both views went from direct placement to thumbnail reads in Settings and reattached afterwards | Same checks on both views |
| Pointer, clipped and panned desktop view | 1.5 | Passed, including full-frame receiver byte comparison | Passed, including full-frame receiver byte comparison |
| Visible browser corner, cancel, commit, pause and resume | 1 and 1.25 | GPU with OBS and forced PixelOverlay with separate Spout subscriber | GPU with OBS and forced PixelOverlay with separate Spout subscriber |
| Source-wide history and saved project recovery | 1 | Applied URL/CSS, resized a different source, replayed both steps and restarted | Same steps and on-screen pixel checks |

The full visible resize test checks that preview reads stay flat during direct presentation and while hidden. A pinned receiver stays attached and verifies the freeze during a visible drag, the new dimensions on release, and the original frame until resume during a paused resize. One page session identifier across all viewport reports checks for unintended browser reloads. The D3D11 graphics test checks hidden steady-state allocations and private frame copies. These counters do not measure end-to-end CPU or GPU performance.

Both hosts produced the same five distinct OBS source-size transitions with one fixed-name `spout_capture` source. After initial attachment it reported **1000 × 600 → 900 × 649 → 1000 × 600 → 900 × 649 → 1000 × 600**. The observer checked dimensions. The separate Spout subscriber checked frame content and continuity. Neither required manual source reselection. The history runs restored the second source's 1640 × 1232 resize on redo and the first source's applied blue CSS after restarting.

With the preview hidden, the browser handle test took a different path. During the hold the subscriber still saw moving frames at 1000 × 600. It saw 16 distinct center colors on WebView2 and 17 on CEF in each tested hold. Cancel kept that size. Commit changed the same receiver to 900 × 649. Neither action wrote the project file.

## Release packages

| Edition | Portable EXE | Folder ZIP | Result |
| --- | ---: | ---: | --- |
| WebView2 | 15,049,467 bytes | 14,468,347 bytes | Cold, warm, damaged-cache repair and extracted ZIP launch passed |
| CEF | 193,517,232 bytes | 192,936,112 bytes | Cold, warm, damaged-cache repair and extracted ZIP launch passed |

For all eight launches the independent subscriber verified a moving 1920 × 1080 BGRA image and premultiplied transparency. Each renamed launcher ran alone in a directory with Chinese characters. The cached editions remained separate and retained the Chinese profile. Each ZIP's SHA-256 matched the corresponding payload verified by the launcher. The ZIPs contained 9 and 245 entries respectively, included the updated README, omitted the receiver and graphics test binaries, and carried identical normal Rust UI DLLs. The normal UI digest differed from the verification DLL.

## Reproduce

Run the following in PowerShell 7 from the repository root on an unobstructed Windows graphics desktop. Let each physical test finish before starting the next.

```powershell
cargo test --locked --all-targets
cargo test --locked --all-targets --features verification
./scripts/stage.ps1 -Verification -Release
python scripts/test_desktop_probe.py -v
python scripts/test_page_observer.py -v
python scripts/test_project_session.py webview2 cef
python scripts/test_output_tools.py webview2 cef

$editions = 'webview2','cef'
foreach ($engine in $editions) {
    $app = "target/$engine-verification"
    ./scripts/smoke.ps1 -Case DualOutput -AppDir $app
    ./scripts/test-live-resize.ps1 -Edition $engine -FrameMode PixelOverlay -PageScale 1.25 -AppDir $app
    python scripts/test_resize_history.py $engine
    python scripts/test_obs_resize.py $engine $app target/obs-receiver-verification
}

$env:URL2SPOUT_HIDDEN_DRAG_ONLY = '1'
try {
    foreach ($engine in $editions) {
        ./scripts/test-live-resize.ps1 -Edition $engine -AppDir "target/$engine-verification"
    }
} finally { Remove-Item Env:URL2SPOUT_HIDDEN_DRAG_ONLY }

./scripts/stage.ps1 -Release
./scripts/test-portable.ps1 -Executable ($editions | ForEach-Object { "target/url2spout-$_-portable.exe" }) -Archive ($editions | ForEach-Object { "target/url2spout-$_-windows-x64.zip" })
```

The OBS path in this example points to a separate installation containing the matching core, D3D11 library, data and win-spout module. The OBS runner drives the same visible GPU resize test and observes the Spout source through libobs. It does not launch OBS Studio or alter its scenes. Neither streaming to a service nor recording an encoded video was exercised. The tests ran on one Windows GPU and one installed Evergreen version. Device-loss coverage uses a verification hook.

## Harness diagnostics

An initial thumbnail observation used the unsaved-project prompt. That prompt replaces the workspace, so there was no preview to sample. The final UI check opens Settings over a visible preview and requires both a thumbnail read and subsequent direct reattachment. A separate native test still forces an actual placement rejection.

One repeated desktop run saw the browser view and a dirty file after a rapid Undo and view-switch sequence. The test now waits for the save point and the selected side before reading the zoom. Another run stopped when the CEF window lost foreground ownership. The mouse guard prevented the click. The rerun launched the command-line receiver without a console window. These intermediate attempts are excluded from the passing observations.

The first hidden-drag attempt read an optional preference before its deferred write, and a later attempt timed out before the initial desktop color appeared. The wait now accepts an absent preference as the default false value and checks foreground ownership before desktop sampling. Both final hidden-drag runs passed.

The resize-history input driver checks its test HWND before every simulated key-down in text and shortcuts. Three tests with an injected keyboard changed focus midway through a string or chord, or held a key before the chord began. The driver sent no additional key-down after focus left, unwound its own modifier keys in reverse order, and left the pre-held key alone.
