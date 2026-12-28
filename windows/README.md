# Drawer for Windows

One tray app for Windows 11 that runs Drawer's tools:

- **Cropmark** captures your screen, then lets you mark up, measure and read what you captured. It's a Rust port of the Mac app, with the same shortcuts, tools and links. Ctrl takes the place of the Mac's ⌘.
- **Clipmark** keeps what you copy (text, images, files), and a shortcut opens a searchable list that pastes back into the app you were using. See [tools/clipmark/README.md](tools/clipmark/README.md).
- **Typemark** replaces abbreviations as you type: `;addr` becomes your address in any app, with the date, the clipboard, blanks to fill in, other snippets or the cursor's place filled in. Patterns, formatted text and pictures, a search popup, import from Beeftext, Espanso or CSV, and suggestions from what you type often. The Mac app has it too, without pictures and suggestions. See [tools/typemark/README.md](tools/typemark/README.md).
- **Screenmark** records an area, a window or the full screen as an MP4, with the computer's sound, your voice and the camera. Its editor cuts the ends, zooms in on clicks, puts the video on a background and makes GIFs. The Mac app has it too. See [tools/screenmark/README.md](tools/screenmark/README.md).

There's one tray icon, one Settings window and one sign-in entry for all of them, and any tool can be switched off.

## Install

