# Mac module docs

How each part of the Mac app, Drawer, works, for people changing the code. The [README](../../README.md) covers using the app, and [platforms.md](../platforms.md) what the Mac and Windows apps each have.

All Swift code is one target, `macos/Sources/Drawer`. The shell and shared code are at its top level; Cropmark's files are in `Cropmark/`, Clipmark's in `Clipmark/`, Typemark's in `Typemark/`, Tilemark's in `Tilemark/` and Screenmark's in `Screenmark/`. The "modules" here are groups of files that work together.

| Module | Files | Read it before changing… |
|---|---|---|
| [App shell](app-shell.md) | `App.swift`, `AppDelegate.swift`, `Panel/`, `HotKeys.swift`, `DockPresence.swift` | the menu bar menu, the panel that opens apps and files, works out sums, finds snippets and clips and starts everything, turning tools on and off, single instance, global shortcuts, `cropmark://` links, Dock and ⌘Tab behaviour |
| [Capture](capture.md) | `CaptureController.swift`, `ScreenCapturer.swift`, `CaptureVisibility.swift`, `TextRecognizer.swift` | how screens are grabbed, permissions, what happens after a capture, OCR |
| [Selection overlay](selection-overlay.md) | `SelectionOverlay.swift`, `PixelBuffer.swift` | the frozen-screen selection, window picking, the magnifier |
| [Editor](editor.md) | `EditorWindowController.swift`, `EditorToolbar.swift`, `EditorCanvasView.swift`, `RowSplitter.swift`, `SplitRows.swift`, `RowReread.swift` | the editor window, toolbar, palette, mouse handling, zoom, undo, Split Rows |
| [Annotations](annotations.md) | `Annotations.swift` | annotation types, how they're drawn and exported, adding a tool |
| [Scrolling capture](scrolling-capture.md) | `ScrollingCapture.swift`, `ScrollStitcher.swift`, `FullPageCapture.swift` | long screenshots, the stitching algorithm, and full page capture (Cropmark scrolls) |
| [Clipmark](clipmark.md) | `Clipmark/*.swift` | the clipboard history: watching, the encrypted store, search, the popup, pasting, collections, paste in order, text actions |
| [Typemark](typemark.md) | `Typemark/*.swift` | snippets: watching the keyboard, matching, variables, expanding, the Snippets window |
| [Tilemark](tilemark.md) | `Tilemark/*.swift` | window layouts: where windows go, moving them, next display, restore |
| [Screenmark](screenmark.md) | `Screenmark/*.swift` | screen recording: the recorder, the bar, rings and camera, the editor, exporting, GIFs |
| [Settings and shortcuts](settings-and-shortcuts.md) | `Preferences.swift`, `SettingsWindow.swift` | stored settings, the Settings window, recording shortcuts |
| [Export and Import](transfer.md) | `Transfer/*.swift` | moving settings, snippets and clips to another device, the `.drawer` file |
| [Sync](sync.md) | `Sync/*.swift`, `windows/drawer/src/sync/*.rs`, `sync_ui.rs` | the same snippets and settings on every device through Google Drive |
| [Shared UI](shared-ui.md) | `Brand.swift`, `FloatingPanel.swift`, `Toast.swift`, `PinWindow.swift`, `ImageExport.swift`, `Permission.swift` | the look, pop-up messages, macOS permissions, pinned screenshots, PNG and clipboard output |
| [Logi Options+ plugin](logi-plugin.md) | `integrations/CropmarkPlugin/` | the C# plugin that adds Cropmark actions to Logi Options+ |
| [Updates](updates.md) | `Updater.swift`, `scripts/make-keys.sh`, `scripts/make-appcast.sh`; on Windows `updates.rs`, `install.rs`, `installer/drawer.iss` | how both apps update themselves, the keys releases are signed with |
| [Tooling](tooling.md) | `scripts/`, `DebugHarness.swift` | building, releasing, the icon, checking changes without key presses |

## The path of one capture

```
⌃⇧2 / menu / cropmark://area / Logi button
        │
        ▼
AppDelegate.run(.area) ──► CaptureController.start(.area)
                                   │  permission check
                                   ▼
                          ScreenCapturer.captureDisplays   (every display, frozen)
                                   │
                                   ▼
                          SelectionOverlayController       (drag, or click a window)
                                   │  Result: cropped image + display + rect
                                   ▼
                          CaptureController.deliver        (Settings → After capturing)
                                   │
              ┌──────────────┬─────┴───────┬──────────────┐
              ▼              ▼             ▼              ▼
     EditorWindowController  clipboard   save to folder   PinWindowController
```
