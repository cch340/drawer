# Editor

**Files:** `EditorWindowController.swift`, `EditorToolbar.swift`, `EditorCanvasView.swift`, and for Split Rows `RowSplitter.swift`, `SplitRows.swift` (drawing rules are in [Annotations](annotations.md))

The window that opens after a capture: actions in the toolbar, the screenshot in a scroll view, and a floating glass palette of tools at the bottom.

## Pieces

```
EditorWindowController  (NSWindowController)
├─ EditorToolbar        Undo · Redo | Copy · Save · Drag · Pin · Copy Text · Split Rows    [−][100% ▾][+]
├─ NSScrollView
│   └─ EditorCanvasView (documentView: the image, annotations, mouse and keys)
└─ PaletteHostingView   (SwiftUI ToolPalette: tools, colors, custom color, size)
        ▲
        └─ EditorModel  (tool, color, size: shared by palette and canvas)
```

**`EditorModel`** is an `ObservableObject`.
- The palette writes `model.tool`, `color` and `size`.
- `bindModel()` forwards changes to the canvas with Combine sinks.
- Shortcut keys on the canvas (A, R, [, ] and so on) go the other way, through `onToolChangedByKey` and `onSizeChangedByKey`.
- `tool` starts as `Preferences.defaultTool` (Settings › Cropmark › Default tool; Box unless changed).
- `size` is remembered in UserDefaults (`annotationSize`).
- The custom color goes through `NSColorPanel`, with the model as its target.

**The toolbar** (`EditorToolbar`) is a SwiftUI bar at the top of the window's content, right under the title, in the same order as on Windows. The content runs under the title bar (`.fullSizeContentView`), and `HeaderView` draws one background behind the title and the bar; dragging it moves the window. (A titlebar accessory can't do this: macOS made it only as high as the title bar.) It isn't an `NSToolbar`, which hides buttons in an overflow menu when the window is narrow.
- The buttons use `FlatButtonStyle` (see [Shared UI](shared-ui.md)). Copy is the one accent button; "Copied" shows for a moment in a space already wide enough for it.
- `EditorBarModel` holds what changes. Undo and Redo follow the `UndoManager`'s notifications, and are off in Split Rows. (Don't observe `NSUndoManagerCheckpoint` there: reading `canRedo` posts it.)
- Zoom is a three-segment control: the middle segment pops up a menu of presets.
- Drag is a `DragSourceView` over the label. It renders the final image, writes it to a temporary PNG, and starts a drag of that file URL. It refuses to move the window (`mouseDownCanMoveWindow`), which views in the title bar otherwise do.

**The minimum width.** Every button always shows in full.
- `neededWidth` is the wider of the bar's and the palette's fitting sizes (the palette plus 14 pt margins); about 785 pt. It's measured from the views, because labels change.
- `updateMinWidth()` sets `window.minSize` and widens a window that's narrower, because `minSize` alone only applies at the next resize. It runs when the window opens and when the width of the bar's buttons changes (`onGeometryChange`).

