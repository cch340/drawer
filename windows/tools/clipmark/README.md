# Clipmark for Windows

A clipboard history in the tray, part of Drawer next to Cropmark. It keeps what you copy (text, images, files), and a shortcut opens a searchable list that pastes back into the app you were using.

This is the first version (an MVP): capture, history, search and paste work; there's no Settings window yet.

## Build and install

From PowerShell, in the repo:

```powershell
windows\scripts\build.ps1 -Tool Clipmark        # release build, then copy to %LOCALAPPDATA%\Programs\Clipmark
windows\scripts\build.ps1 -Tool Clipmark -Run   # the same, then start it
```

From `windows\`: `cargo test -p clipmark`, and `cargo run -p clipmark` for a debug build.

## Using it

Press **Ctrl+Alt+V** in any app. The history opens below the text cursor (or the mouse pointer, in apps that don't report their cursor), with the search box ready.

| Key | Does |
|---|---|
| Type | Search. Words match anywhere; letters in order match too (`gcm` finds "git commit -m") |
| Up, Down, Page Up, Page Down | Move the selection |
| Enter | Paste into the app you were in |
| Shift+Enter | Paste as plain text (files paste as their paths) |
| Ctrl+1 to Ctrl+9 | Paste that row |
| Ctrl+P | Pin or unpin. Pinned clips stay at the top and are never deleted |
| Shift+Delete | Delete the clip |
| Esc | Close |

Double-clicking a row pastes it. The history closes when you click elsewhere.

**Search filters** (combine them with words): `is:pinned`, `type:text`, `type:image`, `type:file`, `type:link`, `type:email`, `type:color`, `type:path`, and `app:<name>` for the app it was copied from (`app:chrome`).

**The tray menu** (left- or right-click the clipboard icon): Show Clipboard History, Pause Clipmark, Clear History (keeps pins), Start at Sign-in, Open Settings File, Quit.

## What it keeps, and what it doesn't

- Text, images (as PNG, up to 20 MB) and file lists. When an app offers several, files win over text, and text over a picture (Office and browsers add a picture of copied text).
- Copying the same thing again moves it to the top instead of adding it twice.
- The 500 most recent unpinned clips are kept; pinned clips are always kept.
- **Never kept:** content an app marks as private (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, or `CanIncludeInClipboardHistory` = 0, which password managers set), copies from the ignored apps (KeePass, KeePassXC, 1Password, Bitwarden, Dashlane, LastPass by default), anything copied while paused, and Clipmark's own pastes.
- The popup stays out of screenshots and screen sharing, because it can show anything you've copied.

## Files

- History: `%LOCALAPPDATA%\Clipmark\history.db` (SQLite; local to this PC because it can hold large images). It isn't encrypted yet.
- Settings: `%APPDATA%\Clipmark\settings.json`. Edit it with the tray's **Open Settings File**, then quit and restart Clipmark. Fields: `shortcut` (`vk` virtual-key code and `mods`: 1 Alt, 2 Ctrl, 4 Shift, 8 Win), `maxClips`, `maxImageMb`, `paused`, `ignoredApps`.
- Start at Sign-in is a `Clipmark` value under `HKCU\...\Run`.

## Debug flags

The harness never watches or changes the clipboard, and never touches the real history or settings.

- `Clipmark.exe --debug-popup [--query text] [--grab-to file.png] [--show-in-captures] [--quit-after S]` opens the popup over a sample history at 120,120 and prints `WINDOW x,y,w,h "Clipmark" SHOWN_MS n HWND h`. `--grab-to` saves an image of the popup (only Clipmark's own window can be grabbed); it needs `--show-in-captures`, or the image is black.
- `Clipmark.exe --debug-read` reads the clipboard as it is, without changing it, and prints what Clipmark would do with it (no content is printed).

## How it's built

| File | What's in it |
|---|---|
| `src/app.rs` | The event loop: watching the clipboard, the shortcut, showing the popup, pasting, the tray |
| `src/capture.rs` | What to keep from a clipboard change (`decide`), image thumbnails |
| `src/store.rs` | The SQLite history |
| `src/search.rs` | Query parsing, filters and fuzzy scoring |
| `src/popup.rs` | The history window (egui) |
| `src/paste.rs` | Putting a clip back on the clipboard with Clipmark's marker |
| `src/model.rs` | Clips, and what a piece of text looks like (link, email, color, path) |
| `src/settings.rs`, `src/tray.rs`, `src/debug.rs` | Settings, tray icon and menu, the harness |

Shared code comes from `windows/crates`: the clipboard listener, reading and writing, focus and Ctrl+V (`drawer-win`), and the egui window host and look (`drawer-shell`), with cyan as Clipmark's accent.

## Known limits

- No Settings window: change the shortcut and limits in the settings file.
- Text is kept as plain text only (no formatting from HTML or RTF yet), so Enter and Shift+Enter paste the same for text.
- Pasting into an app running as administrator doesn't work unless Clipmark runs as administrator too (Windows blocks typing into it). The clip is still on the clipboard: press Ctrl+V yourself.
- The history isn't encrypted on disk.
- The shortcut can't be Win+V (Windows owns it).

## First-run checklist

Not yet checked by hand, because it needs a person at the keyboard. Run `windows\scripts\build.ps1 -Tool Clipmark -Run`, then:

- [ ] The clipboard icon appears in the tray and suits the taskbar theme.
- [ ] Copy text in Notepad, a link in a browser, an image (Snipping Tool) and files in Explorer: each appears at the top of the history.
- [ ] Ctrl+Alt+V opens the history below the text cursor in Notepad, and near the pointer in a browser.
- [ ] Enter pastes into Notepad, Word, a browser text box and VS Code; Ctrl+3 pastes the third row.
- [ ] Enter on a copied file list pastes the files in Explorer; Shift+Enter pastes their paths into Notepad.
- [ ] A pasted image appears in Paint and in a chat app.
- [ ] Copying in KeePassXC (or another password manager) adds nothing.
- [ ] Pause stops new clips; Clear keeps pinned ones; Start at Sign-in survives a sign-out.
- [ ] Clicking outside the history closes it, and Esc gives the focus back to the app.
