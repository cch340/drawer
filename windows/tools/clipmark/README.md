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

## Text actions

Select text in any app and press **Ctrl+Alt+T**. A panel lists what can be done with it, on the left, and shows what the chosen action makes of it, on the right. Actions made for the text come first (Tidy JSON for JSON), and those that would change nothing last, in gray.

| Action | Does |
|---|---|
| Search my clips | Opens the history with the clips that have the text, collections' rows too. Enter there pastes the clip in place of the selection. With several lines selected, it looks for the first |
| UPPERCASE, lowercase, Title Case | Title Case leaves words in capitals (NASA) as they are, unless all of the text is |
| Remove line breaks | Joins lines, as text copied from a PDF needs. A blank line still separates paragraphs; Chinese and Japanese lines join without a space |
| Trim extra spaces | Several spaces become one, and several blank lines become one. Tabs stay |
| Remove duplicate lines | Keeps the first of each |
| Tidy JSON | Indents it. The order, numbers and strings stay exactly as they were |
| Convert timestamp | A Unix timestamp (seconds, milliseconds or microseconds) into the date and time here, and a date (`2025-12-24 08:00`, with a zone or without) into a timestamp |
| Remove link tracking | Takes `utm_…`, `fbclid`, `gclid` and the like out of links, and what some sites add (YouTube's `si`, X's `s` and `t`) |
| Add up numbers | The exact total, with the numbers it added. `.` is the decimal point and `,` groups thousands. Dates, times and IDs with letters aren't counted |

| Key | Does |
|---|---|
| Type | Find an action (`total`, `pretty` and `utm` find theirs too) |
| Up, Down | Choose one |
| Enter | Replace the selection with the result. A total is copied instead, and Search my clips opens the history |
| Ctrl+Enter | Copy the result, which joins the history. Use it for text that can't be changed, such as a web page's |
| Esc | Close |

**An action can have its own shortcut**, which runs it straight away, without the panel: Settings › Shortcuts › Shortcuts for single text actions. None has one at first, because each takes its keys from every other app. A toast says what happened when it doesn't show in the text: the total that was copied, that there was nothing to do, or that the result was copied because a web page can't be changed.

- **It copies the selection to read it** (Windows has no other way that works in every app), then puts back what was on the clipboard at once. Neither joins Clipmark's history. A few formats only one app understands aren't put back, and a copy marked private (from a password manager) is cleared instead.
- **With nothing selected, or in a terminal,** it works on the text already on the clipboard, and results are only copied. In a terminal Ctrl+C can stop the running program, so it's never pressed there: copy the text first. Search my clips' own shortcut opens the whole history then, rather than looking for what's on the clipboard.
- **It stays out of** password fields and the apps Clipmark leaves alone.
- The search box takes selected text as it is: `type:image` in it isn't a filter, until you change the search. The text is selected there, so typing replaces it.
- A result is plain text: replacing bold text loses the bold.

Switch it off in Settings › Clipmark.

## The tray menu and Settings

