# Annotations

**File:** `Annotations.swift`

The annotation model and the one renderer that draws it, both on screen and in exported images. Keeping a single renderer is what guarantees that the copied image matches what the editor shows.

## Model

- **`Tool`:** the 12 editor tools, each with a `title`, a one-letter `key` and an SF Symbol `symbol`. The palette and the canvas's key handling both read these, so a tool's name, shortcut and icon are defined only here.
- **`StrokeSize`:** small, medium, large, extra large. Each gives a `lineWidth` (2, 3, 5, 8 pt), a `fontSize` (14, 20, 28, 40 pt), and a `dot` size for the palette preview.
- **`Annotation`:** a `Shape` plus `color`, `lineWidth` and `fontSize`.
  - Shapes: arrow, line, box, oval, highlight, pen, text, step, blur.
  - **All geometry is in image pixels, with a top-left origin.**
  - Sizes are stored already multiplied by the capture's pixel scale (the canvas does `StrokeSize × pixelScale`), so an annotation looks the same on Retina and non-Retina captures.

Per-shape behaviour:
- `isTiny`: rejects accidental clicks
- `bounds`: the selection outline
- `contains(_:tolerance:)`: hit testing; lines and pen use distance to the segments
- `offsetBy`: moving
- `actionName`: the undo menu title

## Renderer (`AnnotationRenderer`)

`draw(_ annotations)` expects the current `NSGraphicsContext` to be **flipped, with 1 unit = 1 image pixel**. It draws the base image, then each annotation in order.

| Shape | How it's drawn |
|---|---|
| Arrow | The shaft stops inside the head so its round cap doesn't poke through the tip. The head is 4.5 × the line width (at least 12 px). |
| Box, oval, line, pen | Stroked paths with round caps and joins |
| Highlight | Fills with the color at 45% using **multiply**, so dark text stays dark |
| Text | `NSString.draw(at:)` at the annotation's top-left, semibold |
| Step | A filled circle of radius `fontSize × 0.8` with a white number. **Numbers are counted at draw time**, so deleting step 2 renumbers the rest. |
| Blur | Clips to the rect and draws a pixelated copy of the **whole** image (`CIPixellate`, blocks of `max(8, min(width, 2400)/120)` px, made once and cached). Pixelation rather than a soft blur, so hidden text stays unreadable. |

Annotations are drawn in order, so a blur added after an arrow covers it.

`export(_ annotations, region:)` makes a bitmap the size of `region` (the crop), in the image's own color space when possible. It flips and translates the context so `region.origin` lands at (0, 0), then calls the same `draw`.

## Adding a tool

1. `Tool`: add a case with `title`, `key` and `symbol`. Pick a key no other tool uses.
2. `Annotation.Shape`: add a case if the tool creates something new. Then handle it in `actionName`, `isTiny`, `bounds`, `contains` and `offsetBy`. The compiler's exhaustive switches will point at each one.
3. `AnnotationRenderer.draw(_:stepNumber:)`: draw it.
4. `EditorCanvasView`: create it in `annotation(from:to:)` for drag tools, or in `mouseDown` for click tools. Pick a cursor in `resetCursorRects` if needed.
5. `ToolPalette.groups` (in `EditorWindowController.swift`): put the tool in a group.
6. Check it with `--debug-render` after adding a sample to `DebugHarness.renderSample`.

## Checking changes

`--debug-render base.png --out out.png` draws one of each annotation type onto `base.png`. Open `out.png` to check the orientation and placement. It also prints the ruler's `span` result for a point in the image.
