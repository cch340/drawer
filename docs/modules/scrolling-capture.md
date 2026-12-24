# Scrolling capture

**Files:** `ScrollingCapture.swift` (session and UI), `ScrollStitcher.swift` (matching and stitching), `FullPageCapture.swift` (full page capture: Cropmark scrolls). Uses `RegionCapturer` from `ScreenCapturer.swift`.

The user picks an area, then scrolls the page themselves. Cropmark grabs that area about ten times a second, works out how far the content moved since the last kept frame, and appends only the new rows. The result is one tall image.

## Session (`ScrollingCaptureSession`)

Created by `CaptureController.startScrolling(displayID:rect:scale:)` with the overlay's selection.

`start()`:

1. **`showChrome()`**
   - A click-through border window (`CaptureAreaView`: crop marks and a dashed edge in the accent color, drawn 28 pt outside the area). `ignoresMouseEvents` is on, so scrolling reaches the app underneath.
   - A `KeyablePanel` holding the SwiftUI `ScrollPanel` (status, Cancel, Done). It's placed below the area, or above it if there's no room, or inside at the bottom. Return is Done and Esc is Cancel.
   - The selection arrives in display-local top-left points. The window frames need global bottom-left coordinates: `x = screen.frame.minX + rect.minX`, `y = screen.frame.maxY − rect.maxY`.
2. **`run()`**
   - Makes a `RegionCapturer` for the rect, using ScreenCaptureKit's `sourceRect` with Drawer's own windows left out, but for those in `CaptureVisibility`.
   - Then loops: capture → `stitcher.add(frame)` → update `ScrollStatus` → sleep 100 ms.

`finish(keep:)` stops the loop and closes the windows. When keeping, it composes the image and passes it to `onFinish`, which ends in `CaptureController.deliver`, so *After capturing* applies here too. The `.full` outcome finishes automatically.

## Stitching (`ScrollStitcher`, an actor)

**Fingerprints.**
- Each frame is squeezed to 64 columns of 8-bit gray, keeping every row (`rowFingerprints`). Core Graphics' high-quality interpolation averages each row's pixels into those 64 values.
- Comparing fingerprints is far cheaper than comparing pixels, and it isn't thrown off by small anti-aliasing differences.

**Finding the shift** (`bestShift(previous:next:height:)`).
- After scrolling down by `s` rows, row `i` of the new frame should look like row `i + s` of the previous one.
- For every `s` from 0 to `h − minOverlap` (`minOverlap = max(h/5, 12)`), it averages the absolute difference over up to about 240 sampled overlapping rows.
- The smallest average wins, if it's **≤ 4 out of 255**. Otherwise the result is `nil` (lost track).

**`add(_:)` outcomes:**

| Outcome | Meaning |
|---|---|
| `.started` | The first frame is kept whole |
| `.unchanged` | Best shift is 0: nothing moved (or a blinking cursor) |
| `.added(s)` | The bottom `s` rows are copied into their own image (`copyRows`, which redraws them so the strip doesn't keep the whole frame in memory) and appended |
| `.lostTrack` | No convincing match: scrolled too far in 100 ms, or scrolled up. The panel asks the user to scroll back a little and go slower. Matching continues against the last kept frame. |
| `.full` | `maxHeight` (30,000 px) reached |

`compose()` stacks the strips top to bottom into one image. Core Graphics counts y from the bottom, so each strip is drawn at `height − top − strip.height`.

## Performance

`bestShift` takes about 1 s per frame in a **debug** build and about 20 ms in **release**, for Retina-sized frames. Measure in release (`swift build -c release`). `macos/scripts/build.sh` builds release by default.

## Known limits

- Down only. Scrolling up gives `.lostTrack` until the user scrolls past the last kept frame again.
- Fixed footers end up repeated. Large blank areas, or lists of identical rows, can match the wrong shift. The smallest of several equally good shifts wins.
- In a scrolling capture the user scrolls by hand. Full page capture (below) scrolls for them.

## Full page capture (`FullPageCapture`)

The same session with `auto: true` (`CaptureController.startScrolling(…, auto: true)`, mode `.fullPage`, ⌃⇧6, `cropmark://fullpage`). A port of the Windows app's `scrolling/auto.rs`, with the same steps and limits:

1. **Which way is down.** It scrolls a little and compares the looks before and after with `bestShift` both ways (`direction(from:to:)`). If the content moved the wrong way, every later scroll is turned around; if nothing moved, it tries the other way (the page may already be at the bottom). So natural scrolling, or an app that inverts the wheel, doesn't matter.
2. **To the top.** Scrolls up three areas at a time until a step changes nothing (at most 60 steps).
3. **Down a step at a time.** After each scroll it looks every 60 ms and stitches every look while the page moves, because browsers animate the scroll; three still looks in a row end the step. `nextAmount` sizes the next step to move about half the area. A `.lostTrack` step is scrolled back and halved. Two steps in a row that move nothing end it (the second waits 700 ms, for pages that load more at the bottom), as does `.full`.
4. The session then finishes as if Done was pressed. Done stops early and keeps what's stitched; Cancel or Esc throws it away.

`ScreenPage` is the real page: `RegionCapturer` for the looks, and `CGEvent` scroll-wheel events in pixel units, posted at the area's centre after moving the pointer there (scroll events go to the window under the pointer). The pointer goes back where it was when the session ends. Posting events needs **Accessibility** permission: when it's missing, `FullPageCapture.ensurePermission()` shows the dialog that Clipmark's paste also uses (`Permission.askForAccessibility`). `CaptureController.start` checks it before showing the overlay.

Limits: it sees the page as shown, so a header that stays at the top can repeat in the picture; the pointer must be left alone while it runs.

## Checking changes

`--debug-stitch tall.png --frame-height 700 --steps 40,120,90,250,15,300,0,180` cuts frames at those scroll steps, stitches them, and prints each outcome, then **"identical to the original"** if the result matches pixel for pixel. Add `--out result.png` to look at it. Use a release build to check speed.

`--debug-fullpage tall.png` runs full page capture on `SimulatedPage`: the image seen through a 600-row window (`--frame-height`), scrolled `--per-point` rows per point and animated a third of the way per look (`--instant` jumps). `--start Y` starts part way down, `--inverted` turns the wheel around, `--lazy N` holds back the last N rows until the bottom is reached. It prints **"identical to the original"** when the stitched image matches the whole page.
