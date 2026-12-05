# url2spout audit follow-up

Audited on 2026-12-05 at commit `caebab9`. The audit assumed one Windows operator running a few live overlays, sometimes with both editions open under the same account. Numbers match the audit report. Check a box when the fix and its regression check are complete.

## Must fix

- [ ] **1. Keep WebView2 callbacks in an app-owned queue.** The [window message handler](native/webview2.cpp#L850) treats message data as an owned callback. An unexpected message from another process at the same Windows integrity level can crash the host and stop every WebView2 sender. Use the message only to wake the browser thread. Check that an empty wakeup does nothing and that queued commands still run once, in order. Found by inspection.

- [ ] **2. Preserve workspace edits from concurrent instances.** [Workspace writes](src/workspace_state.rs#L332) replace shared files using each instance’s in-memory copy. In a two-writer check, saving project B reset project A’s zoom from 2× to 1× and erased its restart list. Lock each shared file across the read, merge, and replace steps. Merge only the records or preferences edited by that instance. Keep the two-writer case as a regression test.

- [ ] **3. Detect project files changed since opening or saving.** [Project Save](src/ui/project_session.rs#L381) can overwrite a newer copy without warning. Open one project in both editions, add a source and save in A, then edit a label and save in B. B’s copy omits A’s new source. Track the on-disk revision and offer Save As or an explicit overwrite on conflict. Verify that canceling preserves both the newer file and B’s running outputs.

- [ ] **4. Let WebView2 pixel capture start while page resources are still loading.** The [capture callback](native/webview2.cpp#L539) and [timer](native/webview2.cpp#L707) wait for navigation to finish. With one image request held open for six seconds, an animated overlay passed the moving-frame check on the GPU path. Pixel capture passed only after the image request finished. Let playing sources capture once the document starts rendering. Test the delayed image and retain the existing protections against stale frames and blank first frames on paused sources.

- [ ] **5. Reopen the current page when CEF falls back to pixels.** [Fallback](native/browser.cpp#L112) creates a [replacement browser](native/browser.cpp#L75) using the last address supplied by the app. If the operator clicks from `/lobby` to `/live` inside the preview, fallback can reopen the lobby. Capture the current main-frame address before closing the browser and tell the operator that the reload can reset page state. Test fallback after following a link inside the preview. Fallback was observed during the audit. The address loss was identified by inspection.

## Should fix

- [ ] **6. Detect same-length damage in the portable runtime cache.** The [warm-launch check](portable/src/main.rs#L42) accepts an extracted file if it exists and has the expected length. A damaged UI DLL can therefore survive every restart. Verify launch-critical files against known digests. Extend the [portable repair test](scripts/test-portable.ps1) to change a cached file without changing its length and confirm that the launcher restores it.

- [ ] **7. Stage each CEF version in a fresh directory.** The [release script](scripts/stage.ps1#L10) extracts upgrades over the previous SDK and [builds the package file list](scripts/stage.ps1#L68) from that directory. A file dropped upstream can still ship. Extract into a fresh directory named for the pinned version. Check that an upgrade build and a clean build package the same file list.

- [ ] **8. Forward double-clicks in Pointer mode.** The [mouse event encoder](src/browser_input.rs#L177) sends a click count of one on every press and release. A page control that requires a double-click cannot activate. Track repeated clicks on the same button using Windows timing and distance settings. Add a double-click-only control to the [pointer fixture](tests/fixtures/pointer.html) and exercise it in both editions.

- [ ] **9. Bound the memory used by undo history.** [History entries](src/history.rs#L80) retain whole source snapshots with no limit. One hundred size edits to a source with a 1 MiB data URL retain roughly 200 MiB of address text alone. Apply a retained-byte budget and discard the oldest entries when necessary. Verify the bound with a large address and confirm that recent edits can still be undone and redone.

- [ ] **10. Clear the browser cache without blocking the controls.** The [Settings button](src/ui.rs#L1547) waits on the desktop UI thread for up to [10 seconds in CEF](native/browser.cpp#L633) or [15 seconds in WebView2](native/webview2.cpp#L1175). Start the request asynchronously, disable the button while it is pending, and report completion in the UI. Verify that Pause and Stop still respond while cache clearing is pending.

## Nice to have

- [ ] **11. Delete the unused project-directory override in legacy settings.** No caller was found for [`Config::set_project_base`](src/config.rs#L92). Current projects use `ProjectDoc`. Remove the legacy field, setter, and one-use source helper, and call `Source::new` directly from `Config::add`. Keep the legacy import and relative-path tests passing. Estimated saving is 14 lines with no dependency change.

## Verification at the audited commit

- All 121 Rust tests passed in each of the default and verification builds. All 11 Python helper tests passed.
- An independent Spout receiver confirmed animated 1920 × 1080 output with premultiplied transparency from both rebuilt editions. WebView2 device recovery and dual output passed.
- The first CEF dual-output GPU run switched to pixels and failed its expected-path assertion. The isolated GPU rerun and forced-pixel run passed. The cause of the first fallback remains unknown.
- The audit did not run the full physical input suite, OBS integration, the 60-second benchmark matrix, a fresh release-package installation, or a second GPU. Third-party browser and SDK internals and the full historical design archive were outside the review.
