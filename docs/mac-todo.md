# Mac to-do: catch up with Windows (December 2026)

These features shipped on Windows and still need to be built in the Mac app. Run this in a Claude Code session on a Mac, from the repo root, on a fresh branch off `main`. Read `CLAUDE.md` first, then `docs/modules/clipmark.md` and `docs/modules/editor.md`.

The Windows code is the reference for behaviour and wording. The Mac app shares behaviour with it, not code, so build each item the Mac way (AppKit, SwiftUI and the existing `Preferences`), not as a line-by-line port. Each item names the Windows files to read.

Work through the items in order. Build and check each one before starting the next (see "How to check" below). Update `docs/modules/*.md` and `README.md` wherever behaviour changes. When everything is done, do the cleanup at the end.

## 1. Default editor tool (default: Box)

Today a new editor always starts on Arrow (`EditorModel.tool = .arrow` in `macos/Sources/Drawer/Cropmark/EditorWindowController.swift`).

- Add `Preferences.defaultTool`, stored by the tool's name, defaulting to `.box`. An older settings file with no value gets Box.
- Settings › Cropmark: a "Default tool" picker listing every tool except Crop and Ruler (Windows: `Tool::STARTING`).
- A new editor starts on that tool.
- Windows reference: `windows/tools/cropmark/src/annotations/model.rs` (`STARTING`), `windows/tools/cropmark/src/settings/mod.rs` (`default_tool`), `windows/drawer/src/settings_window.rs` (the Default tool row).

## 2. Split Rows without a collection (default: on)

- Add `Preferences.rowsIntoCollection`, default `true`.
- Settings › Cropmark: a new "Split Rows" section with the switch **Keep rows together as a collection**.
- Off: the Split bar hides its Into menu and name box, and its hint says the rows go to the history. The rows arrive in Clipmark's history as ordinary clips, row 1 on top (insert them in reverse order). The toast says "Sent N rows to Clipmark / They're at the top of the history".
- A row added to the history still has text, so it is still padded to at most 19 : 1 when pasted (`paste::photo_shaped`, the Mac equivalent in `ClipmarkController`).
- Windows reference: `RowBatch.collection` in `windows/tools/cropmark/src/split.rs`, `SplitMode.to_collection` and `collection_pickers` in `windows/tools/cropmark/src/editor/split_ui.rs`, `ClipStore::add_rows` in `windows/tools/clipmark/src/store.rs`, `hand_over_rows` in `windows/drawer/src/app.rs`.

## 3. Clipmark popup: two panes ("popup B")

Rewrite `macos/Sources/Drawer/Clipmark/ClipmarkPopup.swift` as the two-pane layout. The design canvas is https://claude.ai/artifact/9umLuLzcQd7FXNf1f3R9Fh (board "PopupSplit"). The Windows build is the latest version of it.

- Window about 920 × 620 points.
- **Left pane, 380 wide:**
  - the search box with the match count
  - filter chips: All, Text, Images, Files, Links, Pinned
  - a row of collection chips (see item 4)
  - a one-line list: glyph, title, and on the right the ⌘N keycap when the row is selected or hovered, otherwise a short age ("now", "10m", "3d") and the pin
  - grouped under Pinned, Today, Yesterday, Earlier while nothing is typed
  - rows are 40 high, or 56 with thumbnails (Images filter and collections)
- **Right pane:**
  - a header tile: glyph, title and "what it is" (`Text · 80 characters`, `Text · formatted · 1 character`, `Link · 19 characters`, `Image · 1280 × 720 px`)
  - the body: text in a scroll view; an image shown whole, fitted, from the full-size PNG (cache a few previews, capped at about 2048 px); a file list; a colour swatch
  - details: From / Copied / Pasted, or for a collection row Collection / Row / what Enter pastes
  - buttons: **Paste** (accent); Plain text (or Paths for files); Edit (not for files); Pin/Unpin (not for rows); Delete. For a collection row: Paste and Paste in order.
  - a footer of keycap hints: ⌘E Edit, ⌘1–9 Paste row, Tab Next filter, Esc Close
- **Opening selection:** when the popup opens, or the filter changes, with nothing typed, select the first *unpinned* clip (the newest under Today), not the first pinned one. When every listed clip is pinned (the Pinned filter), or inside a collection, select the first row. A search starts at the best match, pinned or not.
- Keep every existing key (↑↓, Page Up/Down, Tab, ↩, ⇧↩, ⌘1–9, ⌘P, ⇧⌫, Esc and the collection keys).
- Windows reference: `windows/tools/clipmark/src/popup.rs`, especially `start_row`, `what_it_is`, `short_age`, `detail`, `body`, `details`, `buttons` and `footer`. Its tests show the expected behaviour.

## 4. Collections on their own chip row

Collections must never mix with the history.

- Show them as a second row of chips under the filters, with a table icon. A chip reads `name · N` (N = number of rows).
- Clicking a chip lists that collection's rows, in order. Behaviour inside a collection is as today: paste, paste in order with ⌘↩, move a row with ⌥↑/↓.
- **Right-click a chip:** "Paste in order from row 1", and "Delete “name” and its N rows". The delete happens at once, without asking. If paste in order is running on that collection, stop it first.
- **Behaviour change:** a search from All no longer finds collection rows (today `rematch` lets them in when `filter == .all` and words are typed). Inside a collection, a search narrows its rows.
- Windows reference: `collection_chips` and `rematch` in `popup.rs`; `ClipEvent::DeleteCollection` in `windows/tools/clipmark/src/app.rs`.

## 5. Edit a clip before pasting

The edited content replaces the original.

