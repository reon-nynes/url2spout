# Workspace controls and four-corner preview verification

## Settings

The width and height under **Settings → New-source defaults** share an aspect lock. With 1920 × 1080 defaults, editing the locked width to 1600 produces 1600 × 900. Changing the locked height back to 1080 restores 1920 × 1080. Turning the lock off allows an independent height edit. The toggle itself leaves a clean project clean. Existing sources and unapplied property edits keep their values.

Two egui tests exercise the button and both numeric inputs. One also closes and reopens Settings after rounding a 16:9 size to 77 × 43, then verifies that setting the height back to 1080 restores the original width.

The WebView2 desktop smoke test scrolled to the default dimensions and toggled the lock in [Chinese](workspace-ui-2026-12-04/zh-settings-bottom.png) and [English](workspace-ui-2026-12-04/en-settings-bottom.png). The scrollbar stayed below the fixed heading with a separate gutter alongside the button. The same smoke verified the [workspace toolbar](workspace-ui-2026-12-04/zh-wide.png), both directions of size synchronization, and the button at identical coordinates in each state. In the light theme the [linked chain](workspace-ui-2026-12-04/zh-sync-linked.png) had a green background (#23673F). The [broken chain](workspace-ui-2026-12-04/zh-sync-detached.png) matched the toolbar background (#F5F4F0).

## Four-corner preview

At Windows 150% display scaling, the five-point inset around a selection handle was 7.5 physical pixels high. Two independently clipped preview bands met inside a pixel, letting the checkerboard show through. The bands now meet on a whole physical pixel. The image still leaves room for the selection outline and the four handles. There is no overlapping band to darken translucent content.

The automated pixel scan fails on the [archived WebView2 capture](output-tools-2026-12-04/main-tools-webview2.png). Inside the red marker it finds RGB (158, 33, 33) at (490, 443), and inside the green marker it finds RGB (30, 161, 33) at (1113, 443).

The following captures passed the same scan on the physical Windows desktop at 144 DPI. Each used the direct preview with a 1920 × 1080 browser and an independently stretched 1080 × 1080 stream.

| Backend | Browser output | Stream output | External Spout receiver |
| --- | --- | --- | --- |
| WebView2 | [Four corners](workspace-ui-2026-12-04/seams-webview2-browser.png) | [Four corners](workspace-ui-2026-12-04/seams-webview2-stream.png) | Passed |
| CEF | [Four corners](workspace-ui-2026-12-04/seams-cef-browser.png) | [Four corners](workspace-ui-2026-12-04/seams-cef-stream.png) | Passed |

The desktop scan checks solid red, green, and blue, both checkerboard shades through the translucent yellow, the outline, and the handles. Each independent Spout receiver checked the first and last 180 rows of the square texture at representative columns, including the outermost rows, transparent pixels, and premultiplied yellow.

To repeat the live regression, stage the verification build and run `python scripts/test_preview_seams.py webview2 cef --out target/seam-proof` on a display where five logical points span a fractional physical pixel. To check a saved test screenshot without opening a window, pass `--capture <path>` and its DPI.

## Release checks

On branch `codex/project-files-output-tools`, source commits `9a7f990` and `e99e912` contain the defaults lock and preview fix. All 117 Rust tests passed in both normal and verification configurations. Formatting and library Clippy checks also passed.

Both Windows x64 portable executables passed cold, warm, and repair launches. Both ZIP files matched their tested launchers’ payloads and passed an extracted launch. The external Spout receiver verified transparency and motion for each launch. The [package manifest](workspace-ui-2026-12-04/packages.csv) includes byte sizes and SHA-256 hashes for the four release files.
