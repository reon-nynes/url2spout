# Repository audit follow-up

All eleven findings from the 2026-12-05 audit of `caebab9` are closed. The numbers and priorities below match the original checklist in commit `c748b39`.

## Must fix

- [x] **1. Keep WebView2 callbacks in an app-owned queue.** The hidden window receives a wakeup with no callback pointer. The [queue check](tests/receiver/graphics_check.cpp) covers an empty wakeup, a failed post, FIFO order and exactly-once execution.
- [x] **2. Preserve workspace edits from concurrent instances.** A profile lock covers reading, merging and replacing shared state. Each writer applies its own edits to source views, restart lists and preferences. The [two-writer regression](tests/workspace_state.rs) checks that the two instances’ independent changes survive.
- [x] **3. Detect conflicting project saves.** Save checks the last known file revision while holding a directory lock. A conflict leaves the other copy on disk and the current edits and outputs intact. The [project session test](src/ui/project_session.rs) covers the conflict and saving a separate copy with Save As.
- [x] **4. Publish WebView2 pixel frames during page load.** A playing source can capture once document content starts loading. Revision checks still discard stale captures, and a source opened paused retains its initial-paint check. The [browser regression](scripts/test_browser_loading.py) keeps an image request open and checks for moving frames before releasing it.
- [x] **5. Keep the current page on CEF fallback.** The host captures the main frame’s current address before replacing the browser. The fallback notice explains that reloading may reset page state. The [navigation regression](scripts/test_browser_loading.py) follows a page-initiated navigation and confirms that fallback does not revisit the starting page.

## Should fix

- [x] **6. Repair same-length damage to a portable runtime.** Warm launches verify SHA-256 digests of packaged DLLs and executables. The [release-package check](scripts/test-portable.ps1) alters a cached DLL without changing its length, verifies restoration, and receives live Spout output from the repaired installation.
- [x] **7. Isolate CEF SDK upgrades.** Staging extracts each pinned archive into a fresh directory and publishes it under its digest. The [SDK upgrade regression](scripts/test_cef_sdk.py) compares the files after a simulated upgrade with those from a clean extraction, including a file removed in the newer SDK.
- [x] **8. Forward double-clicks in Pointer mode.** The input handler tracks the target, button, elapsed time and distance using Windows double-click settings. The [desktop test](scripts/test_pointer_tools.py) operates a double-click-only control in each edition and checks that the page receives a trusted event.
- [x] **9. Bound undo and redo history.** Both stacks share a 16 MiB budget for retained entries. The [history regression](src/history.rs) records edits to a 1 MiB address, verifies eviction, then undoes and redoes the retained edits. A single edit larger than the budget can be unundoable.
- [x] **10. Keep controls responsive while clearing the cache.** The UI runs one clear request at a time on a worker and reports the result. The [UI regression](src/ui.rs) holds the worker pending, pauses and stops an output, and verifies that a second clear cannot start.

## Nice to have

- [x] **11. Remove the legacy project-directory override.** [Legacy settings](src/config.rs) now construct a source directly. The unused override, setter and one-use helper are gone. The legacy import and project-relative path tests pass.

## Verification on the fix branch

- All 126 Rust tests passed in both the default and verification configurations. The portable launcher unit test and all 12 Python helper tests passed.
- Both browser loading regressions passed. Physical pointer tests passed on WebView2 and CEF, including trusted double-click activation and transparent Spout output.
- Both portable executables passed cold launch, warm reuse, missing-DLL repair and same-length-DLL repair. Both release ZIPs matched their tested payloads and produced animated, transparent output after extraction.
- The native receiver passed GPU output, lifecycle and simultaneous browser/stream output on both GPU and pixel paths in both editions. WebView2 also passed device recovery.
- The zero-source cache-clear smoke check failed once in each edition. Each passed on rerun with a fresh profile, including the subsequent restart. The cause of the intermittent failures was not established.
- Full desktop project workflows passed in both editions, including Save As, read-only save failure, output continuity, language switching and restart. The test waits for Windows to expose the translated controls after a language switch.