**Clip mode.** Clipmark's Edit on an image opens the editor with a `ClipEdit` (the clip's ID and what puts the picture back; see [Clipmark](clipmark.md#editing-a-clip)).
- The title reads "Cropmark — editing a clip, W × H px". Update Clip is the accent button, Copy is an ordinary one, and Split Rows is gone.
- Update Clip renders the image, hands it over and closes. If the clip can't take it (it was deleted meanwhile), a toast says so and the editor stays open with the markup.
- *Close the editor after copying* doesn't apply, and closing with changes asks "Close without updating the clip?".
- Editing a clip that's already open brings its window forward (`CaptureController.openEditor`).

**The palette:**
- Tool groups: select · draw · text and steps · blur, crop and ruler.
- Hovering shows a label above the palette straight away.
- The label strip at the top of `PaletteHostingView` passes clicks through to the canvas.
- `reservedBottom` on the canvas keeps the image clear of the palette.

## Canvas state and undo

Everything the user can undo lives in:

```swift
struct State { var annotations: [Annotation]; var crop: CGRect? }
```

- **Every change goes through `commit(_:actionName:select:)`.** It stores the previous state as an undo action (which makes redo work too), bumps `changeCount`, and refits if the crop changed. To add a new kind of change, build the next `State` and call `commit`. Don't mutate `state` directly.
- **During a drag-move,** `state` is updated live without committing. `mouseUp` restores the original and commits the moved version once.
- The window supplies its own `UndoManager` through `windowWillReturnUndoManager`.

`EditorWindowController` compares `canvas.changeCount` with `cleanChangeCount` (set on copy and save) to decide whether closing should ask first (`windowShouldClose`).

## Geometry and zoom

Annotations are stored in **image pixels with a top-left origin**. The canvas is flipped and converts between view and image coordinates:

```
zoom       = view points per image pixel
imageRect  = where the visible region (crop, or whole image) sits in the view
imagePoint(v) = region.origin + (v − imageRect.origin) / zoom    (clamped to the region)
viewPoint(p)  = imageRect.origin + (p − region.origin) × zoom
```

- **`ZoomMode` is `.fit` or `.percent(p)`.** 100% means the size it was on screen, so `zoom = p/100 / pixelScale`.
- **`fit(to:)`:** in `.fit`, it shrinks the image to fit, and very tall images fit the width and scroll. It then sizes the canvas to at least the visible area, and reports the percentage through `onZoomChanged`.
- **`setZoom(percent:anchor:)`** keeps the image point under the anchor (the pointer, or the view's center) in place by scrolling afterwards.
- **Triggers:** View menu items (⌘+, ⌘−, ⌘0, ⌘9), the toolbar control, a trackpad pinch (`magnify`), and ⌘ + scroll.
- **Cropping** resets the zoom to fit.
- The screenshot is drawn with smooth interpolation when shrunk, and **none** (sharp pixels) once one image pixel covers more than one screen pixel.

## Mouse and keys

`mouseDown` / `mouseDragged` / `mouseUp` switch on `tool`:

| Tool | Behaviour |
|---|---|
| Select | Pick the topmost annotation within 6 screen points (`annotationIndex(at:)`), then drag to move. Double-click text to edit it. |
| Arrow, line, box, oval, highlight, blur | A `draft` annotation follows the drag; it's committed on mouse-up unless it's tiny. Shift constrains it (`constrained`): 45° lines, squares. |
| Pen | Adds a point whenever the pointer moves at least 1 screen point |
| Text | Opens an inline `NSTextField` (see below). Clicking existing text edits it. |
| Step | Adds a numbered circle on click |
| Crop | `draftCrop` with crop marks. Mouse-up commits a crop of 8 px or more and switches to Select. |
| Ruler | Hover shows the distances to the nearest edges (`PixelBuffer.span`). Drag measures a box. Labels are in points on Retina, otherwise pixels. Nothing is stored. |

Keys (`keyDown`):
- single letters pick tools (see `Tool.key`)
- `[` and `]` change the size
- Delete removes the selected item
- arrow keys nudge it (Shift for 10 px)
- Esc deselects, or closes the window

Changing color or size with an item selected restyles that item, as one undoable change.

**Text editing:**
- `beginText` places an `NSTextField` at the point, scaled to the zoom. An annotation being edited is hidden from drawing (`editingIndex`) until it's committed.
- `commitText()` runs on Return, on clicking elsewhere, on a tool change, on zooming, and before any export. An emptied text annotation is deleted. Resizing the window doesn't commit (`fit(to:)` calls `super.setFrameSize`, which skips the canvas's override), so an open text field can drift from its spot until it's committed.
- Esc while typing discards the text.

## Output

- **`renderFinalImage()`** commits pending text, then calls `renderer.export(annotations, region:)`. The result is at full resolution, cut to the crop.
- **Copy** writes PNG and TIFF data (`ImageExport.copyToClipboard`), then either flashes "Copied" or, with *Close the editor after copying* on, shows a toast and closes.
- **Save…** opens an `NSSavePanel` that starts in `Preferences.saveFolder`.
- **Pin** hands the rendered image to `CaptureController.pin` and closes the editor.

## Split Rows

The Split Rows toolbar button cuts the finished screenshot of a table into one image per row and hands them to Clipmark: as a collection, or as ordinary clips in its history when Settings › Cropmark › Split Rows › *Keep rows together as a collection* is off (`Preferences.rowsIntoCollection`). It's a port of the Windows editor's `split.rs` and `editor/split_ui.rs`, with the same numbers.

**Finding the rows** (`RowSplitter`, on the luminance of the plain image, `PixelBuffer.luma()`). In order of trust:
1. Gridlines: a run of 1–3 pixel rows that stands out (by 12 or more) from the rows 2–3 above and below across 60% of the width. A thicker band is a filled row, not a line.
2. Banding: the background (each row's most common luminance) changing by 6 or more and staying changed for 8 rows.
3. Gaps: blank strips of 3+ rows between rows with ink.

Each method's cuts are tidied (no row thinner than 8 px, none at the edges), and the first one that finds 2 or more cuts wins. Vertical gridlines (the same test, transposed) are the table's columns.

**In the editor:**
- `startSplit()` needs Clipmark: `SplitRowsBridge.collections()` returns nil when it's off, and a toast says so. It renders the final image (annotations drawn; the row pictures are cut from it) and takes the plain image (rows and text are read from it). It makes a `SplitModel`, gives it to the canvas (`canvas.split`), zooms to fit, and swaps the tool palette for `SplitBar`.
- While `canvas.split` is set, the canvas draws the cuts (accent lines with a grip right of the image), a number pill for each row, and a shade over the first row when it's repeated ("Header") or left out. Dragging a line moves it, clicking between lines adds one, right-clicking a line or dragging it off the image removes it. Return sends, Esc cancels. Undo is off (`windowWillReturnUndoManager` returns nil), since the rows are cut from the image as it was.
- `SplitBar` (SwiftUI, in a `PaletteHostingView`): the row count, the first row (`SplitHeader`: keep as a row, repeat on each row, leave out), Into (a new collection or an existing one, for the next page of a table), the name (default "Rows, 20 Dec 14:05"), Cancel and Send. With collections off (`SplitModel.toCollection`, read when the bar opens) there's no Into or name. Its controls are small and unlabelled so it fits the narrowest window.
- `sendSplit()` makes a `SplitJob` and runs it off the main thread: the rows (without a left-out or repeated header) are grouped into bands of at most 600 px (`SplitJob.bandHeight`; a taller row is a band of its own), and `TextRecognizer.words(in:)` reads each band of the plain image, in parallel (`DispatchQueue.concurrentPerform`). Each word goes to the row its middle is in, and `RowSplitter.rowText` joins a row's words into columns (by the vertical gridlines, else by gaps wider than 2% of the width, at least 16 px) separated by tabs. The `RowBatch` goes to `SplitRowsBridge.deliver`, which `AppDelegate` points at Clipmark (see [Clipmark](clipmark.md)); a toast says where the rows went.

**OCR for rows.** `TextRecognizer.words` reads in English and in Simplified Chinese and keeps the Chinese reading only when more than 20% of it is ideographs, as on Windows. On macOS 27 Vision can read a short Latin word as Cyrillic look-alikes ("Acme" as "Асте") whatever language is asked for, so `latinLookalikes` maps a word whose Cyrillic letters all have Latin twins back to Latin. Language correction is off, because it "corrects" hashes and IDs toward words (Copy Text keeps it). Bands matter: Vision reads a big image at a reduced size, so one pass over an 80-row table of hashes misread a quarter of them (59–71 of 80 in `--debug-split-checks`), while bands read all 80, in about 3 s in a release build. The first read after a new build can take a minute while Vision prepares its models.

## Checking changes

- `--debug-editor image.png --scale 1 [--zoom 200] --quit-after 5`, then grab the window by the ID at the end of its `WINDOW` line: `screencapture -x -o -l<ID> out.png`.
- `--debug-split-checks`: Split Rows' logic (the Windows tests, ported), the real OCR on a drawn table, on small print and on single rows 18 to 39 px high, and the rules for reading a collection again (`RowReread`). In a virtual machine, such as GitHub's Macs, the small print check doesn't count dots: Vision reads `...` as `..` there.
- `--debug-split-rows [image.png] [--out folder]`: the cuts, columns and each row's text for any screenshot, without UI.
- `--debug-split [image.png] [--into]`: the editor open in Split Rows over a sample Clipmark (the sample table when no image is given); `--into` adds to the sample collection and leaves out the first row. Sent rows are printed as `SENT ROW …`.
- Tool-by-tool mouse behaviour needs a person to try it.
