# Live browser preview and global undo

## Intent

Let an operator try different overlay sizes while watching the actual page reflow. Keep intermediate layouts out of the Spout feed. Let the operator retrace committed edits in the order they happened, even across sources.

## Approaches

Reuse the running browser page. Display its rendered content at the scale needed to fit the panel, independently of the viewport used for page layout. This preserves timers, animations and page state. The operator accepts a frozen outgoing frame during a drag. A second browser could keep the old layout animated on air but would consume more resources and could display different live data. Reading back the published texture would retain the existing CPU copy and could not show a layout withheld from the sender.

Use one chronological history for the app. A history per source was considered. The operator chose global ordering with automatic source selection so they can retrace the actual sequence of edits.

## Resize behavior

- On an active, visible preview, dragging a corner changes the real viewport at the current page scale. Preserve center-based resizing, Shift for proportions, alpha transparency and the checkerboard. Coalesce pointer updates so the browser can catch up without replaying stale sizes.
- Keep the sender registered at its committed dimensions and hold the last published frame throughout the drag. Release commits the final dimensions, saves once and resumes publication with a frame from the final layout. Esc restores the original viewport. A canceled or unchanged drag creates no history entry. Switching sources or hiding the window mid-drag cancels the operation.
- Keep paused sources paused and stopped sources stopped. For a paused sender, release saves the size and updates the local preview. The receiver keeps its previous frame and dimensions until Resume publishes at the committed size. A stopped source can still have its configured size edited. Hiding the preview must continue to suppress local preview work. Resizing the app window alone only changes how the preview fits in the panel.
- Target both editions. Proposed order is WebView2 first, followed by CEF. In WebView2, separate viewport updates from the existing capture restart and display the existing composition visual. For windowless CEF, display the browser frame before publication. Leave the choice of graphics interop to implementation. Verify each backend's normal GPU path and its existing fallback. A normal GPU preview should avoid the current readback to CPU and upload for display.

## Global history and shortcuts

- Record the source's stable ID and its committed properties before and after each successful change. Cover the display label, sender name, URL or local file, custom CSS, width, height, frame rate and page scale. One Apply is one entry across all changed fields. One completed corner drag is one entry. Selection, keystrokes in drafts, failed changes and no-ops add no entries.
- Ctrl+Z undoes the latest entry. Ctrl+Y or Ctrl+Shift+Z redoes it. On success, select the affected source even if another one was selected. Show the restored values and preview. Use the same validation, runtime update and settings save behavior as an ordinary edit. Only move the history cursor on a successful application. Undoing a URL restores its address and can reload the page. It cannot restore elapsed video time or remote state.
- A fresh committed edit clears the redo branch across all sources. Proposed scope is the current app session. Adding or deleting sources, start/stop, pause/resume and application settings are outside property history. Deleting a source removes only its entries from both sides of the history.
- Label the toolbar buttons Undo and Redo (撤销 and 重做 in Chinese). Show the shortcut and target source in the tooltip. Disable unavailable actions. A focused text editor gets its own typing undo/redo. Do not also trigger global undo from that keystroke. Disable global history commands during a drag or modal dialog. Use existing English and Chinese UI conventions.
- Preserve unrelated unapplied fields when navigating history. Keep drafts by source ID when selection changes automatically. Within a source, refresh fields changed by the history operation to their restored values and leave unrelated dirty fields alone. Display an error on a rejected history operation without consuming the entry or abandoning the current draft.

## Acceptance checks

1. Drag an animated responsive fixture across a CSS breakpoint and back. Observe reflow before release. A receiver should hold the original frame and dimensions until release, then receive only the final size. Repeat with Esc. For a paused sender, verify the saved size changes on release and the receiver size changes only on Resume.
2. Apply a URL and CSS edit to source A, then resize B. With A selected, Undo selects B and restores its size. Undo again selects A and restores both properties. Redo twice selects A then B and reapplies both edits in order. Save and reload the app to verify the final configuration.
3. Exercise no-op edits, invalid inputs, focused text undo, dirty drafts across sources, a new edit after Undo, and deletion of a source with history. None should undo an unrelated operation or silently discard unrelated draft fields.
4. Compare drag responsiveness and preview overhead to the current thumbnail path on the same animated page. Verify the normal GPU preview avoids the CPU readback, and hidden or minimized windows do no local preview work. No speedup has been measured yet.
