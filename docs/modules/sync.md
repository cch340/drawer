# Sync

**Files:** `macos/Sources/Drawer/Sync/*.swift`, `windows/drawer/src/sync/*.rs`, `windows/drawer/src/sync_ui.rs`, `shared/sync-cases.json`

The same snippets and settings on all of a person's devices, through a hidden folder in their own Google Drive. On Windows since 1.5.0; the Mac has it from its next release. Signing in was tried with a real Google account on Windows and the Mac, and changes to a snippet went both ways between a real PC and a real Mac.

| Windows | Mac | Does |
|---|---|---|
| `doc.rs` | `SyncDoc.swift` | The format, and how two copies become one. Pure |
| `engine.rs` | `SyncEngine.swift` | What changed here, and what has to change here. Pure |
| `backup.rs` | `SyncCopies.swift` | The copies kept before sync changes anything |
| `settings.rs` | `SyncSettings.swift` | The settings that sync, by name |
| `google.rs` | `GoogleDrive.swift`, `LocalServer.swift` | Signing in, and the folder in Google Drive |
| `runner.rs` | `SyncController.swift` | When a sync runs, and what Settings shows. Google is asked in the background; snippets and settings change only on the event loop (the main actor) |
| `sync_ui.rs` | `SyncView.swift` | Settings › Sync |
| `cases.rs` | `SyncChecks.swift` | Runs the shared cases, and random changes on three devices |

## What syncs

- **On every device:** snippets and groups, appearance, the tools' options.
- **Between PCs, or between Macs:** shortcuts and app lists.
- **Never:** clipboard history, pinned clips and collections, permissions, Open at login, which tools are on, folders, microphone and camera, pausing, Win+V.

There's no password on the copy in Drive, and the Sync page has to say so.

## How it merges

- **Each device writes only its own file** and reads the others', so two never write the same one. A file holds all its device knows.
- **The newest change of each item wins.** An item is a group, a snippet or a setting. At the same time, the higher device id wins. A change is always later than everything its device has seen, so a slow clock doesn't lose it.
- **Changes are noted when they're made** (`record`), not when they're sent.
- **Deleted items stay as a mark**, or a device that was off would bring them back. A deleted snippet's text goes. A deleted group stays while a snippet added elsewhere is in it.
- **Editing knows nothing about sync.** The engine compares what's here with what was here after the last sync (`seen`).
- **Numbers aren't identity.** Each device numbers its own snippets, and a deleted one's number is used again (`another`).
- **Fields and values this version doesn't know are kept.** A value that can't be used here isn't sent back changed.

**Joining** (`match_up`): snippets from both are kept. With the same abbreviation (or, without one, the same text), the synced one is used. Synced settings replace the ones here. A new Drawer's examples make way.

**A file that can't be read** (snippets or settings) must be followed by `forget_snippets` or `forget_settings`. Otherwise everything missing would be deleted on every device.

**Saving order:** the state after `sync`, then the snippets and settings, then the state after `done`. A copy (`backup::keep`) comes before all of it; if it fails, nothing may change.

## The format

```
{ "format": "drawer-sync", "version": 1, "device": { "id", "name", "platform": "mac"|"windows" }, "synced": …, "left": true,
  "groups":   { id: { "at", "by", "deleted", "value": { "name", "enabled", "order", "onlyIn": { "mac": […], "windows": […] } } } },
  "snippets": { id: { "at", "by", "deleted", "value": { "group", "order", "abbreviation", "text", "expand", "pattern", "formatted" } } },
  "settings": { name: { "at", "by", "value" } } }
```

Times are Unix milliseconds. `left` marks a disconnected device. A higher `version` is refused; adding a field doesn't need one. Without a list of its own, a system uses the other's `onlyIn` with `.exe` added or taken off.

## The shared cases

Both apps must pass every case in `shared/sync-cases.json`. Each has made-up devices and steps: `sync` (`stop` cuts it short), `record`, `settle` (all sync until nothing changes), edits, and `expect…`. A rule that changes gets a case first.

`cargo test -p drawer --lib sync`, and `--debug-sync-checks` on the Mac, also run two devices against a pretend Google.

## When it syncs

Drawer looks for changes at most every 2 seconds and sends them 5 seconds after the last one. It syncs every 5 minutes anyway, and tries again 2 minutes after a failure. A device writes its file at least every 15 minutes, so the others show when it last synced.

`%APPDATA%\Drawer\Sync`, or `~/Library/Application Support/Drawer/Sync`, holds `google.dat` (the sign-in, encrypted), `state.json` and `Copies`. The first two go on Disconnect.

On the Mac:

- **The sign-in is locked with a key made from the clipboard history's** (`ClipStore.key(for:)`), which stays readable after an update. A Keychain item of its own could make macOS ask for the login password. Without that key, Connect… says why. (Windows uses DPAPI.)
- **Another Mac's state** (Migration Assistant, a backup) is noticed by the hardware's id, which stays in `state.json`. This Mac then becomes a device of its own, or two would write the same file.
- **Settings are in UserDefaults**, so there's no file that can be missing. `syncDevice` there has to match the state's device, or `forgetSettings` is called.

`--debug-settings 7 (8 on the Mac) --sync off|waiting|found|on|syncing|again|failed|leaving|versions` shows the page in that state over samples. Nothing signs in.

## Google

Registered once, in the owner's Google Cloud project: Drive API on, External, only the `drive.appdata` scope, one **Desktop app** client for both systems.

- Signing in: the system browser, a one-time address on `127.0.0.1`, PKCE and `state`.
- **Never call Google's `revoke`** when one device disconnects: it signs out every device of that person.
- The client is built in from `~/.drawer-google/client.json`, or from `DRAWER_GOOGLE_CLIENT` (the file's text; a repository secret on GitHub). Without it, Drawer builds but can't sync, and a tagged release fails. **Never commit or print it:** this repo is public, and Google's terms don't allow credentials in open source projects.
- In **Testing**, only listed test users can sign in, and each sign-in lasts 7 days. Publishing needs a home page and a privacy page (`docs/index.html` and `docs/privacy.html`, which GitHub Pages serves from `main` at `cch340.github.io/drawer`).
- Google deletes a client nobody used for six months, after an email.
