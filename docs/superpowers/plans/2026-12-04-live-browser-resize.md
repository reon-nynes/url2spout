# Live browser resize implementation plan

> For agentic workers, use the subagent-driven-development or executing-plans skill to work through the checkboxes.

**Goal** — Reflow the selected browser page during a corner drag and change the Spout feed once on release.

**Architecture** — Separate three sizes currently coupled in the UI and native hosts. The preview panel has a display rectangle, the running page has a provisional viewport, and the sender has a committed canvas. Display one existing browser instance through a clipped native presentation surface. During a resize gesture, hold publication and allow local rendering to continue.

**Tech stack** — Rust/egui with glow, Windows x64, WebView2 composition, windowless CEF, D3D11 and Spout2.

**Spec** — [Live browser preview and global undo](../specs/2026-12-04-live-preview-and-history-design.md). Use the [history plan](2026-12-04-global-source-history.md) for undo recording. Only the terminal commit flows through that path.

## Global constraints

- Keep center-based resizing, Shift for proportions, Esc to cancel, transparency and the checkerboard. Honor the existing 1–8192 pixel range and page scale.
- No intermediate sender sizes, page reloads for a normal drag, second browser, or GPU-to-CPU preview readback on the normal GPU path.
- Preserve the sender name, background output, stopped state and explicit pause. Hidden or minimized windows must do no local preview work.
- Ship both editions. Verify WebView2 first, then CEF, including their existing fallback modes.

## Review focus

1. Late capture callbacks or delayed publish retries must never send an intermediate layout after release.
2. Moving back to the original dimensions before release must clear the publication hold without recording an edit.
3. Losing focus, hiding, stopping or switching sources during a drag must release its hold and detach the old preview.
4. At fractional page scale and Windows display scaling, a preview must reflow at the intended CSS breakpoint and keep handles aligned.
5. A paused sender may hold its old dimensions long after the viewport changes. Resume must send a fresh frame at the committed size.

## File map

- `src/transform.rs` reports gesture phases. `src/ui.rs` owns selection, preview placement and final config commit. `src/native.rs` and `native/bridge.h` define matching C ABI fields.
- `native/webview2.cpp` owns browser bounds, visual attachment, capture generations and publication. `native/browser.cpp` owns CEF viewport, paint callbacks and publication retries. `native/graphics.{h,cpp}` owns D3D frame resources.
- Create `native/preview_surface.{h,cpp}` for native panel placement and CEF frame presentation. Add it to `native/CMakeLists.txt`. Keep browser-specific thread ownership in each backend.
- Add `tests/fixtures/responsive.html` and `scripts/test-live-resize.ps1`. Extend `tests/receiver/main.cpp` for continuous observation and `tests/support/AppWindow.cs` for window input/observation. Keep the existing driver and its published-thumbnail checks in `tests/support/driver.rs` working. Use `scripts/benchmark.ps1` for matched baseline and candidate runs.

### Task 1 — Capture baseline and specify observable gesture events

**Interface** — `Gesture` in `src/transform.rs` has Begin, Update([u32; 2]), Commit([u32; 2]) and Cancel. Return the display rectangle and ordered events from `Transform::interact`. A release at the starting size emits Cancel. Add `cancel(&mut self) -> Option<Gesture>` for external teardown.

- [ ] Before changing the renderer, stage the baseline with `./scripts/stage.ps1 -Release`. Run `./scripts/benchmark.ps1 -AppDir ./dist-webview2` and repeat with `./dist-cef`. Copy each `target/benchmark.csv` immediately to a separately named baseline result. Record hardware, display scale and runtime versions.
- [ ] Extend the existing synthetic egui drag tests with `live_gesture_` cases. Assert Begin precedes the first new size, holding stationary emits no duplicate Update, Esc emits Cancel, release emits exactly one terminal event, and returning to the starting size records no commit.
- [ ] Run `cargo test --locked live_gesture` and observe the missing phase information. Implement the interface while retaining existing geometry tests and release-only persistence.
- [ ] Run `cargo test --locked transform::` and commit when all four corners, Shift and cancel pass.

### Task 2 — Separate provisional viewport updates from publication

**Interface** — Extend both ABI tables and both host initializers together. Add `begin_resize(id)`, `offer_viewport(id,w,h)` and `end_resize(id,w,h,commit)` using u64 IDs, u32 dimensions and an integer commit flag. Begin and End are ordered barriers. Only the most recent pending Update is needed between them. End is harmless if no gesture is active. Ordinary property edits retain the existing resize entry point.

