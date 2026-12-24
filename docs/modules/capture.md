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
| `.fullPage` | Checks Accessibility permission first (`FullPageCapture.ensurePermission`), then overlay → `startScrolling(…, auto: true)`: Cropmark scrolls (see [Scrolling capture](scrolling-capture.md#full-page-capture-fullpagecapture)) |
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
- Whenever it's missing, it calls `CGRequestScreenCaptureAccess`. The first time ever (UserDefaults key `askedForScreenRecording`) macOS shows its own prompt and that's all.
- **After that**, the call shows nothing but records this build's signature in the list in System Settings, and Drawer shows an alert that can open the Screen Recording pane. (Calling it only the first time broke the move from Cropmark: the old grant was for another signature, the flag was already set, so the new build never got into the list and switching the old entry on didn't help. `tccutil reset ScreenCapture local.cropmark` clears a stale entry.)

macOS usually only applies a newly granted permission after the app restarts. The permission is tied to the app's code signature, so see the signing notes in [Tooling](tooling.md).

## `ScreenCapturer`

`captureDisplays(scales:)`:
- Uses ScreenCaptureKit: `SCShareableContent` plus `SCScreenshotManager.captureImage`, one display at a time.
- Captures at `display.width × backingScale`, without the cursor.
- **Leaves out Drawer's own windows** (the filter excludes the app), so open editors, pins and toasts never appear in captures, except those marked with `CaptureVisibility.show`: Settings, the Snippets window, the clipboard history (when its setting lets captures see it) and the panels over other apps. Sheets and popovers go with their window. A new window of Drawer's is left out until it's marked. The marked ones can also be clicked in the overlay (`onScreenWindowRects`). Scrolling capture and recordings follow the same list.
- Returns `DisplayShot`s (display ID plus `CGImage`).

`NSScreen.displayID` and `NSScreen.underMouse` are small helpers used throughout.

`RegionCapturer` captures the same rectangle again and again (it's used by scrolling capture). It's made once with `make(displayID:rect:scale:)`, then `capture()` is called repeatedly. It's `@unchecked Sendable` so its filter and configuration can be reused from async code.

## `TextRecognizer`

- Runs on a detached task, using Vision's `VNRecognizeTextRequest` (accurate, language correction, automatic language) and `VNDetectBarcodesRequest` in one pass.
- Vision returns text pieces in no fixed order. `arrangeInReadingOrder` groups pieces whose vertical centres are within half a line height into lines, sorts lines top to bottom and pieces left to right, and joins pieces on one line with two spaces.
- `digitsInNumbers` puts back digits read as letters, word by word. In a hex word starting `0x`, letters that can't be in one become the digit they look like: O is 0, l and I are 1, g and q are 9, s is 5, z is 2. In a word of only digits, O and number punctuation with at least one digit, O becomes 0 ("2O26" → "2026"). Other words stay as read. The same rule as the Windows app.
- **Lines read upside down.** Vision sometimes takes whole columns of a table, mostly small text, for upside down: "2026/12/21" comes back as "Z1/Z1/920Z". Such a line's `topLeft` is to the right of its `topRight`. `upright` then reads the picture again at 1.5, 2 and 3 times its size (0.75 when that's over 40 megapixels) and keeps the reading with the fewest such lines. No one size is safe: enlarging can bring it on too. Split Rows uses it as well.

## Checking changes

- `--debug-ocr image.png` prints the recognised text and codes.
- `--debug-zeros` checks `digitsInNumbers` against the Windows app's test cases.
- `--debug-capture area|fullscreen|text` runs the real flow (see [Tooling](tooling.md)).
