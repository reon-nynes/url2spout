# URL sources to Spout2

Design proposed for approval · December 1, 2026

## Purpose and scope

A Windows operator can paste a URL intended for an OBS Browser Source, or choose a local HTML file, and select its named video feed in another application that accepts Spout2. Several pages can run independently. OBS is optional and can serve as a receiver during testing. The user chose Rust for the application, egui for the controls, and direct Chromium embedding for web rendering. The screenshots supply the feature reference. The behavior and defaults below are proposed design decisions.

The first release targets Windows x64. It covers visual output from ordinary Chromium-compatible overlays, including JavaScript, animation, transparent backgrounds and relative assets in local HTML. Audio routing, OBS scene and recording APIs, scene composition, and interactive browser controls are outside the proposed first release. Page scripts run inside the browser sandbox. Local pages get ordinary browser file access rules.

## Approaches

- **Selected — embed Chromium using CEF.** Each running source gets a windowless browser and a Spout sender. CEF can deliver a Windows GPU texture or pixels in memory. The app ships a pinned, matching CEF runtime and its subprocess resources, so install size and browser updates are real costs. This approach fits a standalone URL-to-video tool.
- **Considered — embed libobs and obs-browser.** This brings the OBS browser plugin and its host integration, useful for overlays driven by scene or recording events. It also adds the OBS runtime and requires the app to supply meaningful OBS state. The user selected direct Chromium after discussing that trade-off.

## Operator workflow

1. Add a URL (HTTP or HTTPS, including localhost) or choose a local HTML file. Give the source a display label and a Spout name. Generate a readable unique sender name by default, with a short suffix for duplicates. Check conflicts with live senders, including external processes. Expose the actual registered name in the UI and in Copy Name.
2. Set canvas width and height in output pixels, target FPS, and page device scale. The proposed new-source defaults are 1920 × 1080, 24 fps and scale 1. A 720 × 1280 canvas at scale 2 should have a nominal 360 × 640 CSS viewport and still publish 720 × 1280 pixels. Round the logical viewport where necessary and fit the frame to the exact output size. Include landscape, portrait and 4K presets. Validate changes before applying them.
3. Start, stop, duplicate, reload or delete each source independently. Duplicate its settings into a stopped source with a distinct name. Apply editable CSS to the page and reapply it after navigation or reload. A global toggle can force transparent root and body backgrounds while preserving foreground content. Apply custom CSS after this default so the operator can override it.
4. The egui window has a source list, a selected-source preview and an inspector. Show sender name, output state, dimensions, target fps, frames published and latest error. Use a checkerboard behind the preview to make transparency visible. The checkerboard belongs only to the preview. Offer light and dark themes and global pause/resume. Pause freezes the last frame and keeps senders discoverable. While publication is paused, pages continue processing timers and network events. Resume publishes the current page state without replaying missed frames and affects only sources active before pause. Stop releases the browser and sender.
5. Energy-saving mode turns off the preview. Minimizing to the tray, hiding the window or selecting another source keeps active outputs running. Explicit Quit releases them. Global settings include new-source defaults, optional output on launch, forced transparency, tray behavior and browser cache clearing.

## Runtime and efficiency

Rust owns source settings, scheduling, runtime state and egui. Integrate CEF and the Spout2 SDK through maintained Rust bindings or a narrow native bridge where needed. One CEF runtime hosts multiple browser instances using its normal subprocess model. Keep browser callbacks and D3D device access coordinated, and keep browser rendering and Spout publication independent of egui repaint frequency.

**Preferred frame path.** On a compatible adapter, open CEF's per-callback shared handle with D3D11 and copy the frame to an application-owned texture within the callback's lifetime. Respect resource synchronization before CEF can recycle the texture. Publish the owned texture with SpoutDX. This path uses GPU copies and avoids per-frame GPU readback. Reuse allocations across frames of the same size. The preview consumes the latest frame of the selected source only, at a capped rate. Disabling it removes preview-specific copies, readbacks and repaints.

**Compatibility path.** If accelerated browser frames cannot be opened or delivered, recreate the affected browser in pixel-buffer mode and upload its BGRA frames to a D3D11 sender texture. Retain settings and report the active path. This fallback covers browser frame delivery. Successful output still requires a working Spout-compatible graphics device and receiver. Try the adapter shared by the browser and sender first. Surface a device or adapter error with enough detail to diagnose a receiver on another GPU.

Cap browser output at the requested rate. Publish new browser frames, allowing a static page to keep its last visible texture. Count actual publications. Keep only the newest pending frame per source so a slow receiver or preview cannot build a queue of obsolete frames. On resize, switch to the new texture when a correctly sized frame is ready. Preserve the configured sender name across restart and resize where available. An unexpected source failure must leave the other senders running.

## Persistence and recovery

Autosave source settings, CSS, global preferences and last-running source IDs to a versioned per-user configuration using atomic replacement. Use a single persistent Chromium profile for the first release. Pages from the same origin share cookies and local storage, including duplicates. Keep the profile and cache separate from application configuration. Cache clearing applies to the shared profile and retains cookies and local storage. Clear Cache removes cached web resources and preserves source configuration. URLs can contain private overlay tokens. Abbreviate URLs in the source list and omit query strings and fragments from diagnostic logs. When launch output is enabled, restart the sources that were active at the last clean exit. Otherwise launch with all sources stopped.

Distinguish browser loading, publishing, paused, stopped and failed states. A receiver can attach after the sender starts, detach and reconnect. A page-load failure should identify the affected source and offer Reload. Release native resources on stop, delete and quit. Recovery after device loss must either republish with the original source identity or show a specific recoverable error.

## Verification

Use the standard Spout receiver or OBS with a Spout2 receiver plugin. No specific downstream product is required.

- Run a transparent animated local overlay and an HTTP page with a moving frame counter as separate senders. Check discovery, independent selection and output dimensions. Place the overlay over black and white backgrounds to catch opaque clears, channel swaps and fringes on translucent edges.
- Disable preview, minimize, restore and switch selection. The receiver's frame counter must keep advancing. Pause and resume, then stop one source and confirm that the other keeps publishing. Verify reconnect and canvas changes in the receiver.
- Exercise accelerated and forced pixel-buffer delivery. Record actual path, adapter, resolution, requested fps, observed publication rate, CPU usage and memory use for one and two animated 1080p30 sources, with preview on and off. Compare behavior on the same machine. This is a proposed benchmark workload, not a hardware-independent performance guarantee.
- Reload a local page with relative assets, test CSS across reload, duplicate a live source, handle a sender-name collision, restart with and without automatic output, and confirm cache clearing preserves configuration.

## Left to the builder

Choose binding versions, UI rendering backend, the preview texture integration and the Windows packaging tool after checking compatibility with the pinned CEF runtime and Spout SDK. The first engineering milestone should establish that one transparent animated page reaches a real receiver through D3D11, then demonstrate the pixel-buffer fallback before expanding the UI. No performance measurement or receiver test has been run at the design stage.

Technical references are the [CEF render handler](https://github.com/chromiumembedded/cef/blob/master/include/cef_render_handler.h), [SpoutDX sender guide](https://github.com/leadedge/Spout2/blob/master/SPOUTSDK/SpoutDirectX/SpoutDX.pdf) and [OBS Browser Source plugin](https://github.com/obsproject/obs-browser).
