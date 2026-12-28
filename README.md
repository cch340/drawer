<img src="macos/Resources/DrawerIcon-preview.png" width="112" alt="Drawer icon">

# Drawer

A set of small utility apps for macOS and Windows, in one menu bar (or tray) app:

- **Cropmark** captures your screen, then lets you mark up, measure and read what you captured.
- **Clipmark** keeps what you copy and pastes it back from a searchable list.
- **Typemark** turns abbreviations into text as you type, in any app.
- **Tilemark** (Mac only) moves and resizes windows with shortcuts.
- **Screenmark** records the screen, then cuts, zooms and turns recordings into GIFs.

Each can be switched off in Settings › General. What the Mac and Windows apps each have is in [docs/platforms.md](docs/platforms.md).

![The Cropmark editor with arrows, a box, an oval, a highlight, numbered steps, text and a blurred area](docs/images/editor.png)

## Cropmark

- **Capture** an area (drag, or click a window), the full screen, the same area as last time, a long page while you scroll, or a whole page that Cropmark scrolls for you. Captures can wait 3 or 10 seconds first.
- **Mark up** with arrows, lines, boxes, ovals, a pen, a highlighter, text, numbered steps and blur. Pick any color and one of four sizes; select, move, recolor and resize what you've drawn; crop; undo.
- **Measure and read.** While selecting, a magnifier shows the pixel color under the pointer. In the editor, a ruler measures the distance to the nearest edges. Copy Text reads the text or QR code in any area, on your Mac, using Apple's Vision framework.
- **Share** by copying, saving a PNG, dragging the image into another app, or pinning it above all your windows.
- **Split a table into rows.** **Split Rows** in the editor cuts a screenshot of a table (a spreadsheet, a web page) into one image per row, reads each row's text, and sends the rows to Clipmark, ready to paste one by one.

## Clipmark

Press **⌃⌥V** in any app. The clipboard history opens in the middle of the screen the pointer is on, with the search box ready: your clips on the left, and the selected one in full on the right, with buttons for what you can do with it.

| Key | Does |
|---|---|
| Type | Search. Words match anywhere in a clip, as typed. With **Fuzzy search** on (Settings › Clipmark; off by default), letters in order match too (`gcm` finds "git commit -m") |
| ↑, ↓, Page Up, Page Down | Move the selection |
| Tab, ⇧Tab | The next or previous filter: All, Text, Images, Files, Links, Pinned, then each collection (or click one) |
| ↩ | Paste into the app you were in, with its formatting (bold, links, tables) if it was copied with some |
| ⇧↩ | Paste as plain text: no formatting, and files paste as their paths |
| ⌘1 to ⌘9 | Paste that row |
| ⌘E | **Edit** before pasting. Text is edited in place (⌘S saves, Esc cancels; its formatting goes). An image opens in Cropmark's editor, where **Update Clip** puts it back |
| ⌘P | Pin or unpin. Pinned clips stay at the top and are never deleted |
| ⌘⌫ | Delete the clip |
| Esc | Close |

**Table rows from Cropmark** arrive as a **collection**: a chip on a row of their own under the filters, listed in table order, each row titled by its text. Collections stay apart from the history while you browse it, but a search from All finds their rows too, best match first. With a collection open, a search looks only in that one. They're kept until you delete them (right-click the chip, or Settings › Clipmark). To have each row land in the history as an ordinary clip instead, turn off **Keep rows together as a collection** in Settings › Cropmark.

| In a collection | Does |
|---|---|
| ↩ | Paste the row (as an image, text or both: Settings › Clipmark › Table rows). A long thin row gets a little blank margin, so chat apps send it as a photo, not a file |
| ⇧↩ | Paste the row's text: its columns separated by tabs, so it lands in a spreadsheet's cells |
| ⌥↑, ⌥↓ | Move the row up or down |
| ⌘↩ | **Paste in order** from this row: it's pasted now, and each time you press ⌘V in any app the next row is ready. A small panel at the bottom of the screen says which row is next; Esc (or its Stop) ends it, and so does the last row |

If a row's text was misread, right-click the collection's chip and choose **Read the Text Again**.

Double-clicking a row pastes it, and clicking elsewhere closes the history. While nothing is typed, clips are grouped under Pinned, Today, Yesterday and Earlier; a search lists them by how well they match. You can also type filters: `is:pinned`, `type:text`, `type:image`, `type:file`, `type:link`, `type:email`, `type:color`, `type:path`, and `app:<name>` (`app:safari`).

