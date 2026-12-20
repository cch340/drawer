# Cropmark module docs

How each part of Cropmark works, for people changing the code. The [README](../../README.md) covers using the app.

All Swift code is one target, `macos/Sources/Cropmark`. The "modules" here are groups of files that work together.

| Module | Files | Read it before changing… |
|---|---|---|
| [App shell](app-shell.md) | `App.swift`, `AppDelegate.swift`, `HotKeys.swift`, `DockPresence.swift` | the menu bar menu, global shortcuts, `cropmark://` links, Dock and ⌘Tab behaviour |
| [Capture](capture.md) | `CaptureController.swift`, `ScreenCapturer.swift`, `TextRecognizer.swift` | how screens are grabbed, permissions, what happens after a capture, OCR |
| [Selection overlay](selection-overlay.md) | `SelectionOverlay.swift`, `PixelBuffer.swift` | the frozen-screen selection, window picking, the magnifier |
| [Editor](editor.md) | `EditorWindowController.swift`, `EditorCanvasView.swift` | the editor window, toolbar, palette, mouse handling, zoom, undo |
| [Annotations](annotations.md) | `Annotations.swift` | annotation types, how they're drawn and exported, adding a tool |
| [Scrolling capture](scrolling-capture.md) | `ScrollingCapture.swift`, `ScrollStitcher.swift`, `FullPageCapture.swift` | long screenshots, the stitching algorithm, and full page capture (Cropmark scrolls) |
| [Settings and shortcuts](settings-and-shortcuts.md) | `Preferences.swift`, `SettingsWindow.swift` | stored settings, the Settings window, recording shortcuts |
| [Shared UI](shared-ui.md) | `Brand.swift`, `Toast.swift`, `PinWindow.swift`, `ImageExport.swift` | the look, pop-up messages, pinned screenshots, PNG and clipboard output |
| [Logi Options+ plugin](logi-plugin.md) | `integrations/CropmarkPlugin/` | the C# plugin that adds Cropmark actions to Logi Options+ |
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
