# Global source history implementation plan

> For agentic workers, use the subagent-driven-development or executing-plans skill to work through the checkboxes.

**Goal** — Undo and redo committed property changes across all sources, selecting the source affected on every successful replay.

**Architecture** — A Rust history module owns the chronological stacks. The editor routes Apply, resize and replay through a common runtime/configuration update. Each browser backend continues receiving ordinary source changes.

**Tech stack** — Rust, egui, the existing native runtime bridge and settings store.

**Spec** — [Live browser preview and global undo](../specs/2026-12-04-live-preview-and-history-design.md). This plan works with the existing release-only resize. The companion preview plan keeps its commit boundary.

## Global constraints

- One Apply or completed resize is one step. Selection, drafts, no-ops, failures, lifecycle changes and app settings add no entries.
- History lasts for the session. Persist committed source properties through the existing save path.
- Cover display label, sender name, URL or file, CSS, width, height, frame rate and page scale. Respect stopped and paused states, existing validation and English/Chinese UI conventions.

## Review focus

1. Deleting a target in the middle of a redo sequence leaves surviving entries ordered.
2. An old local file may disappear before replay. Failure preserves selection, draft and history.
3. A width-only change does not overwrite an unapplied frame rate in the same canvas.
4. A text undo, including in a numeric editor, cannot also execute global undo.
5. Changing sources automatically must preserve the draft of the source being left.

## File map

Create `src/history.rs` for entry order and draft merging. Register it in `src/lib.rs`. Change `src/ui.rs` for command routing, controls and localized labels. Reuse `Runtime::apply` in `src/runtime.rs` and the existing `Source` model. Put pure tests beside the new types and headless UI tests beside the UI controller. Update both quick starts in `README.md`.

### Task 1 — Chronological history and draft merging

**Interface** — `History::record(&mut self, before: Source, after: Source)`, `peek(&self, dir: Direction) -> Option<&Entry>`, `advance(&mut self, dir: Direction)`, `forget(&mut self, id: u64)`. Each entry owns the two snapshots of the same source. `Direction` is Undo or Redo. `merge_replayed(draft: &mut Source, from: &Source, to: &Source)` replaces only fields that differ between the two snapshots.

- [ ] Add tests named `undo_b_then_a_redo_a_then_b`, `noop_preserves_redo_new_edit_clears_it`, `forget_prunes_both_stacks_in_order` and `width_replay_preserves_dirty_fps`. Assert the target IDs are 2, 1, 1, 2 and that width returns to 1920 while draft fps stays 48.
- [ ] Run `cargo test --locked history::`. Confirm the new tests fail before implementation.
- [ ] Implement the interface in `src/history.rs`. Compare each canvas field separately. Store no browser objects or runtime state.
- [ ] Run the same tests and commit the passing history module.

### Task 2 — Apply and replay through one commit path

**Interface** — In `src/ui.rs`, add `commit_source(&mut self, next: Source, record: bool) -> Result<(), String>` and `replay(&mut self, dir: Direction) -> Result<(), String>`. Keep pending drafts indexed by stable source ID. Normal Apply and resize use recording mode. Replay applies a snapshot without recording a new action.

- [ ] Add tests for a single Apply changing URL and CSS, one completed resize, failed replay of a missing local file, replay onto a stopped source, and a cross-source replay with dirty drafts. Assert target selection changes on success, the restored properties reach the save path once, and errors leave the entry available. Compare the draft field values on both sources after switching back. Use a temporary config and controlled runtime callbacks.
- [ ] Run `cargo test --locked replay` with these test names prefixed by `replay_`. Confirm the new assertions initially fail.
- [ ] Route validation and runtime application through the common path. On rejection, report the error before changing selection or advancing history. On success update config, merge affected draft fields, save using existing behavior, then advance and select the target. Keep existing save-error reporting distinct from runtime rejection. Prune entries and drafts after confirmed deletion.
- [ ] Run `cargo test --locked`. Commit once the new and existing resize/config tests pass.

### Task 3 — Keyboard routes, buttons and user verification

**Interface** — Add `history_shortcut(ui_input: ShortcutInput) -> Option<Direction>` in `src/ui.rs`. The input captures the key chord, focused text editing, active modal and drag. Use one command handler for buttons and shortcuts.

- [ ] Add `history_shortcut_` tests for Ctrl+Z, Ctrl+Y, Ctrl+Shift+Z, typing in a URL/CSS/numeric editor, a modal and a resize drag. Test command dispatch with actual egui focus and event consumption as well as the chord mapping. A focused editor must see its keystroke once.
- [ ] Run `cargo test --locked history_shortcut` and confirm failure before wiring the controls.
- [ ] Label the buttons Undo and Redo, with the target source and shortcut in the tooltip. Disable the buttons when unavailable or blocked. Route each action at most once per input event. Property editing in the normal panel must still allow global commands outside focused text fields. Document session scope, shortcut focus and URL reload behavior in both README quick starts.
- [ ] Run `cargo test --locked`. In a staged app apply URL and CSS to A, resize B, select A, undo twice and redo twice. Verify selection, preview and property values on every step. Restart and check final saved properties and empty history.
- [ ] Commit the verified controls and documentation. No native preview changes are needed for this deliverable.
