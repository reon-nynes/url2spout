# Preview corners, size synchronization and status hints

At 150% Windows scaling, the [previous capture](../workspace-ui-2026-12-04/seams-webview2-browser.png) shows a few exposed checkerboard pixels next to the rounded handle. The corner regression first detects the old cutout at (456, 439). It also checks the original horizontal seam, the selection outline and all four handles.

The [WebView2 browser preview](browser-corners.png) and [CEF stream preview](stream-corners.png) show the result. Each engine passed the corner scan in both views with a 1920 × 1080 browser and a separately sized 1080 × 1080 stream. The external Spout receiver for each engine checked opaque and translucent marker pixels, including the first and last rows. The native preview displays the handle over an uninterrupted image. The captured texture and resize hit targets are unchanged.

Hovering the live corner in all four captures exposed the drag, Shift+drag and Escape actions to Windows UI Automation. The status bar shows each action in the theme accent followed by its description. See the [Chinese click hint](click-hint.png) and the [selected sync tool](linked-toolbar.png). On the light theme, Main and the linked chain both sampled RGB (207, 231, 220). The detached chain matched the toolbar at RGB (245, 244, 240).

## Repeat the checks

Stage both verification backends, then run these desktop tests sequentially on a display with fractional scaling.

```powershell
./scripts/stage.ps1 -Verification -Release
python scripts/test_preview_seams.py webview2 cef --out target/handle-proof
python scripts/test_workspace_chrome.py
```

Both normal and verification builds passed 118 Rust tests. The library passed strict Clippy. Running strict Clippy over all targets also reports two existing unnecessary clones in workspace-state test assertions. The Chinese and English Windows desktop UI checks passed. Both portable executables passed cold, warm and repair launches, and the extracted ZIPs passed the external Spout transparency and motion check.
