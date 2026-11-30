# Settings and shortcuts

**Files:** `Preferences.swift`, `SettingsWindow.swift`

Stored settings, the shortcut model, and the Settings window.

## `Preferences` (stored settings)

`Preferences.shared` is an `ObservableObject` on the main actor. Each `@Published` property writes itself to `UserDefaults.standard` in `didSet`.

| Property | UserDefaults key | Default |
|---|---|---|
| `afterCapture` | `afterCapture` | `.editor` |
| `playSound` | `playSound` | `true` |
| `closeEditorAfterCopy` | `closeEditorAfterCopy` | `false` |
| `saveFolderPath` | `saveFolder` | Desktop |
| `shortcuts` | `shortcuts` (JSON `[String: Shortcut]`) | `CommandID.defaultShortcut` (⌃⇧1…5) |
| `launchAtLogin` | none (computed) | `SMAppService.mainApp` status |

Two values are runtime-only and never stored:
- `isRecordingShortcut`
- `unavailableShortcuts`

Other modules keep their own keys:
- `askedForScreenRecording` ([Capture](capture.md))
- `annotationSize` ([Editor](editor.md))

The app's defaults domain is its bundle ID, `local.cropmark`. Debug-harness runs use the domain `Cropmark` instead.

**A command with no entry in `shortcuts` has no shortcut.** If stored data exists, missing entries mean the user removed them. The defaults apply only when nothing has been stored yet.

> `@Published` emits *before* the value changes. Subscribers (like `AppDelegate`) must use the emitted value rather than reading `Preferences.shared` inside the sink.

## `Shortcut`

Stores only `keyCode` (a physical key) and `carbonModifiers` (`cmdKey | shiftKey | …`), which is exactly what `RegisterEventHotKey` takes.

- **`key`** (the menu key equivalent) and **`display`** (such as "⇧⌘4") are computed from the current keyboard layout by `KeyboardLayout.character(for:)`. It uses `UCKeyTranslate` with no modifiers and falls back to the ASCII-capable layout. **Don't use `NSEvent.charactersIgnoringModifiers`**: it still applies Shift, so ⌘⇧4 would read as "⌘⇧$".
- F-keys, Space, Return, Tab, Delete and the arrows have fixed names (`specialKeyNames`).
- **`init?(event:)`** rejects combinations without ⌃, ⌥ or ⌘ (except F-keys), so a shortcut can't steal ordinary typing.
- **`clashingSystemScreenshotShortcut`** reports when the shortcut is one of macOS's own screenshot shortcuts *and* that one is still switched on. It reads `com.apple.symbolichotkeys` → `AppleSymbolicHotKeys` IDs 28, 29, 30, 31 and 184. An ID that's missing there counts as on. macOS gets those keys before any app does.

## Settings window

`SettingsWindowController.shared`:
- An `NSTabViewController` with `.toolbar` tab style and the window's `.preference` toolbar style, which gives the standard macOS settings look.
- Each tab is a SwiftUI `Form` (`.grouped`) in an `NSHostingController` with `sizingOptions = .preferredContentSize`, so the window resizes per tab.
- The host's `title` becomes the window title.
- `show(_ tab)` also calls `DockPresence.track`.

| Tab | Contents |
|---|---|
| General | Open at login (with a note when macOS needs approval), shutter sound |
| Capture | After capturing (radio group), close the editor after copying, save folder (`NSOpenPanel`) |
| Shortcuts | A `ShortcutRecorder` per command, warnings, a button to System Settings' Keyboard pane, restore defaults |
| About | Icon, name, version from `Info.plist` |

Magenta tint is applied only to toggles and radio buttons; buttons stay neutral.

## Recording a shortcut

`ShortcutRecording.shared` makes sure **only one row records at a time**. Starting a second row stops the first.

While recording:
- `Preferences.isRecordingShortcut` is `true`, so `AppDelegate` unregisters all global shortcuts.
- A local `keyDown` monitor swallows every key.

| Key | Result |
|---|---|
| Esc | Keep the old shortcut |
| Delete / Forward Delete | Remove the shortcut |
| A valid combination | Set it, and remove the same combination from any other command |
| No ⌃, ⌥ or ⌘ | Beep, keep listening |

Each row shows an orange note when its shortcut won't reach Cropmark: either `clashingSystemScreenshotShortcut`, or the command is in `unavailableShortcuts` because another app owns the combination.

## Checking changes

- `--debug-keys` prints the display name, menu key and macOS clash result for a few sample shortcuts.
- `--debug-settings 0|1|2|3` opens a tab. Test data can go in the debug-only domain: `defaults write Cropmark shortcuts -data <hex>`.