**The tray menu** (Drawer's icon) has a Clipmark submenu with Show Clipboard History, Pause Clipboard History and Clear Clipboard History (keeps pins).

**Settings** (Drawer's Settings window):

- **Clipmark:** keep clipboard history (off pauses it), hide from screenshots and screen sharing (on by default), fuzzy search (off by default), Text actions (on by default), clips to keep (100 to 5000), Clear History, and the apps whose copies are never kept.
- **Shortcuts:** the history's shortcut (Ctrl+Alt+V by default; click it and press new keys), Text actions' (Ctrl+Alt+T), one for each text action (none at first; Restore defaults removes them), and **Win+V opens it too**. Win+V is Windows' own clipboard-history shortcut, so turning this on tells File Explorer to leave Win+V alone; that takes effect when Explorer restarts (Settings has a button) or you sign in again. Details in [windows/README.md](../../README.md#shortcuts).
- **General:** switch Clipmark off. Off, it doesn't watch the clipboard and has no shortcut or menu items; the history is kept.

## What it keeps, and what it doesn't

- Text (with its formatting, HTML and RTF, when the app offered it: the row says **formatted**), images (as PNG, up to 20 MB) and file lists. When an app offers several, files win over text, and text over a picture (Office and browsers add a picture of copied text).
- Copying the same thing again moves it to the top instead of adding it twice.
- The 500 most recent unpinned clips are kept (change it in Settings); pinned clips are always kept.
- **Never kept:** content an app marks as private (`ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, or `CanIncludeInClipboardHistory` = 0, which password managers set), copies from the ignored apps (KeePass, KeePassXC, 1Password, Bitwarden, Dashlane, LastPass by default), anything copied while paused or while Clipmark is off, Clipmark's own pastes, and what Text actions copies to read a selection.
- The history stays out of screenshots, recordings and screen sharing unless you turn that off, because it can show anything you've copied. People watching see a blank area where it is; you see it as normal.

## Files

- History: `%LOCALAPPDATA%\Clipmark\history.db` (SQLite; local to this PC because it can hold large images). **Encrypted** for your Windows account (DPAPI): the text, the app it came from, images and formatting can only be read by you, signed in on this PC. A copy of the file on its own shows nothing that was copied; readable are only when clips were made, image sizes, use counts and pins. Deleted clips are overwritten. A history from Clipmark's first version (plain text) is encrypted the first time Drawer opens it, and the file is rewritten so no plain text is left.
- Settings: `%APPDATA%\Clipmark\settings.json`, written by Drawer's Settings window. Fields: `rowsAs` (`image`, `text` or `both`), `shortcut` (`vk` virtual-key code and `mods`: 1 Alt, 2 Ctrl, 4 Shift, 8 Win; `null` for none), `winV`, `maxClips`, `maxImageMb`, `paused`, `hideFromCapture`, `ignoredApps`, `fuzzySearch`, `textActions`, `actionsShortcut`, `actionShortcuts` (by action: `search`, `upper`, `tidyJson`, …; one this version doesn't know is left out).
- Start at sign-in is Drawer's (a `Drawer` value under `HKCU\...\Run`).

## Debug flags

The harness never watches or changes the clipboard, and never touches the real history or settings.

- `Drawer.exe --debug-popup [--query text] [--filter images|collection] [--edit] [--grab-to file.png] [--show-in-captures] [--quit-after S]` (`--edit`: editing the selected clip) (`--from-selection`: the search as Search my clips fills it in) opens the popup over a sample history at 120,120 and prints `WINDOW x,y,w,h "Clipmark" SHOWN_MS n HWND h`. `--grab-to` saves an image of the popup (only Clipmark's own window can be grabbed). The sample settings hide the popup from captures, so add `--show-in-captures`, or the image is black.
- `Drawer.exe --debug-actions [--text "a\nb"] [--from-clipboard] [--query json]` opens the Text actions panel over sample text or yours (`--from-clipboard`: as if nothing was selected; the real clipboard isn't read), with the popup's other flags. It prints `PICKED Replace(…)`, `PICKED Copy(…)`, `PICKED Search(…)` or `PICKED Nothing`, and types and copies nothing.
- `Drawer.exe --debug-read` reads the clipboard as it is, without changing it, and prints what Clipmark would do with it (no content is printed).
- `Drawer.exe --debug-settings 3` shows the Clipmark page of Settings (see [windows/README.md](../../README.md#debug-flags)).

## How it's built

| File | What's in it |
|---|---|
| `src/app.rs` | `App`: watching the clipboard, the shortcuts (and Win+V), showing the popup, pasting, and what Drawer calls (`start`, `update`, `append_menu`, `settings_mut`, `set_enabled`, `set_win_v`, …) |
| `src/actions.rs` | Text actions: what each makes of a text. Knows nothing of windows or the clipboard |
| `src/actions_panel.rs` | Their panel (egui) |
| `src/app/selection.rs` | Reading the selection, and putting a result back |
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
- Text actions in an app running as administrator needs the same permission; without it, the panel uses the clipboard.
- An app that takes longer than 0.6 seconds to copy counts as having nothing selected. Its copy then replaces what was on the clipboard, though it still doesn't join the history.
- VS Code and some other editors copy the whole line when nothing is selected, so Text actions works on that line, and Replace puts the result in at the cursor.
- A terminal inside another app is known only when it's made with xterm.js (VS Code's) and the app tells Windows so. In one that isn't known, with nothing selected, Text actions presses Ctrl+C.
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
- [ ] Text actions: copy an image, then select a sentence in Notepad, Word, a browser text box and VS Code, press Ctrl+Alt+T and choose UPPERCASE: it replaces the sentence, Ctrl+V afterwards still pastes the image, and the history has neither the sentence nor the result.
- [ ] Text actions: hold Ctrl+Alt+T for two seconds over selected text: nothing is typed over it, and the panel opens when you let go.
- [ ] Text actions: in Windows Terminal and VS Code's terminal, with a program running and nothing selected, Ctrl+Alt+T doesn't stop it. In a password box it says it stays out.
- [ ] Text actions: select a column of amounts in Excel and choose Add up numbers: the total matches Excel's, and it's on the clipboard.
- [ ] Search my clips, from the panel and by a shortcut of its own: select a word you copied before in Notepad, Word and a browser text box. The history opens with it, Enter pastes the clip in place of the word, and the history doesn't have the word. The shortcut again closes the history. With nothing selected, and in a terminal, the whole history opens.
- [ ] Give UPPERCASE a shortcut: it changes a selection in Notepad, Word, a browser text box and VS Code at once, and Ctrl+Z undoes it. On a web page's text a toast says the result was copied, and Ctrl+V has it. Add up numbers' shows the total in a toast.
- [ ] Paste in order: Ctrl+Enter on row 1, then in a chat press Ctrl+V and Enter repeatedly: each Ctrl+V pastes the next row, the panel counts along, Esc stops. Alt+Up and Alt+Down change the order first.
