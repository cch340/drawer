# Windows to-do: catch up with the Mac (December 2026)

These shipped on the Mac (pull requests #13 and #15, and the menu after them) and still need to be built in the Windows app. Run this in a Claude Code session on a Windows PC, from the repo root, on a fresh branch off `main`. Read `CLAUDE.md` first, then `docs/modules/clipmark.md`.

## 1. A search from All finds rows in collections

**Why:** All should mean all. Today a search from All on Windows finds only the history, so a value that's in a collection can't be found without opening each collection.

**What it should do:**

- With nothing typed, All still lists only the history. Collection rows never show there.
- When words are typed in All, the history's matches come first, by how well they match. Matching rows from every collection follow, also by how well they match, under one heading: **In collections**. (After, so a big table can't bury a recent copy.)
- The heading also shows when only collection rows match.
- A filter typed without words (`type:image`) lists the history only.
- The other filters (Text, Images, Files, Links, Pinned) search the history only. With a collection open, a search still looks only in that collection.
- The selection starts at the first match in the list.
- A row found this way can be pasted, edited, deleted, and pasted in order with Ctrl+Enter. It can't be pinned, and Alt+Up/Alt+Down do nothing, because its neighbours aren't listed.

**Where:** all in `windows/tools/clipmark/src/popup.rs`.

- `rematch`: `matches.retain(|i| clips[*i].collection == only)` drops the rows. For `Filter::All` with a non-empty `Query::words`, add the rows after the history's matches.
- `lay_out`: a search has no headings today. Add `Item::Header("In collections")` before the first collection row, when not in a collection. Check that scrolling to the selection still works, since it looks for a heading above the row.
- `keys`: Ctrl+Enter is allowed only inside a collection (`in_collection()`); go by the selected clip's `collection` instead. Keep Alt+Up/Down as they are. Ctrl+P must skip collection rows.
- `footer`: show the "Move row" hint only inside a collection, not for every collection row.
- The comments at the top of the file and in `rematch` say collections never mix with the history: update them.

**Tests:** `collections_stay_out_of_the_history_and_editing_text_follows_the_selection` expects a search in All *not* to list collection rows. Change it, and cover each rule above.

**Mac reference:** `rematch`, `lines` and `key(_:_:)` in `macos/Sources/Drawer/Clipmark/ClipmarkPopup.swift`, and the checks from "a search in All finds rows in collections" in `ClipmarkChecks.swift`.

**Docs:** update `windows/tools/clipmark/README.md` ("collections never mix with the history"), and remove the note in `docs/modules/clipmark.md` that Windows doesn't do this yet.

## 2. Typemark doesn't put a private copy back on the clipboard

**Why:** a snippet that's pasted takes the clipboard for 0.6 s, then what was there is put back. If that was a password from a password manager, it comes back without the manager's private mark, so other clipboard managers may keep it. And the manager may not clear it any more: most clear only what they put there, by checking that the clipboard hasn't changed.

**What it should do:** when the clipboard held a copy marked private, don't put it back. Leave the clipboard empty. Everything else is put back as now.

**Where:** `paste` and `restore_clipboard` in `windows/tools/typemark/src/app.rs`. The marks are `PRIVATE_FORMATS` in `windows/crates/win/src/clipboard.rs`, plus `CanIncludeInClipboardHistory` = 0, as Clipmark's `decide` treats them (`windows/tools/clipmark/src/capture.rs`). "Leave it empty" means clearing the snippet too, not skipping the restore.

**Tests:** a snapshot with each mark gives nothing to put back; an ordinary one gives its text.

**Mac reference:** `copyToPutBack` in `macos/Sources/Drawer/Typemark/TypemarkController.swift`, and `puttingBack` in `TypemarkChecks.swift`.

## 3. A submenu, with an icon, for each tool in the tray menu

**Why:** with every tool on, the tray menu is one long list. On the Mac it's now short, and each tool's items are one step away.

**What it should do:** the menu shows, in this order:

```
Cropmark      ▸
Clipmark      ▸
Typemark      ▸
─────────────
Settings…
About Drawer
Quit Drawer
```

