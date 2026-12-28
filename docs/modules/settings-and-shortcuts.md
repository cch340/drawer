# Settings and shortcuts

**Files:** `Preferences.swift`, `SettingsWindow.swift`

Stored settings, the shortcut model, and Drawer's Settings window (one for every tool). Clipmark's own settings are in [Clipmark](clipmark.md), Typemark's in [Typemark](typemark.md), Tilemark's in [Tilemark](tilemark.md), Screenmark's in [Screenmark](screenmark.md).

## `Preferences` (stored settings)

`Preferences.shared` is an `ObservableObject` on the main actor. Each `@Published` property writes itself to `UserDefaults.standard` in `didSet`.

| Property | UserDefaults key | Default |
|---|---|---|
| `afterCapture` | `afterCapture` | `.editor` |
| `playSound` | `playSound` | `true` |
| `closeEditorAfterCopy` | `closeEditorAfterCopy` | `false` |
| `defaultTool` | `defaultTool` (the tool's name, `Tool.storedName`) | `.box` (one of `Tool.starting`: all but Crop and Ruler) |
| `rowsIntoCollection` | `rowsIntoCollection` | `true` (off, Split Rows sends rows to the clipboard history) |
| `saveFolderPath` | `saveFolder` | Desktop |
| `shortcuts` | `shortcuts` (JSON `[String: Shortcut]`), plus `shortcutCommands` (the commands that existed when it was saved) | `CommandID.defaultShortcut` (⌃⇧D for Drawer's panel, ⌃⇧1…6, ⌃⌥V for the clipboard history, ⌃⌥A for Text actions, none for single text actions and Typemark's two, Rectangle's for Tilemark's, ⌃⇧7…9 for Screenmark's) |
| `cropmarkEnabled`, `clipmarkEnabled`, `screenmarkEnabled` | the same | `true` (which `DrawerTool`s are on; `isEnabled(_:)`) |
| `typemarkEnabled` | the same | `false`: it watches the keyboard, and macOS has text replacement of its own |
| `tilemarkEnabled` | the same | `false`: macOS tiles windows too, and another window manager may have the same shortcuts |
| `tilemarkCycles` | `tilemark.cycles` | `true` (a half pressed again changes size) |
| `appearance` | `appearance` | `.system` (`AppearanceChoice`: system, light, dark) |
| `accent` | `accent` | `.magenta` (`AccentChoice`: the macOS accent color, magenta and nine others, the same choices as Drawer on Windows) |
| `recentFeatures` | the same | none (what was started from Drawer's panel last; not exported) |
| `launchAtLogin` | none (computed) | `SMAppService.mainApp` status |

Two values are runtime-only and never stored:
- `isRecordingShortcut`
- `unavailableShortcuts`

Other modules keep their own keys:
- `askedForScreenRecording` ([Capture](capture.md))
- `annotationSize` ([Editor](editor.md))

The app's defaults domain is its bundle ID, `local.cropmark` (kept when the app became Drawer, so settings carried over). Debug-harness runs use the domain `Drawer` instead.

**A command with no entry in `shortcuts` has no shortcut.** If stored data exists, missing entries mean the user removed them. The defaults apply only when nothing has been stored yet, or to a command added since the save (one missing from `shortcutCommands`; a save from before that key existed knew the first five; Clipmark's ⌃⌥V arrives this way for people coming from Cropmark), and then only if no other command already has that combination.

**Appearance.** `AppDelegate` sets `NSApp.appearance` from `appearance` at launch and whenever it changes, so every window follows at once. `accent` is read through `Brand.accentColor` (see [Shared UI](shared-ui.md)); SwiftUI views that observe `Preferences` redraw, and the editor repaints its Copy button and canvas when it changes.

> `@Published` emits *before* the value changes. Subscribers (like `AppDelegate`) must use the emitted value rather than reading `Preferences.shared` inside the sink.

## `Shortcut`

Stores only `keyCode` (a physical key) and `carbonModifiers` (`cmdKey | shiftKey | …`), which is exactly what `RegisterEventHotKey` takes.

- **`key`** (the menu key equivalent) and **`display`** (such as "⇧⌘4") are computed from the current keyboard layout by `KeyboardLayout.character(for:)`. It uses `UCKeyTranslate` with no modifiers and falls back to the ASCII-capable layout. **Don't use `NSEvent.charactersIgnoringModifiers`**: it still applies Shift, so ⌘⇧4 would read as "⌘⇧$".
- `key` for an arrow, Return, Tab, Space or Delete is the character menus use for it; F-keys have none.
- F-keys, Space, Return, Tab, Delete and the arrows have fixed names (`specialKeyNames`).
- **`init?(event:)`** rejects combinations without ⌃, ⌥ or ⌘ (except F-keys), so a shortcut can't steal ordinary typing.
- **`clashingSystemScreenshotShortcut`** reports when the shortcut is one of macOS's own screenshot shortcuts *and* that one is still switched on. It reads `com.apple.symbolichotkeys` → `AppleSymbolicHotKeys` IDs 28, 29, 30, 31 and 184. An ID that's missing there counts as on. macOS gets those keys before any app does.

## Settings window

`SettingsWindowController.shared`:
- An `NSTabViewController` with `.toolbar` tab style and the window's `.preference` toolbar style, which gives the standard macOS settings look.
- Each tab is a SwiftUI `Form` (`.grouped`) in an `NSHostingController` with `sizingOptions = .preferredContentSize`, so the window resizes per tab.
- `formWidth` is wide enough for every tab in the toolbar. Any that don't fit go in a » menu, and while any menu is open macOS holds back global shortcuts, a capture's too. After adding a tab, `--debug-settings 0` should print `TABS 10 of 10 fit`.
- A tab with a lot in it (Clipmark, Tilemark, Shortcuts) has a fixed height and scrolls: left to its own size it would be taller than some screens.
- The host's `title` becomes the window title.
- `show(_ tab)` also calls `DockPresence.track`.

| Tab | Contents |
|---|---|
| 0 General | Permissions (`PermissionsSection`: Allowed, or Turn On…, for each `Permission`; read again when Drawer or a window comes to the front); open at login (with a note when macOS needs approval); a switch per tool (`DrawerTool.title` and `summary`); Drawer's panel: whether it finds files (`Preferences.panelFiles`), the folders macOS has to allow (`FileAccess`), whether it finds snippets and clips (`panelSnippets`, `panelClips`: off at first, and grayed out while Typemark or Clipmark is off), where it searches the web (`Preferences.webSearch`), and Forget (`PanelUse`); Export… and Import… ([Export and Import](transfer.md)) |
| 1 Appearance | Light, dark or the macOS setting (radio group); accent color (a row of `AccentSwatch` buttons) |
| 2 Cropmark | After capturing (radio group), close the editor after copying, default tool, Split Rows (keep rows together as a collection), save folder (`NSOpenPanel`), shutter sound |
| 3 Clipmark | `ClipmarkSettingsView`: keep clipboard history (`!paused`), hide from screenshots, fuzzy search, text actions, clips to keep, Clear History… (asks first), ignored apps (a `TextEditor`, one per line); an orange note when the history couldn't open |
| 4 Typemark | `TypemarkSettingsView`: expand snippets (`!paused`), the status (with Turn On… when the permission is missing), Edit Snippets…, when to expand, excluded apps |
| 5 Tilemark | `TilemarkSettingsView`: change a half's size when pressed again, and a `ShortcutRecorder` per layout (nineteen, so the tab scrolls) |
| 6 Screenmark | `ScreenmarkSettingsView`: what to record, what to show whoever watches, frames per second, countdown, save folder (the bar changes the same settings) |
| 7 Shortcuts | A `ShortcutRecorder` for Drawer's panel, with **Use ⌘Space…** under it (`SpaceGuideRow`, see [App shell](app-shell.md)), and per command of the other tools, grouped by tool, with a section for single text actions, warnings, a button to System Settings' Keyboard pane, restore defaults |
| 8 About | Icon, name, version from `Info.plist` |

`SettingsWindowController.Tab` has the same order. `SettingsWindowController.clipmark` is set by `AppDelegate` so the Clipmark tab can clear and count the history, and `SettingsWindowController.typemark` for the Typemark tab (set it before the window is first shown).

The accent tint is applied only to toggles and radio buttons; buttons stay neutral.

## Recording a shortcut

`ShortcutRecording.shared` makes sure **only one row records at a time**. Starting a second row stops the first.

While recording:
- `Preferences.isRecordingShortcut` is `true`, so `AppDelegate` unregisters all global shortcuts.
- A local `keyDown` monitor swallows every key.

| Key | Result |
|---|---|
| Esc | Keep the old shortcut |
| Delete / Forward Delete | Remove the shortcut |
| A valid combination | Set it, and remove the same combination from any other command (`Preferences.give`) |
| No ⌃, ⌥ or ⌘ | Beep, keep listening |

Each row shows an orange note when its shortcut won't reach Drawer: `clashingSystemScreenshotShortcut`, ⌘Space while macOS uses it (`SpaceGuide.holder`), or the command is in `unavailableShortcuts`. macOS doesn't say when another app has the combination, so that last one hardly ever shows.

## Checking changes

- `--debug-keys` prints the display name, menu key and macOS clash result for a few sample shortcuts.
- `--debug-settings 0-9` opens a tab (General, Appearance, Cropmark, Clipmark, Typemark, Tilemark, Screenmark, Shortcuts, Sync, About); `--sync on` shows Sync in one of its states (`sync.md`); `--missing-permissions` shows General as if nothing was allowed; `--transfer export|import|windows|password` opens that sheet on General; `--theme dark --accent teal` work with it and every other window flag. Test data can go in the debug-only domain: `defaults write Drawer shortcuts -data <hex>`.
