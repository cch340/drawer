# Sync

**Files:** `windows/drawer/src/sync/*.rs`, `shared/sync-cases.json`

The same snippets and settings on all of a person's devices, through a hidden folder in their own Google Drive. **Being built:** the merging rules and the kept copies are done on Windows. Sign-in, the Settings page and the Mac app aren't.

| File | Does |
|---|---|
| `doc.rs` | The format, and how two copies become one. Pure |
| `engine.rs` | What changed here, and what has to change here. Pure |
| `backup.rs` | The copies kept before sync changes anything |
| `cases.rs` | Runs the shared cases, and random changes on three devices (tests only) |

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

`cargo test -p drawer --lib sync`

## Google

Registered once, in the owner's Google Cloud project: Drive API on, External, only the `drive.appdata` scope, one **Desktop app** client for both systems.

- The client file is `~/.drawer-google/client.json`. **Never commit or print it:** this repo is public, and Google's terms don't allow credentials in open source projects.
- In **Testing**, only listed test users can sign in, and each sign-in lasts 7 days. Publishing needs a home page and a privacy page (drafts: `docs/index.html`, `docs/privacy.html`).
- Google deletes a client nobody used for six months, after an email.