`Drawer-Setup-<version>.exe`, from the [releases](https://github.com/cch340/drawer/releases), installs Drawer in `%LOCALAPPDATA%\Programs\Drawer` for the person who runs it, without an administrator, and adds it to Start and to Windows' installed apps. It isn't signed, so SmartScreen may warn. It quits a running Drawer first, which saves a recording in progress.

- **One copy only.** Turn On… (below) moves Drawer to `C:\Program Files\Drawer` and removes the copy Setup installed. Run on a PC where Drawer is in Program Files, Setup updates that copy instead, and Windows asks for an administrator.
- **Updates.** A release looks for new versions once a day if you let it, or with Check for Updates…, and installs one when you say so. A copy you build yourself doesn't. See [docs/modules/updates.md](../docs/modules/updates.md).
- **Uninstalling** (Windows' Settings › Apps › Installed apps) takes back Open at login, `cropmark://` links, Win+V and Win+S, and from Program Files also the certificate Drawer was signed with. It asks whether to delete settings, snippets and the clipboard history too. Screenshots and recordings always stay.

Setup is made with [Inno Setup](https://jrsoftware.org/isinfo.php) from `installer\drawer.iss`. `scripts\get-inno.ps1` fetches a fixed version of it into `target\tools`, checks its SHA-256, and installs nothing on the PC.

## Build and install

Needs Rust (`~/.cargo/bin/cargo`) and the Windows SDK (for `rc.exe`, which embeds the icon and version info; without it the app still builds but Explorer shows no icon).

```powershell
windows\scripts\build.ps1        # release build, then install to C:\Program Files\Drawer (Windows asks once)
windows\scripts\build.ps1 -Run   # the same, then start the installed copy
```

The script stops a running Drawer before replacing the exe, and any standalone `Cropmark.exe` or `Clipmark.exe` from before Drawer, then installs the build the way Settings › General › Permissions › Turn On… does (below). Drawer writes the `cropmark://` link registration on every start, so links point at the installed copy after the first run.

**Coming from the standalone Cropmark (or the first Clipmark):** settings and history stay where they were and carry over. On its first start Drawer replaces their start-at-sign-in entries with its own (only if one was on), and takes over `cropmark://` links. If an old copy is still running, Drawer asks you to quit it first. An old `Cropmark.exe` started later just hands over to Drawer. The old program folders aren't deleted; `build.ps1` says where they are.

**Working over administrator apps** (Settings › General › Permissions). Windows keeps an ordinary app from coming to the front over an app running as administrator (Task Manager always does), typing into it or watching its keys. Without the permission, Print Screen does nothing while Task Manager is in front, and Typemark and Clipmark can't type into it. Screen readers get past this with `uiAccess` in their manifest, which Windows honors only for a signed exe in a folder only administrators can change. **Turn On…** (`drawer/src/install.rs`) starts `Drawer.exe --set-up-access` as administrator (Windows asks once), which:

1. copies the exe to `C:\Program Files\Drawer\Drawer.new.exe` and sets `uiAccess="true"` in its manifest (`drawer_win::access::set_manifest`);
2. makes a code-signing certificate, `CN=Drawer (signed on this PC)`, adds it to the PC's trusted roots and trusted publishers (removing older ones), signs the copy, and deletes the certificate's private key, so nothing else can be signed with it. Until then the key is in the PC's own store (`LocalMachine\My`), marked non-exportable, where only administrators can use it. The scripts run in Windows' own PowerShell, by its full path, with only its own modules;
3. puts the copy in place as `Drawer.exe` (one still running there is renamed aside and deleted when Windows restarts), and adds `Drawer.lnk` to the Start menu for everyone.

The Drawer that asked then starts the installed copy with `--after <its pid>` and quits; the new one waits for it, moves Open at login to itself and deletes the old `%LOCALAPPDATA%\Programs\Drawer\Drawer.exe`. Settings, history and snippets are in `%APPDATA%` and `%LOCALAPPDATA%\Clipmark`, so they don't move. An exe marked `uiAccess` must be started through the shell (`drawer_win::access::start`), not `CreateProcess`. It runs a step above ordinary apps, so Drawer lets their messages it relies on through (`allow_messages_from_ordinary_apps`: links from a second launch, theme changes, "the taskbar is back", the drag image), and lets ordinary apps of the same user call its COM objects (`allow_com_calls_from_ordinary_apps`), or an app a capture is dropped on couldn't read the dragged file. With that, dropping into Telegram works, but WhatsApp still refuses the drop; paste works there. To install a new version, run the new `Drawer.exe` and use Turn On… again (or `build.ps1`).

Other commands, from `windows\` (a Cargo workspace; builds land in `windows\target\`):

```powershell
cargo test --workspace --lib                            # unit tests
cargo clippy --workspace --all-targets -- -D warnings   # lint
cargo run -p drawer --example make_icon                 # redraws drawer\assets\drawer.ico and app-icon-256.png (drawn in drawer\src\icon.rs)
cargo run -p cropmark --example make_icon               # redraws tools\cropmark\assets\app-icon-256.png (Cropmark's window icon) from macos\Resources\AppIcon-preview.png
Drawer.exe --version
```

### Where things are

`windows\` is a Cargo workspace:

| Path | What's in it |
|---|---|
| `Cargo.toml` | The workspace. The one version for everything is `[workspace.package] version` |
| `drawer\` | The app, `Drawer.exe`: the event loop every tool runs in, the tray (`src\tray.rs`, its icons `src\menu_icons.rs`), the panel (`src\launcher.rs`), the Settings window, single instance and links, taking over from the standalone apps (`src\migrate.rs`), the icon (`src\icon.rs`), `assets\` (icon, manifest, version resource) |
| `tools\cropmark\` | Cropmark, as a library Drawer runs: `src\`, `assets\app-icon-256.png` (its window icon), `examples\make_icon.rs`, `tests\scripts\` |
| `tools\clipmark\` | Clipmark, as a library Drawer runs. See [tools/clipmark/README.md](tools/clipmark/README.md) |
| `tools\typemark\` | Typemark, as a library Drawer runs. See [tools/typemark/README.md](tools/typemark/README.md) |
| `tools\screenmark\` | Screenmark, as a library Drawer runs. See [tools/screenmark/README.md](tools/screenmark/README.md) |
| `crates\win\` | `drawer-win`: Win32 helpers with no UI framework. Single instance and the message window, global shortcuts and the shortcut type, Windows' own Win+letter shortcuts (`winkeys`), registry (theme, link scheme, sign-in), the clipboard (writing, reading, change listener, private-content check), focus and typed shortcuts, watching what's typed and typing text (`typing`, for Typemark), whether the focus is a password field (`focus`), file drag-out, keeping windows out of captures, grabbing a tool's own window for harnesses, a scheduler |
| `crates\shell\` | `drawer-shell`: the egui window host (one wgpu device shared by every tool's windows, rebuilt after a GPU reset), the Windows 11 look: design tokens (`style`: light and dark palettes) and widgets (cards, setting rows, switches, chips, keycaps, sidebar items), one theme and accent for every tool (set from Drawer's Settings), dark title bars and rounded popup corners, Settings widgets and the shortcut recorder, `Proxy` (how a tool's events reach Drawer's loop), `ToolRequest` (what a tool asks of Drawer), `PixelRect` |
| `installer\` | `drawer.iss`, which makes `Drawer-Setup-<version>.exe` |
| `scripts\` | `build.ps1 [-Run]` (build and install), `release.ps1` (the installer and the zip of a release), `get-inno.ps1` (fetches Inno Setup), `make-update-list.sh` (signs `windows-update.json`; the release workflow runs it), `check-installer.ps1` (installs, updates, moves and uninstalls a debug build in a sandbox, beside the Drawer you use) |

## The panel

**Ctrl+Shift+D**, opening Drawer from Start (or double-clicking `Drawer.exe`), or **Open Drawer** in the tray menu shows a panel that opens apps and files, works out sums, searches the web and starts everything Drawer can do. **Win+S** can open it too (see [Shortcuts](#shortcuts)).

- Type to search the apps in the Start menu (`calc`; `vsc` for Visual Studio Code; `winword`) and every feature. **↑ ↓** and **Enter** choose; so does a click. **Ctrl+Enter** shows a file, or an app's program, in its folder (Store apps have none, and open).
- Files and folders are found by name: from two letters those you opened lately in any app, and from three, a moment after you stop typing, those in Windows' own search index. What programs keep for themselves is left out (`AppData`, `node_modules`, names that start with a dot). **Ctrl+Y** shows the marked one beside the list, and so does **Space** after an arrow key: its picture, the start of a text, or what's in a folder.
- **Settings › General** has a switch for files, and for finding **snippets** and **clips**, which are off at first. Enter puts them in the app you're in. With clips on, the panel stays out of screenshots and screen sharing when Clipmark's history does. With clips off, the last row opens the history with what's typed.
- A sum (`15% of 85`, `1250*1.08`) or a conversion (`10 kg in lb`, `32f to c`) shows its answer, and Enter copies it.
- The last row searches the web for what's typed, or opens it if it's an address (`github.com`). The search engine is in **Settings › General**.
- **Drawer settings** is one entry for all of Settings; what's on its pages finds it too ("theme", "shortcuts").
- With nothing typed, the list has the last six things you started from it (suggestions, until there are any). What you use most also comes first among equally good matches. That's kept in `%APPDATA%\Drawer\panel.json`, never with what you typed; **Forget** in Settings › General empties it.
- The row at the bottom has the tools that are on. Click one, or press **Tab**, for its features as tiles.
- **Esc** goes back, then closes. So does the shortcut, or a click anywhere else.

It doesn't open by itself when Drawer starts at sign-in, from a `cropmark://` link or after an update. The sign-in entry has `--signed-in` for this; one made by an older version is rewritten at the next start.

Things to know before changing it (`drawer\src\launcher.rs`, what it finds in `drawer\src\panel\`, and `open_launcher` to `start_feature` in `app.rs`):

- Enter acts when it's let go. A held Enter would go on repeating into the app behind.
- The app it opened over gets the focus back before a feature starts, because pasting and Text actions work on that app. Features that see the screen wait a little longer, so that the panel is gone from it.
- Apps and web pages are opened while the panel still has the focus: only then may Drawer let another app come forward (`apps::let_others_come_forward`). The focus isn't given back first.
- Explorer opens them, not Drawer (`drawer_win::apps`), so that they don't get the permission to work over administrator apps from it.
- Apps come from Windows' own list (`shell:AppsFolder`), without its links, help pages and uninstallers. Reading it takes about 0.3 s, so that's done when Drawer starts and again each time the panel opens, for the next time. A list that's showing doesn't change. Icons take about 30 ms each and are read as they're needed.
- Files come from two places. `Recent`, the folder of shortcuts File Explorer keeps, is read each time the panel opens. The index is asked with SQL through ADO (`drawer_win::search`), 150 ms after the last letter: 30 to 150 ms for three letters, longer the first time. It gives at most 5,000 names, changed last first, and `panel\files.rs` picks the best 20. If Windows Search is off, only the lately opened files are found, and Settings says so. Nothing on a server is looked at: one that's gone would take many seconds.
- What comes in late goes below what's there, and never while Enter is down.
- A file that's only online (OneDrive) isn't read for the preview, which would download it: it shows its icon.
- Snippets and clips are copied and made ready to search in the background as the panel opens, and dropped when it closes. Typemark is told the panel's window (`set_panel`), so an abbreviation typed there doesn't expand. Typemark and Clipmark put them in themselves (`PutIn`, `PasteInto`); when there's no app to go back to, they're copied.
- What's a sum, a conversion or an address, and how well a name matches, is the same on the Mac: `shared/panel-cases.json` has the cases, and both apps' tests run them.

## The tray menu

Left- or right-click the drawer icon. **Open Drawer** is at the top. Each tool that's on has a submenu, then come Drawer's own items:

- **Cropmark** ▸ its five captures (with their shortcuts), Delayed Capture ▸ (area or full screen after 3 or 10 seconds), Close All Pins
- **Clipmark** ▸ Show Clipboard History, Pause Clipboard History, Clear Clipboard History (keeps pins)
- **Typemark** ▸ Edit Snippets…, Pause Snippets
- **Screenmark** ▸ Record Area…, Record Full Screen… (Stop and Pause while recording), Edit a Recording…, Compress a Video…, Open Recordings Folder
- Settings…, Check for Updates… (in a release), About Drawer, Quit Drawer

When a new version was found, **Update to 1.3.0…** is at the top.

A tool that's switched off has no submenu. Every line has the icon Settings' sidebar gives it (a power sign for Quit), drawn in the menu's text color at the screen's scale (`drawer\src\menu_icons.rs`).

## Shortcuts

Change these in **Settings › Shortcuts**.

| Shortcut | Does |
|---|---|
| Ctrl+Shift+D | Open Drawer's panel (also Win+S, if you turn it on) |
| Ctrl+Shift+1 | Capture the full screen |
| Ctrl+Shift+2 | Capture an area |
| Ctrl+Shift+3 | Copy the text in an area (English and Simplified Chinese) |
| Ctrl+Shift+4 | Scrolling capture |
| Ctrl+Shift+5 | Capture the last area again |
| Ctrl+Shift+6 | Full page capture (Cropmark scrolls for you) |
| Ctrl+Shift+7 | Record an area or window, or stop |
| Ctrl+Shift+8 | Record the full screen, or stop |
| Ctrl+Shift+9 | Pause or resume a recording |
| Ctrl+Alt+V | Show the clipboard history |
| Ctrl+Alt+T | Text actions on what's selected in any app (see [tools/clipmark/README.md](tools/clipmark/README.md#text-actions)) |

**Win+S** can open Drawer's panel, in place of Windows' search: turn on **Win+S opens it too** under Settings › Shortcuts › Drawer. It works the way Win+V does, below.

**Win+V** can open the clipboard history too: turn on **Win+V opens it too** under Settings › Shortcuts › Clipmark. Windows normally keeps Win+V for its own clipboard history, so Drawer tells File Explorer to leave it alone (it adds `V` to `DisabledHotkeys` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced`). Explorer only reads that when it starts, so until File Explorer restarts (Settings offers a button; its open windows close) or you sign in again, Settings says Windows still has Win+V. Turning it off removes the `V` again, and Windows gets Win+V back at Explorer's next start.

**While selecting:** drag to select, click a window to take just that window, press **C** to copy the color under the pointer, press **Esc** or right-click to cancel.

**In the editor:**

| Key | Tool or action |
|---|---|
| V | Select: drag to move, arrow keys nudge (Shift for 10 px), Delete removes |
| A, L, R, O | Arrow, line, box, oval (hold Shift for 45° lines and squares) |
| P, H | Pen, highlighter |
| T, N | Text (double-click text to edit it), numbered step |
| B, C, M | Blur, crop, ruler |
| [ and ] | Smaller or larger |
| Ctrl+, Ctrl−, Ctrl+0, Ctrl+9 | Zoom in, zoom out, actual size, fit to window (Ctrl+scroll works too) |
| Ctrl+C, Ctrl+S, Ctrl+Z | Copy, save as PNG, undo (redo is Ctrl+Y or Ctrl+Shift+Z) |
| Esc | Close the editor (it asks first if you haven't copied or saved) |

The clipboard history's keys are in [tools/clipmark/README.md](tools/clipmark/README.md).

**Split a table into rows** (for sending rows one at a time, without capturing each): capture the table (an area, or a scrolling capture for a long one), then **Split Rows** in the editor's toolbar. Cropmark finds the rows from the table's gridlines, its striped background, or the gaps between lines of text, and draws a line at each cut: drag a line to move it, click to add one, right-click (or drag it off the picture) to remove it. **First row** says what to do with the column titles: keep them as a row, repeat them on top of every row, or leave them out. **Into** sends the rows to a new collection, or adds them to the end of one you made before: for a table split over pages (50 rows a page, say), split each page into the same collection, leaving the first row out after the first page. **Send to Clipmark** reads each row's text and keeps the rows in Clipmark as a collection you can search, reorder and paste in order (see Clipmark's README). With **Keep rows together as a collection** off (Settings › Cropmark), the bar has no Into or name, and the rows go into Clipmark's history as ordinary clips, first row on top.

## Links

Anything that can open a link can start a capture, for example `start cropmark://area` in a terminal, or a mouse button set to open a URL.

| Link | Does |
|---|---|
| `cropmark://area` | Capture an area |
| `cropmark://fullscreen` | Capture the full screen |
| `cropmark://text` | Copy the text in an area |
| `cropmark://scrolling` | Scrolling capture |
| `cropmark://fullpage` | Full page capture |
| `cropmark://lastarea` | Capture the last area again |
| `cropmark://settings` | Open Settings on the Cropmark page |

Drawer registers the links under `HKCU\Software\Classes\cropmark` each time it starts.

## Settings

Each tool keeps its own file: `%APPDATA%\Drawer\settings.json` (which tools are on, and the appearance), `%APPDATA%\Cropmark\settings.json`, `%APPDATA%\Clipmark\settings.json`, `%APPDATA%\Typemark\settings.json` (the snippets are next to it, in `snippets.json`), `%APPDATA%\Screenmark\settings.json`.

- **General:** open at login (a `Drawer` value under `HKCU\...\Run`), and which tools are on. A tool that's off has no shortcuts or menu items; Clipmark stops watching the clipboard and Typemark the keyboard. Settings, history and snippets are kept.
  - **Move to another device:** Export… saves settings, snippets, pinned clips and collections, and the rest of the history (each can be left out) in one `.drawer` file; a file with clips needs a password of 8 characters or more. Import… opens one from another PC or a Mac and lists what will and won't be imported before changing anything. It never deletes: settings are replaced, snippets and clips added. From a Mac, shortcuts, app lists and the save folder stay as they are. Screenmark's microphone, camera and showing shortcuts always do: a file can't switch them on. A save folder on a network share (`\\server\share`) isn't taken over, or even looked at: choose it again in Settings › Cropmark. The format is in [docs/modules/transfer.md](../docs/modules/transfer.md).
- **Appearance:** light, dark, or Windows' setting (the default), and one accent color for every tool: a choice of ten, or Windows' own accent color (magenta by default). Open windows change at once. The editor's annotation colors don't change.
- **Cropmark:** what happens after a capture (open the editor, copy, save, copy and save, or pin), shutter sound, whether Copy closes the editor, the tool the editor starts with (Box by default), whether Split Rows keeps rows together as a collection (on by default; off sends each row into the history as an ordinary clip, first row on top), and the save folder (default `Pictures\Screenshots`).
- **Clipmark:** keep history (off pauses it), hide from screenshots and screen sharing (on by default), fuzzy search (off by default), Text actions (on by default), how many clips to keep, Clear History, and the apps whose copies are never kept.
- **Typemark:** expand snippets (off pauses them), Edit snippets…, search snippets (with its shortcut), suggest snippets (off by default; sentences typed again and again, kept in memory only), when a snippet expands (after a space, Enter or punctuation, the default; or right away), and the apps where nothing expands (password managers by default).
- **Screenmark:** what to record (computer sound, microphone, camera, pointer), what to show whoever watches (rings around clicks, shortcuts you press, off by default), zoom and polish afterwards, frames per second, countdown, and the save folder (default `Videos\Screen Recordings`).
- **Shortcuts:** record your own, for every tool (Typemark's pause and search; none by default). A combination given to one row is taken from any other row, in either tool. A row shows a warning if another app or Windows already owns the combination, or if it's Print Screen while Windows' own Print Screen capture is on.
- **Sync:** connect Google Drive, and snippets and settings stay the same on all your devices ([how it works](../docs/modules/sync.md)). Clips never sync.
- **About:** icon, name, version. In a release, Updates: check now, update, and whether to look once a day.

## Debug flags

`Drawer.exe --debug-…` opens single parts of the app for testing. They use debug settings files or sample data, so your real settings and history stay untouched, and never register links, shortcuts or the login item. Always add `--quit-after N` so it closes itself.

- `--debug-settings 0-8 [--grab-to out.png] [--theme light|dark] [--accent teal]`: the Settings window on General, Appearance, Cropmark, Clipmark, Typemark, Screenmark, Shortcuts, Sync or About, over default settings and a sample history. `--transfer export`, or `--transfer import --file f.drawer`, opens General's Export or Import panel (an import there changes only the samples). `8 --update 1.3.0 [--update-state checking|downloading|installing|failed]`, or `8 --update-state newest|idle`, shows About with its Updates as in a release. `7 --sync on` shows Sync in one of its states (`docs/modules/sync.md` lists them). With `--lose-gpu-after S` it also checks that Settings shares the tools' graphics device (`GPU generation 0`) and recovers after a loss.
  `6 --actions` lists the text actions and their shortcuts on the Shortcuts page, and `--scroll 400` starts that far down any page.
- `--debug-launcher [--query rec] [--tool cropmark] [--recording running|paused] [--used] [--real] [--preview] [--texts]`: the panel, over the same samples and with the flags above. It has a few sample apps and files, or with `--real` this PC's. `--used`: as if some things were used before. `--preview`: with the first file shown beside the list (`--query invoice`). `--texts`: finding the sample snippets and clips too. Choosing something only prints it (`CHOSE capture-area`).
- Clipmark's: `--debug-popup`, `--debug-actions`, `--debug-read` (see [tools/clipmark/README.md](tools/clipmark/README.md)).
- Typemark's: `--debug-snippets`, `--debug-expand "typed text"`, `--debug-form ;reply`, `--debug-search` (see [tools/typemark/README.md](tools/typemark/README.md)). None watches the keyboard or types anywhere.
- Screenmark's: `--debug-screenmark …`, `--debug-record-check`, `--debug-record`, `--debug-export`, `--debug-video` (see [tools/screenmark/README.md](tools/screenmark/README.md)). They record only a window Drawer draws, except `--debug-record`, which records the area it's given.
- Cropmark's: `--debug-render img.png --out out.png`, `--debug-stitch tall.png --frame-height N --steps …`, `--debug-make-tall`, `--debug-ocr img.png`, `--debug-editor img.png [--zoom P] [--scroll f] [--script steps.txt] [--for-clip]` (`--for-clip`: as Clipmark's Edit opens an image, with Update Clip), `--debug-overlay img.png`, `--debug-pin img.png`, `--debug-toast`, `--debug-hello`, `--debug-exclusion`, `--debug-capture area|fullscreen|text|scrolling`.
- `--debug-grab --hwnd N --out file.png` saves one Cropmark window. The windows are normally hidden from captures, so add `--show-in-captures` to the run that opens them. (`--grab-to` does the same for Settings and the clipboard history.)
- `--lose-gpu-after S` (with the editor, overlay, pin, toast, hello and Settings flags) destroys the graphics device after S seconds, as a driver update would, to check that the windows come back on a new one. It prints `GPU_DESTROYED`, then `GPU generation N`.

The window-opening flags print `WINDOW x,y,w,h "title"` lines.

## Known limits

- Cropmark's windows are hidden from every screen capture, other apps included. Over Parsec or in a Teams or Zoom screen share, its pins, toasts and selection overlay can't be seen (and the overlay blocks the mouse without showing). The clipboard history is hidden too, unless you turn that off in Settings › Clipmark.
- All tools share one process: if one crashes, Drawer quits.
- Tested on one monitor. Multi-monitor and mixed-DPI setups are built for but not checked.
- A selection can't span two monitors.
- **Full page capture** selects an area the same way, then scrolls it for you with the mouse wheel: to the top first, then down to the end (the pointer moves over the area while it runs, so leave the mouse alone; Done or Esc stops early). It works in any app that scrolls with the wheel, not only browsers, but unlike Edge's own full-page screenshot it sees the page as it's shown, so a header that stays at the top of the page can repeat in the picture.
- Scrolling capture works scrolling down only. Fixed footers and lists of identical rows can confuse it.
- Only QR codes are read, not other barcodes.
- The installer and the zip aren't signed, so SmartScreen may warn. The copy in Program Files is signed only for that PC.

## First-run checklist

Not yet checked on the installed copy, because it needs a person at the keyboard. Run `windows\scripts\build.ps1 -Run`, then:

- [ ] Settings › General › Permissions › Turn On…: Windows asks once, Drawer restarts from `C:\Program Files\Drawer`, the row says Allowed, Drawer is in Start search, and Open at login (if on) points at the new copy. Then with Task Manager in front: Print Screen captures, a Typemark abbreviation expands in its search box, and Clipmark pastes there. Dragging a capture out of the editor into Telegram works (not WhatsApp: known).
- [ ] On a PC or account that never had Drawer, the welcome window opens from Setup's last page. Copying something and typing `;date` do nothing until it's done or closed; then both work, and the tray menu has Clipmark and Typemark. Turn On… on its third page comes back to that page after the restart, with Allowed. Import with a locked file asks for its password. After Done, Open at login is as chosen and the second start asks nothing.
- [ ] Updating from an earlier version doesn't show the welcome window.
- [ ] The real `Drawer-Setup-<version>.exe`, on a PC or account without Drawer: what SmartScreen says, no administrator prompt, Drawer in Start and in Installed apps, and it opens from the last page.
- [ ] Turn On… from that copy: the one in `%LOCALAPPDATA%\Programs\Drawer` and its entry in Installed apps are gone, and one for Program Files is there.
- [ ] Setup again with Drawer in Program Files: Windows asks for an administrator, and Drawer still works over Task Manager afterwards.
- [ ] Uninstall from Installed apps, from each place, keeping the data and deleting it. From Program Files, `certlm.msc` has no `Drawer (signed on this PC)` left under Trusted Root or Trusted Publishers.
- [ ] Once there's a release after the first one that has this: Update, from each place. Settings, history and Open at login stay.
- [ ] One drawer icon appears in the tray (the old Cropmark icon is gone) and suits the taskbar theme (flip Windows light or dark mode to see it redraw).
- [ ] Your Cropmark settings carried over (Settings › Cropmark and Shortcuts show what you had).
- [ ] If Cropmark started at sign-in before, Settings › General › Open at login is on, and `HKCU\...\Run` has `Drawer` and no `Cropmark`.
- [ ] In Drawer's panel: `calc` and Enter typed fast opens Calculator in front; so do a desktop app, a web search and `github.com`, also with Drawer in Program Files. Ctrl+Enter on a desktop app shows it in its folder. Enter on `15% of 85` copies 12.75, and the app behind has the focus again.
- [ ] In Drawer's panel, a file's name finds it; Enter opens it in front, Ctrl+Enter shows it in its folder, and Ctrl+Y shows a photo, a PDF, a text and a folder beside the list, also near the screen's right edge. The arrows go on from file to file, and Esc closes only the preview.
- [ ] With snippets and clips on in Settings › General, over Notepad and a browser: Enter on a snippet types it, one with blanks asks first, and Enter on a clip pastes it. Typing an abbreviation in the panel expands nothing. A Snipping Tool capture doesn't show the panel while Clipmark's history is set to hide.
- [ ] Win+S: turn on **Win+S opens it too**, press Restart File Explorer, and check Win+S opens Drawer's panel (not Windows' search), and that the Start menu doesn't open when Win is let go. Turn it off, restart Explorer again, and check Windows' search is back.
- [ ] Each of the six shortcuts works. Any that can't be registered shows a warning in Settings › Shortcuts.
- [ ] Each tray item works, including the four delayed captures with their "Capturing in N…" toasts, and Pause and Clear for the clipboard history.
- [ ] `start cropmark://area` from a terminal starts an area capture; `start cropmark://settings` opens Settings on the Cropmark page.
- [ ] Starting `Drawer.exe` opens the panel, whether Drawer was running or not; starting the old `Cropmark.exe` while Drawer runs does too. After signing in with Open at login on, it doesn't open.
- [ ] The panel (Ctrl+Shift+D) over another app: Clipboard history then pastes into that app, Text actions reads its selection, and a capture or a recording started from it doesn't show the panel. Esc gives the focus back.
- [ ] A held Enter in the panel types nothing into the app behind.
- [ ] Switching Cropmark off in Settings › General removes its menu items and shortcuts; switching it on brings them back. The same for Clipmark (and copying while it's off adds nothing).
- [ ] Recording a new shortcut in Settings for each tool, giving Clipmark a combination Cropmark had (Cropmark's row shows None), and Restore Defaults.
- [ ] Win+V: turn on **Win+V opens it too**, press Restart File Explorer, and check Win+V opens Clipmark's history (not Windows'). Turn it off, restart Explorer again, and check Windows' history is back.
- [ ] Hide from screenshots and screen sharing: with it on, a Snipping Tool capture shows a blank area where the history is; with it off, the history shows.
- [ ] Each After capturing choice does what it says (editor, copy, save, copy and save, pin).
- [ ] An editor round trip with every tool: draw, move, recolor, resize, undo, crop, copy, save, and paste into another app.
- [ ] Copy Text on a Chinese passage gives readable Chinese, and on a QR code gives its contents.
- [ ] A pin: drag, scroll to resize, right-click menu, ✕, Close All Pins.
- [ ] A scrolling capture of a long page, scrolled by hand.
- [ ] Full page capture (Ctrl+Shift+6) of a long web page and of an Excel sheet: it goes to the top, scrolls to the end by itself, and the picture has no gaps or repeats; Done stops it early; the pointer goes back where it was.
- [ ] Toasts, pins and the editor never show up in a new capture.
- [ ] Settings › Appearance: Dark and Light change every open window (Settings, an editor, the clipboard history) at once; Windows' setting follows Windows when you flip its mode; a new accent shows on switches, the editor's tool palette and selection, the capture overlay and the history's selected row.
- [ ] Open at login: turn it on, sign out, sign in, and check Drawer is in the tray.
- [ ] Typing Chinese (Microsoft Pinyin) into a text annotation.
- [ ] Split Rows on an Excel sheet and on a web table: the cut lines land between rows (move, add and remove a few), Repeat header puts the titles on each row, Send to Clipmark says how many rows it sent. Split a second page **Into** the same collection with the first row left out: the rows follow on in order. Paste a row into Telegram: it arrives as a photo.
- [ ] Split Rows on a small-print web table with shortened hashes, and on an Excel sheet at 100%: searching the start of a hash or any cell's text in Clipmark finds its row.
- [ ] Explorer shows the drawer icon on `Drawer.exe`, and Properties › Details shows the version from `drawer\assets\drawer.rc` (for example 1.5.0.0).
- [ ] The clipboard history's own checklist in [tools/clipmark/README.md](tools/clipmark/README.md).
- [ ] Typemark's own checklist in [tools/typemark/README.md](tools/typemark/README.md).
- [ ] Screenmark's own checklist in [tools/screenmark/README.md](tools/screenmark/README.md).