Pasting types ⌘V for you, and paste in order watches for your ⌘V and Esc. macOS allows both only with **Accessibility** permission (the same one full page capture uses). Without it, the clip is only put on the clipboard, and you press ⌘V yourself: a dialog explains this the first time after Drawer opens, and a short message says so after that.

**Text actions.** Select text in any app and press **⌃⌥A** to change its case, remove line breaks, extra spaces or duplicate lines, tidy JSON, convert a timestamp, remove tracking from links, add up numbers, or search your clips for it. Return puts the result in place of the text, ⌘↩ copies it. With nothing selected, they work on the text you copied last. In a terminal or on a web page, where the text can't be changed, the result is copied. Any action can have a shortcut of its own (Settings › Shortcuts). What was on your clipboard is put back, and the history keeps none of it. This needs Accessibility too.

**What it keeps:** text (with its formatting, when the app offered it), images (up to 20 MB) and file lists. Copying the same thing again moves it to the top. The 500 most recent unpinned clips are kept (change it in Settings); pinned clips are always kept.

**What it never keeps:** anything an app marks as private or temporary (password managers do), copies from the ignored apps (1Password, Bitwarden, KeePassXC, Dashlane, LastPass, Passwords and Keychain Access by default), anything copied while paused or while Clipmark is off, and Clipmark's own pastes.

**Privacy.** The history is in `~/Library/Application Support/Drawer/Clipmark/history.db`, encrypted with a key kept in your login Keychain, so the file on its own shows nothing you copied. The history window stays out of screenshots and screen sharing unless you turn that off in Settings › Clipmark.

## Typemark

Type an abbreviation in any app and it becomes its text: `;date` types today's date, `;reply` asks for a name and writes the whole message. Turn it on in Settings › General (it's off at first), allow **Accessibility** when macOS asks, then choose **Edit Snippets…** from the menu bar icon.

macOS has text replacement of its own (System Settings › Keyboard › Text Replacements). It does fixed text, and not every app takes it. Use Typemark for:

- **Every app**, including web-based ones such as Slack and VS Code. A group of snippets can be limited to some apps.
- **Variables:** `{date}`, `{time}`, or a format of your own (`{date:d MMMM yyyy}`), `{clipboard}`, `{cursor}` for where the cursor waits, and `{snippet:;sig}` for another snippet.
- **Blanks to fill in:** `{ask:Name}`, or a choice, `{ask:Status=Open|Closed}`. A small form asks before the text goes in. `{if:Name}…{else}…{end}` includes a part only when a blank is filled.
- **Formatted text**, written as Markdown: bold, italic, links, lists and headings.
- **Patterns:** the abbreviation `#(\d+)` with the text `https://example.com/ticket/{match:1}` turns `#123` into a link.
- **Text to keep and copy:** a snippet doesn't need an abbreviation. Every snippet has a **Copy** button in the Snippets window.
- **Search Snippets…** finds a snippet whose abbreviation you forgot, and puts it in. Give it a shortcut in Settings › Shortcuts.

An abbreviation expands after a space, Return or punctuation, or right away if you prefer (Settings › Typemark, or per snippet). `;Addr` starts the text with a capital, `;ADDR` types it all in capitals.

**Import** (the ⋯ button in the Snippets window) brings in your macOS text replacements, a `snippets.json` from Drawer on Windows, or a CSV. **Snippet** on a text clip in Clipmark makes a snippet of it.

**Privacy.** Typemark keeps the last 64 characters typed in memory, to find abbreviations, and never writes them anywhere. macOS shows it nothing typed in password fields, and it ignores password managers and any app you list. Snippets are plain text in `~/Library/Application Support/Drawer/Typemark/snippets.json`, so don't keep passwords in them. It doesn't expand while an input method such as Pinyin is on.

## Tilemark

