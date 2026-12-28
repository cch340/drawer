# App shell

**Files:** `App.swift`, `AppDelegate.swift`, `Launcher.swift`, `LauncherChecks.swift`, `Welcome.swift`, `WelcomeChecks.swift`, `HotKeys.swift`, `DockPresence.swift`

Drawer's shell: starts the app, makes sure only one copy runs, owns the menu bar icon and its menu, switches tools on and off, registers the global shortcuts, answers `cropmark://` links, and decides when Drawer shows in the Dock. The tools hang off it: Cropmark through `CaptureController`, Clipmark through `ClipmarkController` (see [Clipmark](clipmark.md)), Typemark through `TypemarkController` (see [Typemark](typemark.md)), Tilemark through `TilemarkController` (see [Tilemark](tilemark.md)).

## Start-up

`DrawerMain.main()` (`App.swift`) first asks `DebugHarness.runIfRequested()`. If a `--debug-*` flag is present, the harness takes over and the normal app never starts (see [Tooling](tooling.md)). Otherwise it creates `AppDelegate` with activation policy `.accessory`. `Info.plist` also sets `LSUIElement`, so there's no Dock icon at launch.

`AppDelegate.applicationDidFinishLaunching`:

0. `takeOverAsOnlyCopy()`. Another process with the same bundle ID (`local.cropmark`) is either the app from before the rename (executable `Cropmark`), which is asked to quit (Drawer waits up to 3 s so it lets go of its shortcuts), or another Drawer, which is brought forward while this one quits. The unbundled harness has no bundle ID and skips this.
   Then `Welcome.beginIfNew`, before anything is saved (see [The welcome window](#the-welcome-window-welcomeswift)).
1. Installs `MainMenu.make()` as `NSApp.mainMenu`.
   - The menu is invisible while the app is menu-bar only, but its key equivalents still route ⌘C, ⌘S, ⌘Z, zoom and the rest to editor windows.
   - It becomes the visible menu bar while the app is `.regular` (see below).
2. Opens Clipmark (`ClipmarkController.open()`). If the history can't open (no Keychain key, the database won't open), Drawer still runs: the error is kept in `clipmarkProblem`, the shortcut shows it as a toast, and Settings › Clipmark shows a warning.
3. Creates the status item with `Brand.menuBarImage()` (a drawer-chest template image) and builds the menu and shortcuts with `rebuildMenu()`, then subscribes to:
   - `$shortcuts`: re-registers when the user changes one.
   - `$isRecordingShortcut`: unregisters everything while the Settings window is listening for keys, so the combination being recorded isn't swallowed by the old shortcut.
   - `$cropmarkEnabled`, `$clipmarkEnabled`: rebuilds the menu and shortcuts (a tool that's off has neither), and switches Clipmark's watching on or off.
   - `$typemarkEnabled`: the same for Typemark, asking for Accessibility when it's switched on, and offering Clipmark's Snippet button only while it's on.
   - `$tilemarkEnabled`: rebuilds the menu and shortcuts, asking for Accessibility when it's switched on.
   - `$screenmarkEnabled`: rebuilds the menu and shortcuts; switched off, a recording that's running is saved.
   - `ClipmarkSettings.$textActions`: rebuilds the menu and shortcuts.
   - `ClipmarkSettings.objectWillChange`: `ClipmarkController.applySettings()` (a smaller limit prunes at once; hide-from-captures applies to an open popup).

## The welcome window (`Welcome.swift`)

A new install starts with a window that sets Drawer up: set up as new, sync with other devices, or import a `.drawer` file, the tools (all on), the permissions those tools need, then Open at login, the daily look for updates, and where Drawer's icon is. It asks for choices only; it isn't a tutorial. Windows has the same one (`windows/drawer/src/welcome.rs`).

- **Only for a new install:** `Welcome.isNewHere` is true when there's no `Application Support/Drawer` and no setting of Drawer's or Cropmark.app's (macOS's own keys don't count). It has to be asked before anything is saved or the history is opened. The defaults of Typemark and Tilemark are still off, for people who had Drawer already: `beginIfNew` switches every tool on.
- **Syncing** is `SyncController`'s (`docs/modules/sync.md`); the window only shows it (`WelcomeModel.followSync`). A device with nothing of its own joins without asking; otherwise the window says first what will change. Closing the window or Back while the browser is open stops the sign-in.
- **The step is `Preferences.welcome`**, nil once it's done. Allowing Screen Recording makes macOS reopen Drawer, which then comes back to the same step. Quitting halfway does too; closing the window is being done (`windowShouldClose`), and keeps what was chosen. The last page's switches count only if that page was shown.
- **While it's set, Clipmark and Typemark don't start** (`AppDelegate.startWatching` and the sinks of their switches), switching a tool on brings up no permission dialog, and the panel, their shortcuts and opening Drawer again bring the window forward instead.
- Import comes before the tools, because a file says which of them are on. It's Settings' sheet (`ImportSheet`).
- The permissions page asks macOS once a second, since a permission arrives without a notification. It's left out when no tool that's on needs one.

## Tools

`DrawerTool` (`Preferences.swift`) lists the tools: `cropmark`, `clipmark`, `typemark`, `tilemark` and `screenmark`, with a title and summary for Settings › General. `Preferences.cropmarkEnabled`/`clipmarkEnabled`/`typemarkEnabled`/`tilemarkEnabled`/`screenmarkEnabled` say which are on, and every `CommandID` has a `tool`. The menu starts with **Permissions Needed…** (opens Settings › General) while a permission that a tool in use needs is missing (`Permission.anyMissing`, read each time the menu opens), then **Open Drawer** (the panel, below). Then comes a submenu for each tool that's on, with its name and icon (`DrawerTool.symbol`, also its Settings tab's; `makeMenu(for:)`), so the menu stays short:

- Cropmark: the six captures, Delayed Capture, Close All Pins.
- Clipmark: Show Clipboard History, Text Actions… (while they're on), Pause Clipboard History (checked while paused), Clear Clipboard History… (asks first; keeps pins).
- Typemark: Search Snippets…, Edit Snippets…, Pause Snippets (checked while paused).
- Tilemark: every layout, with a small picture of each.
- Screenmark: Record Area or Window…, Record Full Screen…, or Stop Recording and Pause/Resume Recording while it records (`ScreenmarkController.onChange` rebuilds the menu); Edit a Recording…, Compress a Video…, Open Recordings Folder.

Below them, always: Settings…, Check for Updates… (only in a release), About Drawer, Quit Drawer. **Update to 1.3.0…** is at the top while a version is waiting (see [Updates](updates.md)). `--debug-menu` prints the menu.

## The panel (`Panel/`)

⌃⇧D, **Open Drawer** in the menu, or opening Drawer again (Finder, Spotlight) shows a panel that opens apps and files, works out sums, searches the web and starts everything Drawer can do. Its features and tiles are a port of the Windows app's `drawer/src/launcher.rs`, plus Tilemark's layouts; the rest is on the Mac only so far. The whole of it is in the [design](../superpowers/specs/2026-12-28-panel-search-design.md).

| Row | When | Return |
|---|---|---|
| A sum or a conversion | What's typed reads as one | Copies the number |
| Apps and features, at most 8 | From the first letter | Opens or starts it. ⌘↩ shows an app in Finder |
| Snippets, then clips, at most 3 of each | From the second letter, while each is on in Settings (off at first) and so is its tool | Puts the snippet in the app behind, after its form if it has blanks; pastes the clip there |
| Files and folders, at most 6 | Those opened before from the second letter, the rest from the third | Opens it. ⌘↩ shows it in Finder, ⌘Y previews it (Space too, after an arrow) |
| Open … for an address, or else Search the web for "…" | Always: an address right after the apps, the search after the files | Opens the browser |
| Search clips for "…" | From the second letter, while Clipmark is on and clips aren't listed | Opens the clipboard history with that search |
| Find files in Desktop, Documents and Downloads too… | While files are looked for, until macOS has asked | Has macOS ask about each folder |

- `Launcher` is pure: `entries` (the features of the tools that are on, then one for Settings, which its pages' words find too), `starting` (the list before anything is typed: Stop and Pause while recording, the last six used, then suggestions) and `step` (the arrows).
- `PanelRanking` is pure too: how well a name matches, the order, and `rows`, the whole list for what's typed. Among equally good matches, what's used more comes first; those never used take turns, a feature then an app.
- `Sum` and `Conversion` say nothing rather than something wrong: about a date, a phone number, or text they don't understand to the end. `NSExpression` isn't used, because it ends the app on text it can't read.
- `shared/panel-cases.json` has the sums, conversions, addresses and matches that both apps must get right. A rule that changes gets a case first.
- `AppList` reads the usual folders, hidden files included (Safari is one), at launch and each time the panel opens. Not Spotlight's index: that has every helper inside another app, and no Safari.
- `PanelUse` keeps what was chosen, how much and when, in `~/Library/Application Support/Drawer/panel.json`: never what was typed. It isn't exported or synced, and Settings › General › Forget empties it.
- `FileSearch` finds files by name in the home folder, in Spotlight's index (`MDQuery`), off the main thread, 150 ms after the last key. `isForPrograms` (pure) leaves out what programs keep: hidden things, `node_modules`, `build`, and `~/Library` but for the clouds' folders. `FileList` has the files opened before, which match at once.
- `PanelTexts` (pure) searches snippets and clips. Made off the main thread each time the panel opens, 60 ms for 5,000 clips, with capitals and accents out of the way, so that a letter then takes a few ms. A snippet is found by its abbreviation first, then its text and group; a clip by its text, or its files' names, and shown by the line that has it. Unlike the history, not by the app it was copied in: `safari` would list whatever was copied there last.
- `FileAccess` has macOS ask about Desktop, Documents, Downloads and iCloud Drive, by looking in them. `FilePreview` is Quick Look beside the list.
- `LauncherModel` has the state and the keys; `LauncherView` draws it; `LauncherController` opens it and does what's chosen, features through `AppDelegate.features()` and `start(_:)`.
- Type to search. ↑ ↓ and ↩, or a click, choose. Tab and ⇧Tab go through the tools, whose features are tiles. Esc goes back, then closes; so does the shortcut, or a click anywhere else.

**⌘Space in place of Spotlight** (`SpaceGuide`, opened from Settings › Shortcuts) goes in three steps, and the shortcut changes only at the last:

1. macOS lets go of it. `SpaceGuide.holder` (pure) reads `AppleSymbolicHotKeys`, once a second while the guide is open: Spotlight's is number 64, and it's on when it's missing. System Settings calls it Show Spotlight search.
2. ⌘Space is seen to reach Drawer (`HotKeyCenter.listen`).
3. **Use ⌘Space** gives it to `openDrawer`; **Back to ⌃⇧D** gives back what was there before.

Step 2 is there because macOS doesn't say when another app has a shortcut: it lets both have it, and both open. So the guide also names Raycast, Alfred or LaunchBar when one is running.

Things to know before changing it:

- **Return acts when it's let go.** Held, it would go on repeating into the app behind. So the panel's monitor gets `keyUp` too.
- **The app behind must have the keys before a feature starts**, because pasting, Text actions and Tilemark work on it. The panel never activates Drawer, so 100 ms is enough. But opening Drawer from Finder does put Drawer in front: `LauncherController` remembers the app used before (`lastApp`) and hands over to it when Drawer has no window open.
- **It opens by itself only for a person.** `applicationShouldHandleReopen` runs when Drawer is opened while it runs, not at login, for a `cropmark://` link or after an update. Starting Drawer by hand shows nothing, unlike on Windows (a new install's first start shows the welcome window): macOS doesn't reliably say whether that launch was at login, and a panel there would take the keys.

- **With clips in it, the panel is hidden from captures and screen sharing as the clipboard history is** (`LauncherController.sharing`, Clipmark's **Hide from screenshots and screen sharing**), also before anything is typed. Snippets alone don't hide it: their window shows too.
- **Which snippets and clips were chosen isn't kept,** nor are they listed before something is typed: someone may be watching.
- **Typemark holds off while the panel is open** (`TypemarkController.isPanelOpen`). The app behind stays in front, so its keyboard watcher would take `;reply` and Return in the search box for an abbreviation, and expand it there.
- **Files come in later, and nothing moves for them.** `PanelRanking.adding` puts them below the files, clips and snippets that are there, and below an address, so Return on `github.com` never opens a file with that name instead. A row the person moved to stays marked, and while Return is down they're dropped.
- **Without permission macOS says nothing:** it leaves Desktop, Documents, Downloads and iCloud Drive out of what's found, as if they were empty. Asked by a program started from a terminal, it finds them with the terminal's permissions, so the harness can't show this. The ordinary permission for each folder is enough; it doesn't take Full Disk Access.
- **Ask the index for the dates with the question** (`MDQueryCreate`'s value list). Asked for one by one, those of 5,000 files took over a second.
- **The preview is a `QLPreviewView`**, not the usual `QLPreviewPanel`, which belongs to the app in front.

**Adding a feature:** a `CommandID` needs only its line in `Launcher.entries`; anything else gets a `Feature` case and its line in `AppDelegate.start`.

## Quitting

`applicationShouldTerminate` waits (`.terminateLater`) while Screenmark records or saves, until the file is finished.

## Commands

Drawer's own `openDrawer` (its `tool` is nil), the six capture actions, Clipmark's `clipboardHistory` and `textActions`, the single text actions (`CommandID.textAction`), Typemark's `searchSnippets` and `pauseSnippets`, Tilemark's layouts (`CommandID.tile`), and Screenmark's `recordArea`, `recordScreen` and `pauseRecording` are `CommandID` cases (defined in `Preferences.swift`; `CommandID.captures` is the six). `clipboardHistory` toggles the popup. Every way of starting a capture ends in `AppDelegate.run(_:fromMenu:)` → `CaptureController.start(_:delay:countdown:)`.

| Trigger | Where |
|---|---|
| Global shortcut | `registerShortcuts` → `HotKeyCenter.register` |
| Status menu item | `runCommand(_:)`. Uses a 0.2 s delay so the closing menu isn't captured. |
| Delayed Capture submenu | `runDelayed(_:)` → `start(mode, delay: 0.2, countdown: 3 or 10)` |
| `cropmark://…` link | `application(_:open:)` |
| Logi Options+ plugin | opens a `cropmark://` link (see [Logi plugin](logi-plugin.md)) |

**Links.** The host is lowercased and hyphens are removed, then matched against `CommandID.rawValue.lowercased()`. So `cropmark://lastarea` and `cropmark://last-area` both work. Only captures have links. `settings` opens Settings on the Cropmark tab. A capture link while Cropmark is off shows a "Cropmark is switched off" toast; anything else shows "Unknown Cropmark link". The scheme is declared under `CFBundleURLTypes` in `macos/Resources/Info.plist`. macOS learns about it when the app is first opened, or via `lsregister -f macos/build/Drawer.app`.

**Adding a command:**
1. Add a `CommandID` case with a `title`, `defaultShortcut` (nil for none) and `tool` (nil for Drawer's own).
2. Handle it in `AppDelegate.run`, and add it to its tool's items in `makeMenu(for:)`. (`CommandID.captures` is every command of Cropmark's.) Give it a line in `Launcher.entries` too.

The menu, shortcut recording and link support then come for free. Add a matching Logi action if wanted.

## Global shortcuts (`HotKeyCenter`)

- It uses Carbon's `RegisterEventHotKey`, which needs no Accessibility permission (unlike event taps).
- One `InstallEventHandler` callback receives every hot key press and looks up the handler by ID. The IDs carry the signature `'SCRN'`.
- Carbon delivers presses on the main thread, so the C callback uses `MainActor.assumeIsolated`.
- `register` returns `false` when Drawer has the combination already. It doesn't when another app has it (tested on macOS 27, also with the exclusive option): both get the key. `registerShortcuts` collects the refused ones into `Preferences.unavailableShortcuts`, and the Settings window shows a warning for them.
- `unregisterAll()` runs before every re-registration. It leaves what `listen(to:)` registered, which the ⌘Space guide stops itself.

A tool that's off gets no hot keys, and neither do Text actions while they're off (`Preferences.isEnabled(_ command:)`). Status menu items show the shortcut as their key equivalent, built from `Shortcut.key` and `menuModifiers`, but only when registration succeeded.

## Dock and ⌘Tab (`DockPresence`)

Drawer is menu-bar only, except while an editor, the Settings window, the Snippets window or the welcome window is open:

- `DockPresence.track(window)` switches to `.regular`, which gives a Dock icon, a place in ⌘Tab and the visible menu bar. It watches that window's `willCloseNotification`.
- `NSApp.comeForward()` then puts Drawer in front. It's `activate(ignoringOtherApps: true)`: the plain `activate()` only asks, and macOS refuses unless the person clicked on Drawer. Return in Drawer's panel isn't a click, so Settings opened behind the app in front (the system log said "Denying the request"). `scripts/check-front.sh` checks this in a real app bundle; started from a terminal, macOS lets either one through.
- When the last tracked window closes, it waits 150 ms (so the window finishes closing), then switches back to `.accessory`.
- Pins, toasts, overlays and Clipmark's popup are deliberately not tracked.

Callers: `EditorWindowController.present()`, `SettingsWindowController.show(_:)`, `TypemarkController.showSnippets(_:)` and `WelcomeWindowController.show()`. With a window open, `applicationShouldHandleReopen` returns `true`, so clicking the Dock icon brings it forward; with none it opens the panel.

## Checking changes

- `--debug-launcher-checks [--cases panel-cases.json]`: what the panel offers and finds, the shared cases, the arrows and the keys.
- `--debug-launcher [--query rec] [--tool cropmark] [--recording running|paused] [--used] [--snippets] [--clips] [--allow] [--preview] [--real]`: the panel with every tool on, over a few apps every Mac has and made-up files (`--used`: some were used before; `--snippets`, `--clips`: samples of those too, `--clips` hidden from captures unless `--show-in-captures`; `--allow`: macOS hasn't asked about folders; `--preview`: the first file's; `--real`: this Mac's apps and files).
- `--debug-file-search rea`: how many files the panel finds, where and how fast. Prints no names. Choosing only prints `CHOSE …`. It takes the keyboard while it's open.
- `--debug-space-guide spotlight|free|tried|on [--other Raycast]`: the ⌘Space guide in one of its states (`--other`: that launcher is running). Listens for nothing and changes nothing.
- `--debug-menu`: the menu as text.
- `--debug-welcome-checks`: who gets the welcome window, its steps, the permissions it asks for.
- `--debug-welcome welcome|import|tools|permissions|ready [--missing-permissions]`: a step of it, over samples. `welcome --sync waiting|found|on|syncing` shows what follows "Sync with my other devices". It saves no step.

To try by hand, with the real app:

- [ ] ⌃⇧D over TextEdit: Clipboard History then pastes into TextEdit, Text Actions reads its selection, a Tilemark layout moves its window. Esc gives TextEdit the keys back.
- [ ] A capture or a recording started from the panel doesn't show it.
- [ ] Return held down in the panel types nothing into the app behind.
- [ ] In an app bundle that was never allowed: a file in Documents isn't found; **Find files in…** has macOS ask about each folder, and then it is, without reopening Drawer. Settings › General says which were refused.
- [ ] A file opened with Return comes to the front in its app.
- [ ] With snippets and clips on in Settings, over TextEdit: `;reply` and Return in the panel shows the form, and its text lands in TextEdit; nothing expands in the search box. A clip's Return pastes it. A formatted clip keeps its formatting.
- [ ] With clips on, someone watching a shared screen doesn't see the panel. With Clipmark's hiding off they do.
- [ ] With clips off, **Search clips for "…"** opens the history with that search, and a clip chosen there lands in the app behind.
- [ ] `saf` and Return, typed fast right after ⌃⇧D, opens Safari. ⌘↩ shows it in Finder. A sum's Return copies it, and the app behind has the keys again.
- [ ] The ⌘Space guide, with Spotlight on ⌘Space: turning it off in System Settings ticks step 1 within a second, ⌘Space ticks step 2, and after step 3 it opens the panel. Back to ⌃⇧D brings that back. With Raycast on ⌘Space, both open, as the guide says.
- [ ] Opening Drawer from Finder while it runs shows the panel, and what's chosen works on the app used before. With Settings open it brings Settings forward instead.
- [ ] In a macOS account that never had Drawer, the welcome window opens. Copying something and typing `;date` do nothing until it's done or closed, then both work. Turn On… for Screen Recording comes back to that page after Quit & Reopen, with Allowed. After Done, Open at login is as chosen, and the second start doesn't ask about updates (in a release).
- [ ] Updating from an earlier version doesn't show the welcome window, and Typemark and Tilemark stay as they were.
- [ ] Logging in with Open at login on, a `cropmark://` link and an update don't show the panel.
