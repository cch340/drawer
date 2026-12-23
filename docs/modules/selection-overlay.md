# Selection overlay

**Files:** `SelectionOverlay.swift`, `PixelBuffer.swift`

The full-screen layer the user drags on. It shows each display's **frozen** capture (taken just before), so menus and hover states stay exactly as they were when the shortcut was pressed.

## Structure

`SelectionOverlayController(captures:windowRects:hint:wholeScreen:onFinish:)` builds one `OverlayWindow` per display. With `wholeScreen` (Screenmark), Return takes the display the keyboard is on, and the hint says so. Each window holds three layers:

1. **Backdrop:** an `NSView` whose layer `contents` is the frozen `CGImage`. Core Animation draws it, so it's cheap to keep on screen.
2. **`SelectionView`:** dimming, the selection or window highlight, size labels and the magnifier. All mouse and key handling happens here.
3. **`OverlayHint`:** the glass hint bar along the bottom. It's a SwiftUI view in a `PassthroughHostingView`, whose `hitTest` returns `nil` so clicks reach the selection view. It hides while dragging (`onDraggingChanged`).

`OverlayWindow`:
- borderless, at `.screenSaver` level, on all Spaces
- overrides `canBecomeKey`, so Esc and C reach it

`show()` makes the window under the mouse key, and seeds every view's pointer position so the magnifier appears without waiting for the mouse to move.

`finish(_:)` closes every overlay window and calls `onFinish` exactly once, with a `Result` (cropped image, scale, display ID, rect in points) or `nil` if cancelled.

## Coordinates

`SelectionView` is **flipped** (top-left origin), so a view rect maps straight onto `CGImage` rows:

```
pixelScale = image.width / bounds.width          // 2 on Retina
pixelRect  = rect × pixelScale, made .integral   // passed to image.cropping(to:)
```

Window rects arrive in global top-left coordinates from `CGWindowListCopyWindowInfo`. The controller moves them into each display's space with `CGDisplayBounds(displayID)`, clips them, and drops any smaller than 20 pt. The list is front to back, so `first { $0.contains(p) }` finds the topmost window under the pointer.

## Interaction

| Input | Result |
|---|---|
| Drag (3 pt or more) | Selects that area |
| Click without dragging | Selects the window that was under the pointer at mouse-down (`clickedWindow`) |
| Hover | Dims everything except the window under the pointer and outlines it in the accent color |
| C | Copies the hex color of the pixel under the pointer (`onColorPicked`) and closes |
| Esc, right-click | Cancels |

A window capture crops the frozen screen, so anything overlapping that window is included, and its shadow is not.

## Drawing and performance

- `draw(_:)` fills the dimming with an even-odd hole for the selection or hovered window. It draws the hairline edge and `CropMarks` corners, a `HUDLabel` with the pixel size, then the magnifier.
- The magnifier shows a 15 × 15 pixel grid, each pixel 8 pt wide, clipped to a circle, with the center pixel outlined. A capsule below it shows a color dot, the hex code and the position in points.
- While only the pointer moves, `mouseMoved` invalidates only the old and new `loupeDirtyRect`. It redraws the full view only when the hovered window changes. Keep it that way: a full redraw of a 5K overlay on every mouse move is noticeably slower.

## `PixelBuffer`

A one-time copy of an image's pixels as sRGB RGBA, row 0 at the top. It provides:
- `color(x:y:)`: an `RGB` value with `.hex`.
- `span(x:y:tolerance:)`: how far the same color (within ±12 per channel) continues left, right, up and down. The editor's ruler uses this.

It's built lazily (`lazy var pixels`), because a 5K screen is about 60 MB.

## Checking changes

- `--debug-overlay image.png` shows the overlay over a given image.
- `--debug-capture area` shows it over the real screens.

Both print the mouse position, so you can capture the area around the pointer.
