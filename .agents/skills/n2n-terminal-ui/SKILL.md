---
name: n2n-terminal-ui
description: Build or fix N2N Terminal GPUI interactions, sidebar and tab views, split previews, keyboard focus, IME, fonts, themes and localized settings. Use for visible or input-routing defects.
---

# GPUI behavior

## Dragging and splitting

Trace pointer coordinates from the window into the pane area in `src/ui/panes.rs`. Reuse `drop_target` for both preview and release. The tab strip merges at a slot adjusted for the dragged item and pinned boundary. The body requests a split. Zoom disables these targets.

For a misplaced preview, compare the planned pane count, resulting sidebar width and final pane bounds before adjusting offsets. Align the split preview's left and right edges with the final tab highlight. Keep the overlay inside the content area so tab controls remain unobscured. Divider resizing follows `src/ui/layout.rs` separately. Preserve the initial grab offset and end the drag on release outside the handle or loss of capture.

## Focus and text

Distinguish the selected tab, GPUI focus and terminal focus reporting. Follow `Workspace::activate` and `report_focus` in `src/workspace/selection.rs`. Send focus out before focus in for clients that request it. A highlighted tab alone does not verify input routing.

For IME problems, check UTF-16 selection offsets against UTF-8 byte boundaries in `src/workspace/input.rs` and compare the caret with the active pane's painted origin.

## Appearance and localization

Trace live settings through `src/workspace/preferences.rs`. Separate terminal cell metrics from UI and sidebar typography. For stale labels, inspect the language and font keys in `src/ui/strip.rs` before forcing a repaint. Check menu widths with both languages and larger fonts. For divider visibility, compare idle and hover contrast against adjacent panes in both themes.

Use the [window and input checks](../n2n-terminal-test/SKILL.md) for the affected interaction.