Moves and resizes the window in front, on the Mac (Windows has Snap for this). Turn it on in Settings › General (it's off at first) and allow **Accessibility** when macOS asks.

| Shortcut | Does |
|---|---|
| ⌃⌥← → ↑ ↓ | Left, right, top or bottom half. Press it again for two thirds, then one third |
| ⌃⌥↩ | Maximize: fill the screen, but not full screen mode |
| ⌃⌥⌘→, ⌃⌥⌘← | The next or previous display, in the same layout |
| ⌃⌥⌫ | Back to the size and place it had |
| ⌃⌥C | Center |
| ⌃⌥U, I, J, K | Quarters: top left, top right, bottom left, bottom right |
| ⌃⌥D, F, G | Thirds: first, center, last |
| ⌃⌥E, T | The first or last two thirds |

**Almost Maximize** has no shortcut until you set one. Change them all in Settings › Tilemark, or choose a layout from **Tilemark** in the menu bar menu. If another window manager (Raycast, Rectangle, Magnet) has the same shortcuts, turn them off there, or both may move the window.

## Screenmark

Records an area, a window or the full screen as an MP4, with the computer's sound and your voice. Everything stays on your Mac. (On Windows: [its page](windows/tools/screenmark/README.md).)

1. Press **⌃⇧7** and drag an area, click a window, or press Return for the full screen. **⌃⇧8** takes the screen the pointer is on.
2. A bar shows what will be recorded: computer sound, microphone, pointer, rings around clicks, shortcuts you press, camera, and **Zoom and polish afterwards**. Press **Record** or Return.
3. Press **⌃⇧7** again, or **Stop**, to finish. **⌃⇧9** pauses and goes on.

A panel at the bottom right then has **Copy** (the file, to paste into a chat or folder), **Edit**, **Folder** and Trash. Drag its picture to drop the file somewhere. Recordings are saved in `Movies/Screen Recordings`. If Drawer or the Mac goes down while recording, the recording is recovered the next time Drawer opens, up to about its last second.

The bar and the marks around the area are never in the video. The rings, the shortcuts (like ⌘C, never what you type) and the camera are, because they're for whoever watches. Drag the camera's round picture anywhere, and scroll on it to resize it.

**Editing.** **Edit** in the panel, or **Edit a Recording…** in the menu for any MP4 or MOV. Drag the ends of the timeline to cut them off, choose a shape (16:9, square, vertical) and a background, and save a video or a GIF next to the recording, which never changes.

A recording made with **Zoom and polish afterwards** opens in the editor when it stops. It zooms in on your clicks by itself: move, stretch or delete each zoom under the timeline, or add one with **Zoom here**. The pointer's size, its movement, the rings and the shortcuts can be changed there too. The recording itself has no pointer; what it did is kept next to the video, in `….track.json`.

**Making a video smaller.** **Compress a Video…** in the menu, or "Compress a Video" in Drawer's panel, takes any MP4, MOV or M4V, not only recordings. Choose **Best quality** (the same size of picture, up to 4K), **Balanced** (at most 1080p), **Smaller file** (at most 720p, 30 frames a second) or **Size limit** (at most 10, 16, 25, 50 or 100 MB). It shows about how big the result will be, and saves it next to the original as `… compressed.mp4`. The original never changes. HDR videos become ordinary ones.

## Install

Needs macOS 14 Sonoma or later. The glass look appears on macOS 26 and later.

1. Download `Drawer-macOS-<version>.dmg` from [Releases](../../releases), open it, and drag **Drawer** to **Applications**. It works on Apple silicon and Intel Macs. (Up to version 1.2.0 the Mac download was a zip, and up to 1.1.0 it was `Cropmark-<version>.zip` with Cropmark.app. Drawer keeps its settings and permissions; delete Cropmark.app once Drawer runs.)
2. Open Drawer. It isn't notarized by Apple, so macOS blocks it the first time: click **Done**, not Move to Trash. Go to **System Settings → Privacy & Security**, scroll to the message about Drawer, and click **Open Anyway**.
3. A window opens to set Drawer up: start new or bring your settings from another PC or Mac, choose the tools, and allow what they need. For Screen Recording, turn on Drawer in **System Settings → Privacy & Security → Screen & System Audio Recording**, and let macOS reopen it.
4. Press **⌃⇧2** to capture an area.

**Updates.** Drawer can look for a new version once a day (you choose when you set it up), or when you choose **Check for Updates…** in its menu. It downloads and installs one only when you say so, then opens again with your settings and permissions as they were. The switch is in **Settings › About**. The check asks GitHub for the newest version and sends nothing about you.

Version 1.2.0 and earlier can't update themselves: quit Drawer (menu bar icon → Quit Drawer), then install the new one as above and choose Replace. That one time, macOS asks for the permissions again, and asks for your login password so Drawer can use its key in your Keychain (that key opens your clipboard history; choose **Always Allow**). If a permission looks on but doesn't work, remove Drawer from that list with **−** and add it again.

Drawer lives in the menu bar. While an editor or Settings window is open it also shows in the Dock and in ⌘Tab.

Full page capture (⌃⇧6), Clipmark's paste, Typemark, Tilemark and showing shortcuts in a recording need **Accessibility** permission. macOS asks for the microphone and the camera when you first switch them on in Screenmark. **Settings › General › Permissions** shows what's allowed and opens the right page of System Settings (the menu bar menu says **Permissions Needed…** while something is missing): turn on Drawer in **System Settings → Privacy & Security → Accessibility**, then try again.

**On Windows 11:**

1. Download `Drawer-Setup-<version>.exe` from [Releases](../../releases) and open it. It isn't signed, so SmartScreen may warn: click **More info → Run anyway**. It installs Drawer for you only, so Windows doesn't ask for an administrator. (Up to version 1.2.0 the download was a zip. Drawer keeps your settings and history; delete the `Drawer.exe` you unzipped.)
2. Setup's last page opens Drawer (later, open it from Start). The first time, a window sets it up: start new or bring your settings from another PC or Mac, and choose the tools. It lives in the notification area (tray), by the clock. **Ctrl+Shift+D** opens its panel, which finds and starts everything it does.
3. If you want it to work while Task Manager or another app running as administrator is in front, open **Settings › General** and click **Turn On…** under Permissions. Windows asks once, then Drawer moves to `C:\Program Files\Drawer`.

Updates work as on the Mac, with **Check for Updates…** in the tray menu. In Program Files, Windows asks for an administrator's approval each time. To update from version 1.2.0 or earlier, quit Drawer (right-click its tray icon → Quit Drawer), then run the new Setup. To uninstall, use Windows' **Settings › Apps › Installed apps**; it asks whether to delete your settings and history too.

There's also `Drawer-Windows-<version>.zip`, with `Drawer.exe` by itself, to run without installing. See [windows/README.md](windows/README.md).

## Shortcuts

Change these in **Settings → Shortcuts**.

| Shortcut | Does |
|---|---|
| ⌃⇧D | Open Drawer's panel |
| ⌃⇧1 | Capture the full screen |
| ⌃⇧2 | Capture an area |
| ⌃⇧3 | Copy the text in an area |
| ⌃⇧4 | Scrolling capture |
| ⌃⇧5 | Capture the last area again |
| ⌃⇧6 | Full page capture (Cropmark scrolls for you) |
| ⌃⌥V | Clipboard history |
| ⌃⌥A | Text actions on the selected text |
| ⌃⇧7 | Record an area or window, or stop recording |
| ⌃⇧8 | Record the full screen, or stop recording |
| ⌃⇧9 | Pause or resume a recording |

**Drawer's panel** opens your apps and has everything Drawer can do. Type to search, choose with ↑ ↓ and Return, or press Tab for one tool's features. Before you type, it lists what you used last. On the Mac it also:

- **opens apps:** `saf` for Safari, `vsc` for Visual Studio Code. ⌘↩ shows the app in Finder. What you open most comes first.
- **finds files and folders** in your home folder by name: `invoice march`. ⌘Y previews one, and so does Space once you've moved with the arrows. macOS keeps Desktop, Documents, Downloads and iCloud Drive from Drawer until you allow them: choose **Find files in Desktop, Documents and Downloads too…** in the panel, or **Allow…** in Settings › General.
- **finds snippets and clips,** once you turn them on in Settings › General; they're off at first. Return puts the snippet in the app you're in, or pastes the clip. With clips in it, the panel stays out of screenshots and screen sharing like the clipboard history does. While clips are off, **Search clips for "…"** opens the history with what you typed.
- **works out sums and conversions:** `1250*1.08`, `15% of 85`, `10 kg in lb`, `32f to c`. Return copies the answer.
- **searches the web** for what you typed, or opens it when it's an address. Nothing is sent before you choose that. Google, DuckDuckGo or Bing: Settings › General.

**In place of Spotlight:** Settings › Shortcuts › **Use ⌘Space…** puts Drawer's panel on ⌘Space on the Mac. It shows what to turn off in System Settings, has you try the keys, and only then changes the shortcut. **Back to ⌃⇧D** undoes it.

**Open Drawer** in the menu bar menu shows it too, and so does opening Drawer again while it runs.

**While selecting:** drag to select, click a window to take just that window, press **C** to copy the color under the pointer, and press **Esc** or right-click to cancel.

**In the editor:**

| Key | Tool or action |
|---|---|
| V | Select: drag to move, arrow keys nudge (Shift for 10 px), Delete removes |
| A, L, R, O | Arrow, line, box, oval (hold Shift for 45° lines and squares) |
| P, H | Pen, highlighter |
| T, N | Text (double-click text to edit it), numbered step |
| B, C, M | Blur, crop, ruler |
| [ and ] | Smaller or larger |
| ⌘+, ⌘−, ⌘0, ⌘9 | Zoom in, zoom out, actual size, fit to window (pinch and ⌘-scroll work too) |
| ⌘C, ⌘S, ⌘Z, ⇧⌘Z | Copy, save as PNG, undo, redo |
| Esc | Close the editor (it asks first if you haven't copied or saved) |

## Settings

<img src="docs/images/settings.png" width="360" alt="Drawer's Settings">

- **General:** the permissions macOS has given Drawer, open at login, and which tools are on. A tool that's off has no shortcuts or menu items; Clipmark off doesn't watch the clipboard, and Typemark off (as it is at first) doesn't watch the keyboard. Their history and snippets are kept. Whether Drawer's panel finds files, snippets and clips, where it searches the web, and a button to forget what you've used in it. **Export…** and **Import…** move Drawer to another device (below).
- **Appearance:** light, dark, or the macOS setting (the default), and one accent color for Drawer's own controls and marks: magenta (the default), the macOS accent color, or nine others. Open windows change at once. Annotation colors don't change.
- **Cropmark:** what happens after a capture (open the editor, copy, save, copy and save, or pin), whether Copy closes the editor, the tool the editor starts with (Box by default), whether Split Rows keeps a table's rows together as a collection, the save folder, and the shutter sound.
- **Clipmark:** keep clipboard history (off pauses it), hide from screenshots and screen sharing, fuzzy search (off by default), text actions, clips to keep (100 to 5000), Clear History (keeps pins), what pasting a table row puts on the clipboard, the collections (to delete one), and the apps whose copies are never kept.
- **Typemark:** expand snippets (off pauses it), Edit Snippets…, when abbreviations expand, and the apps where they never do.
- **Tilemark:** its shortcuts, and whether pressing a half again changes its size.
- **Screenmark:** what to record, what to show whoever watches, frames per second, the countdown, and the folder for recordings.
- **Shortcuts:** record your own, grouped by tool. Drawer warns you if macOS already uses one, and on Windows if another app does. **Use ⌘Space…** opens Drawer's panel in place of Spotlight on the Mac.

### Move to another device

**Settings › General › Export…** saves what you choose in one `.drawer` file: settings, snippets, pinned clips and collections, and the rest of the clipboard history. Copy the file to the other Mac or PC and choose **Import…** there: Drawer on Windows opens the same files (Settings › General › Move to another device).

- Before anything changes, Import lists what will be imported and what won't, and why. You can leave parts out.
- A file with clips needs a password, since clips can hold anything you copied. It can't be recovered if you forget it.
- Importing replaces the settings, and adds the snippets and clips to what's there. Nothing is deleted; where an abbreviation is already used, the snippet there stays.
- Copied files aren't included, and macOS asks for Drawer's permissions again on the other Mac. Between a Mac and a PC, shortcuts, app lists and the save folder stay as they are, since they differ between the systems.

The menu bar icon's menu has **Open Drawer** and a submenu for each tool that's on, with everything it does and the shortcuts, then Settings, About and Quit.

## Start captures from other apps

Drawer answers these links, so anything that can open a link can start a capture: Terminal (`open cropmark://area`), the Shortcuts app ("Open URLs"), Raycast, or a Logitech mouse button.

| Link | Does |
|---|---|
| `cropmark://area` | Capture an area |
| `cropmark://fullscreen` | Capture the full screen |
| `cropmark://text` | Copy the text in an area |
| `cropmark://scrolling` | Scrolling capture |
| `cropmark://fullpage` | Full page capture |
| `cropmark://lastarea` | Capture the last area again |
| `cropmark://settings` | Open Settings |

### Logi Options+

The Cropmark plugin adds the six capture actions to Logi Options+ for the **Actions Ring** (and the MX Creative Console). Options+ doesn't let plugin actions sit directly on a mouse button. For a one-press button, use a keystroke instead (see the end of this section).

1. Download `Cropmark-Logi-Plugin-<version>.lplug4` from [Releases](../../releases).
2. Install it with Logitech's plugin tool (needs the [.NET SDK](https://dotnet.microsoft.com/download) 10 or later):
   ```sh
   dotnet tool install --global LogiPluginTool
   DOTNET_ROLL_FORWARD=Major ~/.dotnet/tools/logiplugintool install Cropmark-Logi-Plugin-<version>.lplug4
   ```
3. In Logi Options+, open the **Actions Ring** settings and add actions from the **Cropmark** plugin, then set a mouse button to open the Actions Ring. If Cropmark isn't listed, use **Restart Logi Plugin Service** in the Options+ settings.

For one press on a button, with or without the plugin, set the button to **Keystroke assignment** and press a Cropmark shortcut, such as ⌃⇧2 for Capture Area.

## Build from source

Needs Xcode 16 or later (Swift 6).

```sh
git clone https://github.com/cch340/drawer.git
cd drawer
macos/scripts/build.sh run
```

`macos/scripts/build.sh` builds `macos/build/Drawer.app` and signs it with your first Apple Development certificate, so macOS keeps the Screen Recording and Accessibility permissions from one build to the next. Without a certificate it signs ad hoc, and you may need to grant them again after each build. Set `SIGN_IDENTITY` to choose a certificate.

Other scripts:

| Script | Does |
|---|---|
| `macos/scripts/release.sh` | Builds the Mac release downloads into `dist/` |
| `windows\scripts\release.ps1` | Builds the Windows release downloads into `dist\` |
| `swift scripts/make-icon.swift` (from `macos/`) | Redraws the app icon |
| `integrations/CropmarkPlugin/install.sh` | Builds and installs the Logi Options+ plugin |

### Where things are

How each part works is written up in [docs/modules](docs/modules/README.md). The Mac app is one Swift target, `macos/Sources/Drawer`: the shell at its top level, each tool in a folder.

| Path | What's in it |
|---|---|
| `macos/Sources/Drawer/AppDelegate.swift` | The shell: menu bar menu, shortcuts, links, which tools are on |
| `macos/Sources/Drawer/Preferences.swift`, `SettingsWindow.swift` | Settings and shortcuts |
| `macos/Sources/Drawer/DebugHarness.swift` | Opens single parts of the app for testing (see the comment at the top) |
| `macos/Sources/Drawer/Cropmark/CaptureController.swift` | Capture flow: permission, grabbing screens, what happens after |
| `macos/Sources/Drawer/Cropmark/SelectionOverlay.swift` | The frozen-screen selection with magnifier and window picking |
| `macos/Sources/Drawer/Cropmark/EditorWindowController.swift`, `EditorToolbar.swift`, `EditorCanvasView.swift` | The editor: toolbar, tool palette, drawing, zoom, undo |
| `macos/Sources/Drawer/Cropmark/Annotations.swift` | Annotation types and how they're drawn and exported |
| `macos/Sources/Drawer/Cropmark/ScrollStitcher.swift`, `ScrollingCapture.swift`, `FullPageCapture.swift` | Scrolling and full page capture |
| `macos/Sources/Drawer/Cropmark/TextRecognizer.swift` | Text and QR code reading |
| `macos/Sources/Drawer/Cropmark/RowSplitter.swift`, `SplitRows.swift` | Split Rows: finding the rows, the split bar, the hand-over to Clipmark |
| `macos/Sources/Drawer/Clipmark/` | The clipboard history: watching, the encrypted store, search, the popup |
| `macos/Sources/Drawer/Screenmark/` | Screen recording: the recorder, the bar, the editor, exporting |
| `integrations/CropmarkPlugin/` | The Logi Options+ plugin (C#, Logi Actions SDK) |

## Known limitations

- Scrolling capture works scrolling down only. Fixed footers and lists of identical rows can confuse it.
- **Full page capture** selects an area the same way, then scrolls it for you: to the top first, then down to the end (the pointer moves over the area while it runs, so leave the mouse alone; Done stops early and keeps what it has). It works in any app that scrolls, not only browsers, but it sees the page as it's shown, so a header that stays at the top of the page can repeat in the picture.
- A selection can't span two displays.
- Drawer leaves its editors, pinned screenshots and messages out of captures and recordings. Its Settings, Snippets window and panels do show.
- Release builds aren't notarized, so macOS asks you to allow the app the first time (see [Install](#install)).

## Windows

The Windows 11 version is written in Rust, in [windows/](windows/README.md). It has the same shortcuts, tools and `cropmark://` links (Clipmark's shortcut is Ctrl+Alt+V there). To build and install it, run `windows\scripts\build.ps1 -Run` from PowerShell; see [windows/README.md](windows/README.md) for the rest.

## Releasing

One tag releases both apps. GitHub Actions (`.github/workflows/release.yml`) builds the Mac app on a Mac and the Windows app on Windows, side by side, and creates the GitHub Release as soon as Windows is ready. The Mac app is added to it when its build is done.

1. Set the same version in `macos/Resources/Info.plist` (`CFBundleShortVersionString`, and raise `CFBundleVersion`: Mac copies compare it to find an update), `windows/Cargo.toml` (`[workspace.package] version`), `windows/drawer/assets/drawer.rc` (`FILEVERSION`, `PRODUCTVERSION` and the two version strings) and `integrations/CropmarkPlugin/src/package/metadata/LoupedeckPackage.yaml`.
2. Commit, push the branch and try it first: Actions › Release › **Run workflow** on that branch builds everything as a release does, and publishes nothing. The checks on a pull request don't: GitHub's Mac has an older compiler, which can refuse only the release build. Then `git tag -a vX.Y.Z -m "Drawer X.Y.Z"` and `git push --follow-tags`.
3. The workflow refuses to build if a version doesn't match the tag. The release first has the Windows files, and a line in its notes that the Mac app is on its way; until that is added, Macs are still offered the version before. GitHub can take long to find a free Mac, or give up after 15 minutes: open the run and choose **Re-run failed jobs**, which does only the Mac part. When it finishes, the release has the Mac installer (`Drawer-macOS-<version>.dmg`), the list Mac copies read to update (`appcast.xml`), the Windows installer (`Drawer-Setup-<version>.exe`) and zip (`Drawer-Windows-<version>.zip`), the list Windows copies read to update (`windows-update.json`) and `SHA256SUMS.txt`.
4. To release Windows alone, leave the version in `Info.plist` as it is. When the Mac is ready, set its version to the one that's out (raise `CFBundleVersion` too), commit, and push a tag with `-mac` at the end, `vX.Y.Z-mac`: its files are added to that release. If a newer Windows version came out meanwhile, use that one's version. To release the Mac alone, leave the version in `windows/Cargo.toml` and `drawer.rc` as it is: the release has the Mac's files, and Windows copies go on finding the version they have. Windows' next release then takes a version above it.
5. The Logi plugin can't be built on GitHub's machines. Build it on a Mac with `macos/scripts/release.sh` and attach the `.lplug4` to the release by hand.

**Building the Mac's part on your own Mac**, when GitHub has none free. It needs the release keys in `~/.drawer-release` and Google's file in `~/.drawer-google/client.json` (without that one, the app can't sync).

1. Push the tag as above. If Windows is in the release too, wait until its files are out. Then cancel the workflow run, or it would replace your files when it finds a Mac.
2. With the tag's code checked out, run `macos/scripts/release.sh`, then `macos/scripts/check-updater.sh`.
3. Check the app in `dist/Drawer-macOS-<version>.dmg`: the version, `google-client.json` in its Resources, and `sdk 26.5` or later from `otool -l` on its program (an older one gives it the older look).
4. Run `GH_REPO=cch340/drawer .github/scripts/publish.sh mac vX.Y.Z dist`.

The Mac app, and the updates of both, are signed with keys that are kept outside the repository: see [docs/modules/updates.md](docs/modules/updates.md) for where they are, how to back them up, and the three secrets the workflow needs in GitHub's `release` environment.

To try the builds without releasing, run the workflow from the **Actions** tab (**Release → Run workflow**). The builds are kept as downloadable files, and no release is made.
