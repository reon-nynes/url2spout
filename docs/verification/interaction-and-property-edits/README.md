# Interaction tools and property confirmation

The [earlier Pointer screenshot](pointer.png) shows the active tool, fit control and zoom percentage with the interaction banner removed. The updated Chinese [linked](linked.png) and [independent](detached.png) captures show the same toolbar position with green and red chain icons respectively. The button has no border or fill in either state.

## Windows checks

- The bilingual workspace test checked the control order in wide and compact layouts, identical button positions for both link states, and the sync button in both states. The updated pixel check samples the glyph itself and verifies that both the rim and padding match the surrounding toolbar.
- The WebView2 and CEF Pointer tests switched from Browser to Stream and back. A trusted click reached the original page without reselecting Pointer. The independent Spout receiver also checked the output across the tool switch.
- In each edition, pressing Enter in the display name and width fields immediately changed the source. A loopback page reported its width, height and device scale while the scale control was still held. With an 800-pixel browser width, the page reported a CSS width of 364 at 2.2× and 250 at 3.2×. One Undo restored 1× without undoing the name or width. Redo restored the scale. Typing 2× updated the page before Enter and Esc restored the prior scale. Saving persisted the confirmed edits.
- Rust tests also cover an invalid address draft, untouched multiline CSS, independent dimension edits, locked dimensions, scale cancellation on source changes, and one history entry per completed scale gesture.

Run the desktop checks in sequence after staging the verification hosts.

```powershell
./scripts/stage.ps1 -Release -Verification
python scripts/test_page_scale.py webview2 cef
python scripts/test_pointer_tools.py webview2 cef
python scripts/test_workspace_chrome.py
```