- Each submenu holds the items that tool has today, in the same order, with their shortcuts, checkmarks and grayed-out items. Cropmark's keeps Delayed Capture as a submenu of its own.
- A tool that's switched off has no submenu. With every tool off, there's no line above Settings….
- No line at the end of a submenu.
- Each tool, and Settings…, About Drawer and Quit Drawer, has an icon: the same glyphs as Settings' sidebar (`Page::glyph` in `windows/drawer/src/settings_window.rs`, Segoe Fluent Icons), and a power sign for Quit. They must be readable in Windows' light and dark menus, and sharp at 150% and 200% scaling.

**Where:** `build_menu` in `windows/drawer/src/tray.rs`. For each tool that's on, make a `tray_icon::menu::Submenu` with the tool's name, let the tool fill it, and append it to the menu. The tools' `append_menu` functions (`src/app/tray.rs` and `src/app/mod.rs` in Cropmark, `src/tray.rs` and `src/app.rs` in Clipmark and Typemark) take a `&Menu`, so they need to take a `&Submenu` (or `&dyn IsMenu`, if its `append` is enough) instead. The calls for a tool that's off pass an empty menu so it forgets its old items: keep that. Item IDs and `TrayAction`s stay as they are. For the icons, muda (0.22, through `tray-icon`) has `Submenu::set_icon`, and `IconMenuItem` for plain items; both take RGBA pixels, so the glyphs have to be drawn to a bitmap first, in the menu's text color.

**Check:** the tools' menu tests still pass with a `Submenu`, and one for `build_menu`'s order if it can be built without the tray icon. Then ask the user to click through the real menu: each tool's items work, a paused history or snippets shows its checkmark, and a capture started from a submenu doesn't have the menu in the picture.

**Mac reference:** `makeMenu` and `makeMenu(for:)` in `macos/Sources/Drawer/AppDelegate.swift`.

**Docs:** "The tray menu" in `windows/README.md`, and the tray menu line in `windows/tools/clipmark/README.md`.

## 4. Export and import, to move to another device

**Why:** settings, snippets and clips can move between Macs in one `.drawer` file. With the same on Windows, they can move between a Mac and a PC too.

**What it should do:** the same as [modules/transfer.md](modules/transfer.md), which has the rules and the file format. Export… and Import… go on Settings' General page. What's particular to Windows:

- Import shows "Will be imported" and "Won't be imported" before it changes anything, as on the Mac (`Transfer.preview` and `leftOut`). From a Mac, that includes Tilemark's settings.
- `platform` is `windows`, and what only makes sense on another PC goes in `settings.windows` (shortcuts, Win+V, save folder, ignored and excluded apps). The Mac ignores it. Leave `settings.mac` alone when importing.
- `accent`: the file's `system` is `AccentChoice::Windows`.
- `html`: take the clipboard header (`Version:0.9…`) off when exporting, and make it again when importing.
- A snippet group's `onlyIn` from a Mac has app names without `.exe`: add it.

**Where:** a new module in `windows/drawer/src/`, `settings_window.rs` for the page, and a `restore` in `windows/tools/clipmark/src/store.rs`.

**Tests:** port `TransferChecks.swift`, and open a file made on a Mac, with and without a password. Then the other way: a file made on Windows opens on a Mac, both ways, with its snippets, formatting and images.

**Mac reference:** `macos/Sources/Drawer/Transfer/`, and `restore` in `Clipmark/ClipStore.swift`.

**Docs:** `windows/README.md`, and "Drawer on Windows can't open these files yet" in `README.md`.

## Not needed on Windows

Tilemark (window layouts) is for the Mac only: Windows has Snap.


Settings › General › Permissions is for the Mac only. Windows needs no permission to paste into another app or to capture the screen.

## How to check

From `windows/`:

```sh
cargo test --workspace --lib
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p drawer -- --debug-popup --show-in-captures   # sample clips and a collection: grab it and look
```

Don't run the real app or send key presses in an unattended session (see "Harness rules" in `CLAUDE.md`). Ask the user to try it in the real app: search from All for a value that's in a collection, then Enter and Ctrl+Enter on the row it finds.

Then commit on the branch, push, and open a pull request against `main` (merge only if the user says so). In that pull request, update `docs/platforms.md` (the rows, Still to do, and the Log) and delete this file.
