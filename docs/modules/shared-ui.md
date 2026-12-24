# Shared UI

**Files:** `Brand.swift`, `FloatingPanel.swift`, `Toast.swift`, `PinWindow.swift`, `ImageExport.swift`, `Permission.swift` (the macOS permissions: whether Drawer has them, opening System Settings, and the Accessibility dialog that Clipmark's paste, Typemark and full page capture use)

The visual language, plus the small pieces several modules use: pop-up messages, pinned screenshots, and image output.

## Look (`Brand.swift`)

The rule: **one accent, macOS glass for panels, crop marks wherever something is being framed.**

| Piece | Use |
|---|---|
| `Brand.accentColor` (`NSColor`), `Brand.accent` (SwiftUI) | The single accent, from Settings → Appearance (magenta by default): the selected tool, Done and Copy, toast icons, selection outlines, ruler lines, crop marks around a capture area. Keep it to the one primary or selected thing in each place. Main-actor only, because it reads `Preferences`. |
| `Brand.magenta` (`#E0218A`) | Cropmark's brand color: the default accent and one of the annotation colors. Annotations are content, so they never use the accent. |
| `Brand.palette`, `paletteNames` | The eight annotation colors in the editor palette |
| `Brand.menuBarImage()` | The menu bar icon: a small chest of two drawers. A template image, so macOS tints it. |
| `CropMarks.path` / `.draw` | Printer's crop marks: short lines just outside each corner, continuing the edges. `draw` adds a dark halo so they read on any background. Used by the overlay, the crop tool and the scrolling border. |
| `HUDLabel.draw` | A dark capsule with white tabular-digit text. For views that redraw on every mouse move, where SwiftUI would be too slow. |
| `View.glass(in:)` | Liquid Glass (`glassEffect`) on macOS 26 and later; a translucent material with a hairline before that |
| `View.glassButtonStyle(prominent:)` | `.glass` / `.glassProminent` buttons on macOS 26 and later; bordered buttons before that |
| `FlatButtonStyle(prominent:filled:)`, `ButtonLabel` | Buttons of the editor's toolbar and Clipmark's popup. They look the same whether or not Drawer is the active app; system buttons turn gray in the popup, which never activates it. `prominent` is the accent one. |
| `Keycap` | A keyboard key label for hints |

The app icon is drawn by `macos/scripts/make-icon.swift`, not in this file (see [Tooling](tooling.md)).

## Toasts (`Toast.show`)

`Toast.show(title, detail:, symbol:, duration:)`:
- A glass capsule near the top of the screen under the mouse.
- Shown in a non-activating, click-through `NSPanel` at `.statusBar` level, on all Spaces.
- Fades in over 0.15 s, stays for `duration` (default 1.8 s), then fades out.
- A new toast replaces the current one.

Wording: name what happened, with the object, for example "Copied screenshot", "Saved to Desktop" or "No text found". Captures leave toasts out, as every window of Drawer's that isn't marked in `CaptureVisibility` (see [Capture](capture.md)).

## Panels over other apps (`FloatingPanel`)

Typemark's search and form, Text actions and Drawer's panel (Clipmark's history has its own window code). A non-activating `ClipmarkPanel`: it takes the keys while the app in front stays in front.

- It opens a little above the middle of the screen the pointer is on, with the focus in its first text field.
- `keys` gets each key first and says whether it used it, except while an input method is writing. `events: [.keyDown, .keyUp]` sends keys being let go too.
- Captures show it, unless `sharing` is `.none`.
- `onLeave` runs when it loses the keys, such as for a click elsewhere. `close()` doesn't call it.

## Pins (`PinWindowController`)

A screenshot floating above other windows.

- **The window:** a borderless `PinWindow` at `.floating` level, on all Spaces, keeping its aspect ratio. It shows the image as layer contents with rounded corners.
- **Size:** opens at the size the capture had on screen, shrunk to 80% of the screen if needed.

Interaction (`PinView`):

| Input | Result |
|---|---|
| Drag | Moves the pin (`window.performDrag`) |
| Scroll | Resizes, keeping the top-left corner in place; from 60 pt to 4 × the natural size |
| Double-click, Esc, hover ✕ button | Closes |
| Right-click | Copy, Opacity (100/75/50/25%), Actual Size, Close |

`CaptureController` keeps the pins alive and closes them all from the menu. Pins don't put Drawer in the Dock.

## Output (`ImageExport`)

- **`pngData(image, scale:)`** sets the bitmap's size in points, so a Retina capture is tagged 144 dpi and pastes at its on-screen size.
- **`copyToClipboard(image, scale:)`** writes PNG and TIFF; some apps only read TIFF from the clipboard. **`copyToClipboard(text:)`** handles plain strings.
- **`save(image, scale:, in:)`** writes "Screenshot yyyy-MM-dd at HH.mm.ss.png", adding " 2", " 3"… if the name is taken.
- **`temporaryFile`** writes a PNG to the temp folder for dragging into other apps.

`SendableImage` is the `@unchecked Sendable` wrapper used to pass a `CGImage` to background tasks and actors. `CGImage` is immutable, so this is safe.
