# App shell

**Files:** `App.swift`, `AppDelegate.swift`, `HotKeys.swift`, `DockPresence.swift`

Starts the app, owns the menu bar icon and its menu, registers the global shortcuts, answers `cropmark://` links, and decides when Cropmark shows in the Dock.

## Start-up

`CropmarkMain.main()` (`App.swift`) first asks `DebugHarness.runIfRequested()`. If a `--debug-*` flag is present, the harness takes over and the normal app never starts (see [Tooling](tooling.md)). Otherwise it creates `AppDelegate` with activation policy `.accessory`. `Info.plist` also sets `LSUIElement`, so there's no Dock icon at launch.

`AppDelegate.applicationDidFinishLaunching`:

1. Installs `MainMenu.make()` as `NSApp.mainMenu`.
   - The menu is invisible while the app is menu-bar only, but its key equivalents still route ⌘C, ⌘S, ⌘Z, zoom and the rest to editor windows.
   - It becomes the visible menu bar while the app is `.regular` (see below).
2. Creates the status item with `Brand.menuBarImage()` and the menu from `makeMenu()`.
3. Registers shortcuts from `Preferences.shared.shortcuts`, then subscribes to:
   - `$shortcuts`: re-registers when the user changes one.
   - `$isRecordingShortcut`: unregisters everything while the Settings window is listening for keys, so the combination being recorded isn't swallowed by the old shortcut.

## Commands

The five capture actions are `CommandID` cases (defined in `Preferences.swift`). Every way of starting one ends in `AppDelegate.run(_:fromMenu:)` → `CaptureController.start(_:delay:countdown:)`.

| Trigger | Where |
|---|---|
| Global shortcut | `registerShortcuts` → `HotKeyCenter.register` |
| Status menu item | `runCommand(_:)`. Uses a 0.2 s delay so the closing menu isn't captured. |
| Delayed Capture submenu | `runDelayed(_:)` → `start(mode, delay: 0.2, countdown: 3 or 10)` |
| `cropmark://…` link | `application(_:open:)` |
| Logi Options+ plugin | opens a `cropmark://` link (see [Logi plugin](logi-plugin.md)) |

**Links.** The host is lowercased and hyphens are removed, then matched against `CommandID.rawValue.lowercased()`. So `cropmark://lastarea` and `cropmark://last-area` both work. `settings` opens Settings. Anything else shows an "Unknown Cropmark link" toast. The scheme is declared under `CFBundleURLTypes` in `macos/Resources/Info.plist`. macOS learns about it when the app is first opened, or via `lsregister -f macos/build/Cropmark.app`.

**Adding a command:**
1. Add a `CommandID` case with a `title` and `defaultShortcut`.
2. Handle it in `AppDelegate.run`.

The menu, shortcut recording and link support then come for free. Add a matching Logi action if wanted.

## Global shortcuts (`HotKeyCenter`)

- It uses Carbon's `RegisterEventHotKey`, which needs no Accessibility permission (unlike event taps).
- One `InstallEventHandler` callback receives every hot key press and looks up the handler by ID. The IDs carry the signature `'SCRN'`.
- Carbon delivers presses on the main thread, so the C callback uses `MainActor.assumeIsolated`.
- `register` returns `false` when another app already owns the combination. `registerShortcuts` collects those into `Preferences.unavailableShortcuts`, and the Settings window shows a warning for them.
- `unregisterAll()` runs before every re-registration.

Status menu items show the shortcut as their key equivalent, built from `Shortcut.key` and `menuModifiers`, but only when registration succeeded.

## Dock and ⌘Tab (`DockPresence`)

Cropmark is menu-bar only, except while an editor or the Settings window is open:

- `DockPresence.track(window)` switches to `.regular`, which gives a Dock icon, a place in ⌘Tab and the visible menu bar. It watches that window's `willCloseNotification`.
- When the last tracked window closes, it waits 150 ms (so the window finishes closing), then switches back to `.accessory`.
- Pins, toasts and overlays are deliberately not tracked.

Callers: `EditorWindowController.present()` and `SettingsWindowController.show(_:)`. `applicationShouldHandleReopen` returns `true`, so clicking the Dock icon brings open windows forward.
