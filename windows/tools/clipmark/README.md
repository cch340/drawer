# Clipmark for Windows

A clipboard history, one of the tools in Drawer (next to Cropmark). It keeps what you copy (text, images, files), and a shortcut opens a searchable list that pastes back into the app you were using.

This is the first version: capture, history, search and paste work, with settings in Drawer's Settings window.

## Build and install

Clipmark is part of `Drawer.exe`; it isn't a program of its own any more. From PowerShell, in the repo:

```powershell
windows\scripts\build.ps1        # release build, then install to C:\Program Files\Drawer (Windows asks once)
windows\scripts\build.ps1 -Run   # the same, then start it
```

From `windows\`: `cargo test -p clipmark` for its tests, and `cargo run -p drawer` for a debug build of Drawer.

## Using it

Press **Ctrl+Alt+V** in any app. The history opens in the middle of the screen the mouse pointer is on, with the search box ready. It has two panes: the list on the left (search box, filters, a row of chips for collections, the clips), and the selected clip on the right, large, with where it came from, when it was copied and pasted, and buttons: Paste, Plain text, Edit, Save as snippet (text clips, while Typemark is on: it becomes a Typemark snippet, opened in the Snippets window to give it an abbreviation), Pin and Delete.

| Key | Does |
|---|---|
| Type | Search. Words match anywhere, as typed. With **Fuzzy search** on (Settings › Clipmark; off by default), letters in order match too (`gcm` finds "git commit -m") |
| Up, Down, Page Up, Page Down | Move the selection |
| Tab, Shift+Tab | The next or previous filter: All, Text, Images, Files, Links, Pinned (or click one) |
| Enter | Paste into the app you were in, with its formatting (bold, links, tables) if it was copied with some |
| Shift+Enter | Paste as plain text: no formatting, and files paste as their paths |
| Ctrl+1 to Ctrl+9 | Paste that row |
| Ctrl+P | Pin or unpin. Pinned clips stay at the top and are never deleted |
| Shift+Delete | Delete the clip |
| Ctrl+E | **Edit** the clip before pasting. Text is edited in the right pane (Ctrl+S or Save keeps it, Esc cancels); the edited text replaces the clip, without its formatting. An image opens in Cropmark's editor: **Update Clip** there replaces the picture. Files can't be edited |
| Esc | Close |

Double-clicking a row pastes it. The history closes when you click elsewhere.

**Table rows from Cropmark.** Cropmark's editor can split a screenshot of a table (Excel, a web page) into one image per row (**Split Rows** in its toolbar). The rows arrive here as a **collection**: a chip on its own row under the filters. Choosing the chip lists its rows in table order, each titled by its text (a search there looks only in that collection); right-clicking it offers **Paste in order**, **Read the text again** and **Delete**. Read the text again is for rows whose text was misread when they were split (by an older version, say): it corrects the misread words and leaves the pictures, the columns and what was right as they are. A message says how many rows it corrected. Collections are kept until you delete them (there, or in Settings › Clipmark): clipping limits and Clear History leave them alone. With Settings › Cropmark › Split Rows › **Keep rows together as a collection** off, rows arrive in the history as ordinary clips instead.

| In a collection | Does |
|---|---|
| Type | Search the rows |
| Enter | Paste the row (as an image, text or both: Settings › Clipmark › Table rows). A long thin row is pasted with a little blank margin above and below, so chat apps such as Telegram send it as a photo, not a file |
| Shift+Enter | Paste the row's text: its columns separated by tabs, so it lands in a spreadsheet's cells |
| Alt+Up, Alt+Down | Move the row up or down (for pasting in a different order) |
| Ctrl+Enter | **Paste in order** from this row: it's pasted now, and each time you press Ctrl+V in any app the next row is ready. A small panel at the bottom of the screen says which row is next; Esc (or its Stop) ends it, and so does the last row |

The history never lists collection rows, but words typed in **All** find them too, ranked with the history's matches by how well they match (on an equal match, the history comes first). A row found this way can be pasted, edited, deleted, and pasted in order with Ctrl+Enter, but not pinned or moved. The other filters, and a filter typed without words (`type:image`), search the history only.

While nothing is typed, clips are grouped under Pinned, Today, Yesterday and Earlier, and the newest unpinned clip is selected (pinned clips sit above it); a search lists them by how well they match. The Images filter and collections show thumbnails; the right pane shows the whole picture.

**Search filters** (the chips under the search box add them, or type them, with words): `is:pinned`, `type:text`, `type:image`, `type:file`, `type:link`, `type:email`, `type:color`, `type:path`, and `app:<name>` for the app it was copied from (`app:chrome`).

**The tray menu** (Drawer's icon) has a Clipmark submenu with Show Clipboard History, Pause Clipboard History and Clear Clipboard History (keeps pins).

**Settings** (Drawer's Settings window):

- **Clipmark:** keep clipboard history (off pauses it), hide from screenshots and screen sharing (on by default), fuzzy search (off by default), clips to keep (100 to 5000), Clear History, and the apps whose copies are never kept.
- **Shortcuts:** the history's shortcut (Ctrl+Alt+V by default; click it and press new keys), and **Win+V opens it too**. Win+V is Windows' own clipboard-history shortcut, so turning this on tells File Explorer to leave Win+V alone; that takes effect when Explorer restarts (Settings has a button) or you sign in again. Details in [windows/README.md](../../README.md#shortcuts).
- **General:** switch Clipmark off. Off, it doesn't watch the clipboard and has no shortcut or menu items; the history is kept.

## What it keeps, and what it doesn't

- Text (with its formatting, HTML and RTF, when the app offered it: the row says **formatted**), images (as PNG, up to 20 MB) and file lists. When an app offers several, files win over text, and text over a picture (Office and browsers add a picture of copied text).
- Copying the same thing again moves it to the top instead of adding it twice.
- The 500 most recent unpinned clips are kept (change it in Settings); pinned clips are always kept.
- **Never kept:** content an app marks as private (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, or `CanIncludeInClipboardHistory` = 0, which password managers set), copies from the ignored apps (KeePass, KeePassXC, 1Password, Bitwarden, Dashlane, LastPass by default), anything copied while paused or while Clipmark is off, and Clipmark's own pastes.
- The history stays out of screenshots, recordings and screen sharing unless you turn that off, because it can show anything you've copied. People watching see a blank area where it is; you see it as normal.

## Files

- History: `%LOCALAPPDATA%\Clipmark\history.db` (SQLite; local to this PC because it can hold large images). **Encrypted** for your Windows account (DPAPI): the text, the app it came from, images and formatting can only be read by you, signed in on this PC. A copy of the file on its own shows nothing that was copied; readable are only when clips were made, image sizes, use counts and pins. Deleted clips are overwritten. A history from Clipmark's first version (plain text) is encrypted the first time Drawer opens it, and the file is rewritten so no plain text is left.
- Settings: `%APPDATA%\Clipmark\settings.json`, written by Drawer's Settings window. Fields: `rowsAs` (`image`, `text` or `both`), `shortcut` (`vk` virtual-key code and `mods`: 1 Alt, 2 Ctrl, 4 Shift, 8 Win; `null` for none), `winV`, `maxClips`, `maxImageMb`, `paused`, `hideFromCapture`, `ignoredApps`, `fuzzySearch`.
- Start at sign-in is Drawer's (a `Drawer` value under `HKCU\...\Run`).

## Debug flags

The harness never watches or changes the clipboard, and never touches the real history or settings.

- `Drawer.exe --debug-popup [--query text] [--filter images|collection] [--edit] [--grab-to file.png] [--show-in-captures] [--quit-after S]` (`--edit`: editing the selected clip) opens the popup over a sample history at 120,120 and prints `WINDOW x,y,w,h "Clipmark" SHOWN_MS n HWND h`. `--grab-to` saves an image of the popup (only Clipmark's own window can be grabbed). The sample settings hide the popup from captures, so add `--show-in-captures`, or the image is black.
- `Drawer.exe --debug-read` reads the clipboard as it is, without changing it, and prints what Clipmark would do with it (no content is printed).
- `Drawer.exe --debug-settings 3` shows the Clipmark page of Settings (see [windows/README.md](../../README.md#debug-flags)).

## How it's built

| File | What's in it |
|---|---|
| `src/app.rs` | `App`: watching the clipboard, the shortcuts (and Win+V), showing the popup, pasting, and what Drawer calls (`start`, `update`, `append_menu`, `settings_mut`, `set_enabled`, `set_win_v`, …) |
| `src/capture.rs` | What to keep from a clipboard change (`decide`), image thumbnails |
| `src/store.rs` | The SQLite history |
| `src/search.rs` | Query parsing, filters and fuzzy scoring |
| `src/popup.rs` | The history window (egui) |
| `src/paste.rs` | Putting a clip back on the clipboard with Clipmark's marker |
| `src/model.rs` | Clips, and what a piece of text looks like (link, email, color, path) |
| `src/settings.rs`, `src/tray.rs`, `src/debug.rs` | Settings, Clipmark's items in Drawer's tray menu, the harness |

Drawer (`windows/drawer`) runs it: the event loop, the tray icon, Settings and single instance are Drawer's. Shared code comes from `windows/crates`: the clipboard listener, reading and writing, focus and Ctrl+V, Win+V (`drawer-win`), and the egui window host and look (`drawer-shell`), with the accent chosen in Settings › Appearance.

## Known limits

- Pasting into an app running as administrator doesn't work unless Drawer runs as administrator too (Windows blocks typing into it). The clip is still on the clipboard: press Ctrl+V yourself.
- If you reset your Windows password from outside (not by changing it while signed in), Windows may no longer decrypt the history; it then shows as empty. A Microsoft account or a normal password change keeps it.

## First-run checklist

Not yet checked by hand, because it needs a person at the keyboard. Run `windows\scripts\build.ps1 -Run`, then:

- [ ] Copy text in Notepad, a link in a browser, an image (Snipping Tool) and files in Explorer: each appears at the top of the history.
- [ ] Ctrl+Alt+V opens the history in the middle of the screen, on the monitor the pointer is on.
- [ ] Enter pastes into Notepad, Word, a browser text box and VS Code; Ctrl+3 pastes the third row.
- [ ] Enter on a copied file list pastes the files in Explorer; Shift+Enter pastes their paths into Notepad.
- [ ] Copy bold text with a link from Word or a web page: the row says formatted; Enter into Word or Outlook keeps the bold and the link; Shift+Enter pastes it plain.
- [ ] The existing history from before still shows after the update (it's encrypted on first open), and searching `history.db` in a hex viewer or Notepad for a word you copied finds nothing.
- [ ] A pasted image appears in Paint and in a chat app.
- [ ] Copying in KeePassXC (or another password manager) adds nothing.
- [ ] Pause (tray or Settings) stops new clips; Clear keeps pinned ones; a smaller Clips to keep deletes the oldest.
- [ ] Clicking outside the history closes it, and Esc gives the focus back to the app.
- [ ] Win+V and Hide from screenshots, as in the [Drawer checklist](../../README.md#first-run-checklist).
- [ ] Split a table into rows in Cropmark (Split Rows, then Send to Clipmark): the collection's chip appears with every row; searching a value in a row finds it; Enter pastes the row's image into a chat; with Settings › Clipmark › Table rows › As text, Enter pastes the columns into Excel's cells.
- [ ] Right-click a collection made by an older version, Read the text again: a message says it's reading, another how many rows it corrected; a search for the start of a hash that was misread now finds its row, and the order and pictures are unchanged.
- [ ] Paste in order: Ctrl+Enter on row 1, then in a chat press Ctrl+V and Enter repeatedly: each Ctrl+V pastes the next row, the panel counts along, Esc stops. Alt+Up and Alt+Down change the order first.
