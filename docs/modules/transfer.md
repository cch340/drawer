# Export and Import

**Files:** `Transfer/*.swift`

Settings › General › Move to another device: Export… writes one `.drawer` file, Import… puts one's contents in. The Windows app reads and writes the same files (`windows/drawer/src/transfer.rs`, see "Windows" below).

| File | Does |
|---|---|
| `TransferFile.swift` | The format, and the password. Pure |
| `Transfer.swift` | `gather` (what's here into a file) and `apply` (a file into here) |
| `TransferView.swift` | The Settings section and the two sheets. The welcome window uses the import one too |
| `TransferChecks.swift` | `--debug-transfer-checks` |

## What goes in

| Part | On at first | Holds |
|---|---|---|
| Settings | Yes | Drawer's and every tool's, shortcuts, app lists |
| Snippets | Yes | The whole library, as in `snippets.json` |
| Pinned clips and collections | No | Text (with formatting) and images |
| The rest of the clipboard history | No | The same |

**A file with clips must have a password** (8 characters or more): the history is encrypted on disk, and an export mustn't undo that. For settings and snippets it's optional.

**Left out:** permissions, open at login and pausing (they belong to the device), and copied files (they're only paths).

## Importing

**The sheet says first what will come in and what won't** (`Transfer.preview`, then `leftOut` for the parts picked): how many snippets and clips are new, which abbreviations are taken, which tools get switched on or off, a save folder this Mac doesn't have, and what another system's file can't bring. Anything new that an import leaves out needs a note there.

- **Nothing here is deleted.** `clipsToKeep` raises Clips to keep when the file's limit would prune clips (up to the largest choice, 5000).
- **Clips first**, in one transaction (`ClipStore.restore`), so a failure leaves everything as it was. A clip that's here already isn't added again; it's pinned if either was. A collection with the same name and time is skipped, so importing twice adds nothing.
- **Snippets** go into the group of the same name. An abbreviation already used here is left out. One without an abbreviation (Windows) comes in unless the same text is here (`SnippetImport.identity`). The untouched examples of a new Drawer (`SnippetLibrary.starter()`) make way.
- **Settings** replace the ones here. Values this version doesn't know are left out. The save folder is used only if this Mac has it. Tools are switched on last, since that may ask for a permission.
- **Shortcuts and app lists** are in `settings.mac` (and `settings.windows` from a PC), because key codes and app names differ between systems. A file without the Mac's leaves them alone. A command the other Drawer didn't know keeps its shortcut unless another command took it. `settings.mac.textActions` says whether Text actions are on; an older file leaves that alone.

## The format

JSON, version 1. Times are Unix milliseconds, bytes are base64, and anything missing is left as it is.

```
{ "format": "drawer-export", "version": 1, "platform": "mac", "exported": …,
  "settings":    { "appearance", "accent", "tools": {"cropmark": true, …}, "afterCapture", …, "mac": {…}, "windows": {…} },
  "snippets":    { "groups": […] },
  "clips":       [ { "kind": "text"|"image", "text", "image", "thumb", "html", "rtf", "width", "height", "source", "created", "used", "uses", "pinned" } ],
  "collections": [ { "name", "created", "rows": [clips] } ] }
```

- `html` is plain HTML, without the `Version:0.9…` header of Windows' clipboard.
- `accent` is `system` for the system's own accent color. `annotationSize` and the other choices are names, not numbers.
- A higher `version` is refused, with a message to update Drawer. Adding an optional field doesn't need a new version.

With a password, the file is `DRAWERX1`, the PBKDF2 rounds (4 bytes, big-endian), the salt (16), then the nonce (12), ciphertext and tag (16) of AES-256-GCM. The key is PBKDF2-HMAC-SHA256 of the password (UTF-8, NFC), 600,000 rounds, and the first 28 bytes are authenticated. A file asking for over 10 million rounds is refused.

## Windows

`windows/drawer/src/transfer.rs` has the format, `gather`, `preview`, `left_out` and `apply`, with the same rules; `transfer_ui.rs` draws Settings › General › Move to another device (the panels open in the page, under the buttons). The password uses Windows' own cryptography (`drawer_win::crypto`: CNG's PBKDF2 and AES-GCM, `NormalizeString` for NFC), so the files match byte for byte in layout.

- `platform` is `windows`. `settings.windows` holds every Cropmark command's shortcut, Clipmark's and Typemark's, Win+V and Win+S, the save folder (with `~` for the user's folder), ignored and excluded apps, and Typemark's suggestions; it's written whole, so a shortcut missing from it was removed. The Mac ignores it, and `settings.mac` is left alone here. The exception is `textActions` (`on`, and `shortcut` unless it was removed): a file made before Text actions doesn't have it, and leaves them as they are. In it, `single` has the shortcuts of single actions (`search`, `tidyJson`, …), missing from older files in the same way. `openDrawer` (`shortcut`, unless it was removed), the panel's, works the same way.
- The save folder is used only if it's on one of the PC's drives (`local_folder`). A path like `\\server\share` is refused before anything touches it: just asking whether it exists has Windows sign in to that server, and the file may come from anyone. Do the same with any path a file brings.
- `accent`: Windows' own accent color is `system` in the file.
- `html`: Windows' clipboard header (`Version:0.9…`) is taken off on export and made again on import (`plain_html`, `clipboard_html`).
- A snippet group's `onlyIn` from a Mac gets `.exe` added (`Library::merge`); the Mac takes it off.
- Screenmark's microphone, camera and showing shortcuts are never taken from a file, as on the Mac.
- From a Mac, "Won't be imported" also lists Tilemark (Windows has Snap). Windows needs no permissions, so that note is "Open at login and pausing".
- Clips are added with `Store::restore`, in one transaction.

Checks: `cargo test -p drawer --lib transfer` (the file and password, a sealed file laid out as the Mac makes it, HTML, clips, settings and snippets), `-p drawer-win --lib crypto` (published PBKDF2 and GCM vectors), and `--debug-settings 0 --transfer export` or `--transfer import --file f.drawer` to see the panels over the samples.

## Checking changes

- `--debug-transfer-checks`: the file, the password, and merging into in-memory histories.
- `--debug-settings 0 --transfer export|import|windows|password`: a sheet over the samples.

To try by hand, with the real app:

- [ ] Export everything with a password, import it on another Mac (or user account): settings, shortcuts, snippets, pins, collections and images are there.
- [ ] A file with Typemark on, imported where it's off and Accessibility isn't allowed: Drawer's dialog shows after the sheet closes.
- [ ] Export everything with a password on Windows, import it on a Mac, and the other way: snippets, formatting, pins, collections and images arrive; shortcuts and app lists stay as they were.
