# Capture

**Files:** `CaptureController.swift`, `ScreenCapturer.swift`, `TextRecognizer.swift`

Takes a capture from start to finish: checks permission, freezes every screen, hands area modes to the [selection overlay](selection-overlay.md), and passes the result on.

## `CaptureController`

One instance, owned by `AppDelegate`. It also keeps strong references to open editors, pins, the overlay and any scrolling session.

### `start(_ mode, delay:, countdown:)`

- Does nothing if a capture, overlay or scrolling session is already active.
- Checks permission (see below).
- Waits for `delay`, shows a "Capturing in N…" toast each second of `countdown`, then runs the mode.

| Mode | What happens after the screens are grabbed |
|---|---|
| `.fullScreen` | The display under the mouse → `deliver` |
| `.area` | Overlay → `deliver` |
| `.text` | Overlay → `copyText(in:)` (OCR) |
| `.scrolling` | Overlay → `startScrolling` (see [Scrolling capture](scrolling-capture.md)) |
| `.lastArea` | Crops `lastArea` from the matching display → `deliver`. If there's no last area, or its display is gone, it falls back to `.area`. |

**`lastArea`** is remembered in the overlay's completion for every mode that uses the overlay. It's a display ID plus a rect in points (top-left origin within that display). It's converted to pixels with `image.width / CGDisplayBounds(id).width`.

### `deliver(_ image, scale:)`

Plays the shutter sound (if enabled), then follows `Preferences.afterCapture`:
- `editor` → `openEditor`
- `copy`
- `save` or `copyAndSave` → `ImageExport.save` into the save folder
- `pin` → `pin`

Each non-editor choice confirms with a toast. Copy Text and the editor's own buttons don't go through `deliver`.

### `copyText(in:)` (static)

Runs `TextRecognizer`. If any barcodes or QR codes were found, it copies those. Otherwise it copies the text, or shows "No text found". The editor's Copy Text button calls it with the canvas's `plainImage` (the cropped screenshot without annotations).

### Permission

Screen Recording permission is checked with `CGPreflightScreenCaptureAccess`.
- **The first time ever** (UserDefaults key `askedForScreenRecording`), it calls `CGRequestScreenCaptureAccess`, which shows macOS's own prompt and adds Cropmark to the list in System Settings.
- **After that**, it shows an alert that can open the Screen Recording pane.

macOS usually only applies a newly granted permission after the app restarts. The permission is tied to the app's code signature, so see the signing notes in [Tooling](tooling.md).

## `ScreenCapturer`

`captureDisplays(scales:)`:
- Uses ScreenCaptureKit: `SCShareableContent` plus `SCScreenshotManager.captureImage`, one display at a time.
- Captures at `display.width × backingScale`, without the cursor.
- **Excludes Cropmark's own app** from the filter, so open editors, pins and toasts never appear in captures.
- Returns `DisplayShot`s (display ID plus `CGImage`).

`NSScreen.displayID` and `NSScreen.underMouse` are small helpers used throughout.

`RegionCapturer` captures the same rectangle again and again (it's used by scrolling capture). It's made once with `make(displayID:rect:scale:)`, then `capture()` is called repeatedly. It's `@unchecked Sendable` so its filter and configuration can be reused from async code.

## `TextRecognizer`

- Runs on a detached task, using Vision's `VNRecognizeTextRequest` (accurate, language correction, automatic language) and `VNDetectBarcodesRequest` in one pass.
- Vision returns text pieces in no fixed order. `arrangeInReadingOrder` groups pieces whose vertical centres are within half a line height into lines, sorts lines top to bottom and pieces left to right, and joins pieces on one line with two spaces.

## Checking changes

- `--debug-ocr image.png` prints the recognised text and codes.
- `--debug-capture area|fullscreen|text` runs the real flow (see [Tooling](tooling.md)).