- [ ] Create the responsive fixture with a visible wide/narrow color change at 640 CSS pixels, a transparent patch and a moving marker. Extend the receiver to log sender identity, size, frame number and marker changes throughout a gesture. In the verification driver, assert a held 800 × 450 feed stays frozen while the browser moves to 500 × 450, then resumes at 500 × 450. Include same-size cancel, explicit pause/resume and an outstanding receiver lock.
- [ ] Extend `scripts/smoke.ps1` with a `LiveResize` case. Stage with `./scripts/stage.ps1 -Release -Verification` and run `./scripts/smoke.ps1 -Case LiveResize` against each verification directory via `-AppDir`. Confirm the new case first fails on missing provisional resize or a receiver assertion.
- [ ] Implement per-source provisional and committed dimensions in both hosts. Never release the sender to hold a frame. Keep operator pause and temporary hold independent. Drop stale work on cancel, commit and close. In WebView2 suppress publication/capture retries during the hold, update controller bounds on the browser thread and restart capture once at the settled size. In CEF validate paints against the latest viewport, invalidate on settle, and gate delayed sends as well as paint-triggered sends. Respect the existing fractional-DPR rounding. Publish only an eligible final frame.
- [ ] Wire UI teardown before source changes, stop, hide, minimize, or focus loss. For release call the shared property commit once. Avoid a second native resize for the same gesture if the terminal operation already applied it. A stopped source takes the configuration path only. On a rejected edit cancel the native transaction and restore the committed viewport.
- [ ] Repeat the smoke case on both hosts and run `cargo test --locked`. Compare the receiver log, saved config and history count. Commit when every terminal path releases the hold.

### Task 3 — Present the existing WebView2 visual in the panel

**Interface** — Append `place_preview(id, hwnd, panel, clip)` and `detach_preview(id)` in both ABI tables. Pass HWND as pointer-sized and rectangles as four physical-pixel edges with a documented client-area origin. Placement changes affect display only. Allow an unsupported result while bringing up CEF so both staged executables continue to run.

- [ ] Build a visible-window test in `scripts/test-live-resize.ps1 -Edition WebView2`. Drive the actual corner with pointer down, move, hold and release. Sample the panel for the CSS breakpoint color **before** release. Independently log the real receiver over the same interval. Use a separate visible UI process because the existing verification driver bypasses egui. Verify corner handles, alpha/checkerboard and that a popup over the preview is readable and clickable.
- [ ] Run the new test against the committed baseline path and confirm the panel cannot change breakpoint during the hold.
- [ ] Attach the page's existing composition visual beneath a display-only transform on the owning compositor thread. Continue capturing the unscaled page visual. Keep clipping, alpha background and overlay controls in the correct z-order. If using a native child surface, keep it input-transparent for resize and provide for egui popups and handles above it. Tie attachment lifetime to the selected, visible panel. Cache unchanged placement. Do not fetch a published thumbnail when presentation succeeds.
- [ ] Stage and rerun the visible-window test on the normal path and forced pixel fallback. Repeat with 125% Windows scaling and fractional page scale, window-only resize, pause/resume, Esc, switching sources, minimizing and restoring. Confirm original sender layout on cancel, no accidental page reload, and zero local preview work while hidden. Commit the working WebView2 path.

### Task 4 — Present CEF frames before publication

**Interface** — Use Task 3's placement ABI. Add `PreviewSurface::present(ID3D11Texture2D* frame)` inside the native graphics path. Consume the app-owned browser frame while valid on its owning device/thread. Keep the existing published image observable by the receiver tests.

- [ ] Add `-Edition CEF` to the same visible-window test. Confirm the old thumbnail path fails pre-release reflow. Exercise accelerated paint, forced pixel paint and automatic fallback.
- [ ] Present the browser frame to a composition swap chain on the source's D3D11 device. Keep the egui glow renderer unchanged. Feed the surface after browser-frame ingestion, even if publication is paused or held. Use CEF's existing CPU buffer on pixel fallback. Detach on selection change and handle device or browser replacement without retaining invalid handles.
- [ ] Run the same UI/receiver assertions, including high DPI, fractional DPR, hidden preview, focus loss and switching sources. Run the existing Lifecycle and Fallback smoke cases against both editions and DeviceRecovery against WebView2. Confirm no second browser is opened for preview and that the normal preview path never calls CPU thumbnail readback. Commit the verified CEF path.

### Task 5 — Compare responsiveness and verify delivery

**Interface** — Extend verification-only metrics in `src/ui.rs` and the visible-window harness with gesture time, presented layout transitions and local preview readbacks. Distinguish native presentation work from ordinary sender capture, which continues while the UI is hidden.

- [ ] Run matched baseline/candidate drags on the same fixture, hardware, scale and source fps. Report pointer-move-to-visible-breakpoint latency, CPU usage and receiver continuity. Repeat preview enabled/hidden on both editions using the baseline benchmark commands. Preserve separate CSVs. Report raw results and limitations rather than predicting a speedup.
- [ ] Run `cargo test --locked`, stage both portable editions and execute the live-resize and existing GPU/pixel, background/tray and portable regression checks. Include a real A/B source undo/redo sequence after a live drag. Assert no intermediate size reached the receiver, a resize contributed exactly one history entry, and Ctrl+Z switched to the correct source.
- [ ] Update both README quick starts and record results in `docs/verification/2026-12-04-live-preview.md`. Report any fallback-specific cost separately. Commit the measured results and docs after verification.
