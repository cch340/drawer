# Export and Import

**Files:** `Transfer/*.swift`

Settings › General › Move to another device: Export… writes one `.drawer` file, Import… puts one's contents in. The file is meant for the Windows app too, which doesn't have this yet.

| File | Does |
|---|---|
| `TransferFile.swift` | The format, and the password. Pure |
| `Transfer.swift` | `gather` (what's here into a file) and `apply` (a file into here) |
| `TransferView.swift` | The Settings section and the two sheets |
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
- **Snippets** go into the group of the same name. An abbreviation already used here is left out. The untouched examples of a new Drawer (`SnippetLibrary.starter()`) make way.
- **Settings** replace the ones here. Values this version doesn't know are left out. The save folder is used only if this Mac has it. Tools are switched on last, since that may ask for a permission.
- **Shortcuts and app lists** are in `settings.mac`, because key codes and app names differ between systems. A file without it leaves them alone. A command the other Drawer didn't know keeps its shortcut unless another command took it.

## The format

JSON, version 1. Times are Unix milliseconds, bytes are base64, and anything missing is left as it is.

```
{ "format": "drawer-export", "version": 1, "platform": "mac", "exported": …,
  "settings":    { "appearance", "accent", "tools": {"cropmark": true, …}, "afterCapture", …, "mac": {…} },
  "snippets":    { "groups": […] },
  "clips":       [ { "kind": "text"|"image", "text", "image", "thumb", "html", "rtf", "width", "height", "source", "created", "used", "uses", "pinned" } ],
  "collections": [ { "name", "created", "rows": [clips] } ] }
```

- `html` is plain HTML, without the `Version:0.9…` header of Windows' clipboard.
- `accent` is `system` for the system's own accent color. `annotationSize` and the other choices are names, not numbers.
- A higher `version` is refused, with a message to update Drawer. Adding an optional field doesn't need a new version.

With a password, the file is `DRAWERX1`, the PBKDF2 rounds (4 bytes, big-endian), the salt (16), then the nonce (12), ciphertext and tag (16) of AES-256-GCM. The key is PBKDF2-HMAC-SHA256 of the password (UTF-8, NFC), 600,000 rounds, and the first 28 bytes are authenticated. A file asking for over 10 million rounds is refused.

## Checking changes

- `--debug-transfer-checks`: the file, the password, and merging into in-memory histories.
- `--debug-settings 0 --transfer export|import|windows|password`: a sheet over the samples.

To try by hand, with the real app:

- [ ] Export everything with a password, import it on another Mac (or user account): settings, shortcuts, snippets, pins, collections and images are there.
- [ ] A file with Typemark on, imported where it's off and Accessibility isn't allowed: Drawer's dialog shows after the sheet closes.
