# Backlog

Tools and features to consider for Drawer. Nothing here is started or promised; the order is a suggestion.

## Window management (Mac only)

Tilemark ([modules/tilemark.md](modules/tilemark.md)) does the layouts. Left out of its first version:

- **Dragging a window to a screen edge.** macOS does this itself, and the two would compete.
- **Saved layouts** for several apps at once.

## Text actions (Mac and Windows)

Select text in any app, press a shortcut and pick an action: change case, remove line breaks, tidy JSON, convert a timestamp, add up numbers, strip tracking from links. Start with about ten fixed actions; the person's own later. Can reuse Clipmark's copy and paste and Typemark's search panel.

## File shelf (Mac and Windows)

Drag files, images or text to a small panel at the screen edge, switch apps, then drag them out again. Cropmark's captures could land there too.

## Screenmark (Mac)

Screen recording is a tool of its own, [Screenmark](../windows/tools/screenmark/README.md), on Windows. The Mac version is still to do (see [platforms.md](platforms.md)): ScreenCaptureKit for picture and sound, AVAssetWriter for the file, macOS 14 and up.

Left out of both: links to share, accounts, captions and live streaming.