- **Text:** ⌘E or Edit turns the preview into an editor (accent border). ⌘S or Save keeps the change (also ⌘↩ while editing), Esc cancels. Empty text can't be saved. While editing, the other popup keys are off and the search box doesn't take focus. Saving replaces the clip's text, drops its HTML/RTF formatting and recomputes its hash. If another history clip now has the same hash, merge the two: delete the other one and carry its pin over. A collection row keeps its row key as its hash (`rowKey`), because the hash column is unique.
- **Images:** Edit hides the popup and opens the picture in Cropmark's editor in clip mode:
  - the window title reads "Cropmark — editing a clip, W × H px"
  - an accent **Update Clip** button (checkmark) leads the toolbar, and Copy becomes an ordinary button
  - Split Rows is hidden
  - Update Clip renders the image with its markup, replaces the clip's image and thumbnail (keeping its text and, for a row, its collection and place), and closes. Toast: "Updated the clip", or "Couldn't update the clip" on failure.
  - If Cropmark is off, show a toast asking to turn it on.
- **Files:** no Edit button, and ⌘E does nothing.
- Hand-off goes through the shell like `SplitRowsBridge`: Clipmark asks to edit image N, `AppDelegate` opens Cropmark's editor, and the result comes back to `ClipStore`.
- Add `ClipStore.updateText(_:_:)` and `updateImage(_:_:)`, plus checks in `ClipmarkChecks.swift` (an edited text replaces the clip and merges a duplicate; an edited image keeps a row's text).
- Windows reference: `start_edit` and `save_edit` in `popup.rs`; `update_text`, `update_image`, `merge_duplicate` and `final_hash` in `store.rs`; `EditText`/`EditImage` in `clipmark/src/app.rs`; `for_clip` and `Action::UpdateClip` in `windows/tools/cropmark/src/editor/window.rs`; `hand_over_image_edits` in `windows/drawer/src/app.rs`.

## 6. Editor toolbar like Windows, and a minimum width

Make the Mac editor follow the Windows layout:

- Undo and Redo on the left.
- Then **Copy** (the one accent button), Save, Drag, Pin, Copy Text and Split Rows, each with its label.
- The zoom group on the right.
- The floating tool palette at the bottom, as now.

The design canvas has "EditorToday" and "EditorProposed" boards.

**No button may fold into an icon or hide in an overflow menu.** Set the window's minimum width (`window.minSize`, now fixed at 800 × 420) to the wider of:

- the buttons, the gap and the zoom group, plus margins
- the tool palette plus its margins

Measure it from the real views, because labels change ("Copy" → "Copied", Update Clip in clip mode). Update it when the measurement changes. If the window is already narrower, widen it, because raising `minSize` alone doesn't. Windows reference: `toolbar_width`, `apply_min_width` and `needed_width` in `window.rs`.

If `NSToolbar` can't promise "never overflow", replace it with a custom bar view that you size yourself.

## 7. Harness flags

Add to `DebugHarness` and to the harness list in `CLAUDE.md`:

- `--debug-popup --edit`: opens with the selected clip being edited.
- `--debug-editor img.png --for-clip`: the editor in clip mode, with Update Clip.
- Check that `--debug-popup --filter invoices` still opens the sample collection under the new layout.

## How to check

From `macos/`:

```sh
swift build
.build/debug/Drawer --debug-clipmark-checks          # every line PASS
.build/debug/Drawer --debug-split-checks
.build/debug/Drawer --debug-popup --quit-after 6     # then screencapture -x -o -l<ID> /tmp/popup.png and look at it
.build/debug/Drawer --debug-popup --filter invoices --quit-after 6
.build/debug/Drawer --debug-popup --edit --quit-after 6
.build/debug/Drawer --debug-popup --theme dark --quit-after 6
.build/debug/Drawer --debug-editor some.png --quit-after 6
.build/debug/Drawer --debug-editor some.png --for-clip --quit-after 6
.build/debug/Drawer --debug-settings 2 --quit-after 6   # the Cropmark page: Default tool, Split Rows switch
scripts/build.sh run                                  # release build into build/Drawer.app
```

Look at each grab, in light and dark. For the editor, open it narrow and check that it widens until every toolbar button shows in full. Don't send key presses or clicks to the harness (see `CLAUDE.md`). Ask the user to try editing text and images, and the right-click Delete, in the real app.

## Cleanup after the build

Do this when the work is finished and checked, before committing:

1. **Quit harness windows** you started: `pkill -f '.build/debug/Drawer --debug'`. Leave the real `build/Drawer.app` running if the user launched it.
2. **Delete test images and grabs** written outside the repo (for example `/tmp/popup.png`, `/tmp/editor*.png`). Remove any you put inside the repo; `git status` should show only source and doc changes.
3. **Clear harness settings:** the harness uses the UserDefaults domain `Drawer`, not the app's `local.cropmark`. Run `defaults delete Drawer` to drop test values such as the default tool and the collection switch. Never touch `local.cropmark`.
4. **Remove a harness Clipmark store** if a check wrote one to disk (look in `~/Library/Application Support/` for a `Drawer`/debug folder made during this session). Leave the real Clipmark history alone.
5. **Free build space:** `swift package clean` in `macos/` (or `rm -rf macos/.build`, which can take several GB). Keep `macos/build/Drawer.app`, the user's everyday app. Delete `dist/stage` if `release.sh` ran.
6. **Logi plugin:** if you built it, make sure no development `.link` file is left in the Logi Plugin Service's Plugins folder (`install.sh` removes it).
7. Check that `git status` lists only intended changes, and that `macos/Resources/Info.plist` and `windows/Cargo.toml` still have the same version.

Then commit on the branch, push, and open a pull request against `main` (merge only if the user says so). Delete this file in that pull request, or tick off what was done and leave what's left.
