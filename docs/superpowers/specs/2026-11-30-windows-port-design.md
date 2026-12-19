# Cropmark for Windows: design

Date: 2026-11-30
Status: reviewed, waiting for the owner's approval

## Intent

Cropmark is a macOS menu bar app (Swift, AppKit) for capturing the screen, then marking up, measuring and reading the capture. The owner wants the same tool on their Windows 11 PC, for their own daily use. It won't be distributed to anyone else.

They chose Rust for the whole app, UI included. The reason is that Rust is the language many apps are moving to; they want a Rust app, not a Rust shell around a web page.

Success means the owner uses it on this PC instead of the Snipping Tool, and it behaves like the Mac app: press a shortcut, select, mark up, copy. It should feel as quick as the Mac app.

## Goals

The Mac app's whole feature set, with Windows counterparts where the Mac version is Mac-specific. The Mac source (`Sources/Cropmark/`) and its module docs (`docs/modules/`) are the reference for behaviour. Where this document says "as on the Mac", copy the Mac behaviour, numbers included.

1. **Tray app.** It runs in the notification area (system tray) with no window at start-up. It's a single instance.
2. **Five capture commands**, as on the Mac: Capture Area, Capture Full Screen, Copy Text from Area, Scrolling Capture, Capture Last Area. There are also four delayed captures (Area in 3 / 10 Seconds, Full Screen in 3 / 10 Seconds) with a "Capturing in N…" countdown toast.
3. **Triggers:**
   - global shortcuts
   - the tray menu
   - `cropmark://<command>` links (`area`, `fullscreen`, `text`, `scrolling`, `lastarea`, `settings`; the host is case-insensitive and hyphens are ignored, as on the Mac)
4. **Frozen-screen selection overlay** on every monitor, with:
   - drag to select
   - click a window to capture it
   - the hover highlight of the window under the pointer
   - the size label and crop marks
   - the 15 × 15 magnifier with hex color and position
   - C to copy the color
   - Esc or right-click to cancel
   - the hint bar along the bottom
5. **After capturing** setting: open the editor, copy, save, copy and save, or pin.
6. **Editor:**
   - **Tools:** all 12 (select, arrow, line, box, oval, pen, highlight, text, numbered step, blur, crop, ruler) with the same single-letter keys.
   - **Style:** 8 colors plus a custom color, and 4 sizes. Changing color or size restyles the selected item.
   - **Editing:** move, delete, and nudge with the arrow keys. Shift constrains lines to 45° and boxes to squares.
   - **Undo and redo.**
   - **Zoom:** fit, presets, Ctrl + / − / 0 / 9, and Ctrl+scroll. A pinch on a touchpad arrives as Ctrl+scroll.
   - **Actions:** Copy Text (OCR of the plain capture), Pin, Drag out as a PNG file, Save…, Copy.
   - **Closing:** when closed with unsaved, uncopied changes, it asks first.
7. **Annotations look the same on screen as in the copied or saved image.** The same renderer draws both, as on the Mac.
8. **Copy Text:**
   - Text comes from Windows' built-in OCR, in **English and Simplified Chinese** (the owner uses both), arranged in reading order the way the Mac's `arrangeInReadingOrder` does it.
   - QR codes are read too.
   - If any codes are found, they're copied instead of the text. Otherwise the text is copied, or the toast says "No text found".
9. **Scrolling capture:**
   - The user scrolls the page by hand.
   - A border marks the area and lets clicks and scrolling through. A panel shows status, Cancel and Done.
   - Frames are taken about every 100 ms. The stitching algorithm is the Mac's (see below).
10. **Pins:** a borderless always-on-top image window.
    - Drag to move.
    - Scroll to resize, keeping the top-left corner in place, from 60 px up to 4 × the natural size.
    - Double-click, Esc or the hover ✕ closes it.
    - Right-click shows Copy, Opacity 100/75/50/25%, Actual Size and Close.
    - The tray menu has Close All Pins.
11. **Toasts:** a small message near the top of the monitor under the pointer. It fades in over 0.15 s, stays 1.8 s, then fades out, and doesn't take focus or clicks. A new toast replaces the current one. The wording is as on the Mac ("Copied screenshot", "Saved to Screenshots", "No text found").
12. **Settings window:**
    - **General:** open at login, shutter sound.
    - **Capture:** after capturing, close the editor after copying, save folder.
    - **Shortcuts:** a recorder per command, warnings, restore defaults.
    - **About:** icon, name, version.
13. **Cropmark's own windows never appear in captures**: toasts, pins, the scrolling border and panel, the editor, the overlay.
14. **Chinese works wherever text does.** Text annotations, the Settings window and text fields show Chinese characters, and Chinese can be typed on the canvas with Microsoft Pinyin.

## Non-goals

- **An installer, MSIX package, code signing or auto-update.** This is for one PC.
- **Windows 10, ARM64 and other people's machines.** Nothing should deliberately break them, but only Windows 11 x64 on this PC is tested.
- **The Logi Options+ plugin on Windows.** Logi Options+ isn't installed on this PC. If it's installed later, the plugin needs one change: open the link with the shell instead of `/usr/bin/open`. That's a follow-up, not part of this work.
- **Barcode types other than QR.** The Mac reads them through Vision, but the README advertises "text or QR code". The builder may add them if the QR library covers them for free (see Left to the builder).
- **Any change to the Mac app.** The Swift code, scripts and Mac docs stay as they are, apart from short pointers to the Windows version in `README.md` and `CLAUDE.md`.
- **Shared code between the two apps.** They share behaviour and design, not code.
- **Use over Parsec, screen sharing or recording.** The owner uses Cropmark sitting at this PC. Cropmark's windows are hidden from every capture, other apps included (see "Two kinds of window"), so over Parsec or in a Teams or Zoom share they wouldn't be seen. The selection overlay would block the mouse without showing. If that use comes up later, the fix is a different way of hiding them: hide pins and toasts only at the moment of capture, and drop the exclusion from the overlay. That's a follow-up.

## Anti-goals

Any of these would make it a failure even if every feature works:

- **Feeling slow.** The overlay should appear within about 200 ms of the shortcut, and drawing in the editor should keep up with the mouse on a 4K capture. The Mac app's speed is the bar.
- **Capturing its own windows.** A toast or pin showing up in a screenshot is a bug.
- **Silently not responding.** A shortcut that can't be registered, or that Windows intercepts first, must be flagged in Settings, as the Mac app does.
- **Looking like a web page or a toolkit demo.** It should look intentional: Segoe UI, Windows 11 icons, the magenta accent used sparingly, and the crop-mark motif.
- **Admin rights, system-wide changes or network access.** Everything it writes goes under the current user: `HKCU` and `%APPDATA%`.

## Constraints

- Windows 11 Pro x64 (build 26300), with monitors at any scaling (DPI), possibly mixed.
- Rust stable, MSVC toolchain (Rust's standard on Windows).
  - Visual Studio Community 2026 with the C++ tools (MSVC 14.50) and the Windows SDK 10.0.26100 are already installed on `D:`.
  - Only Rust is missing. `rustup` installs it per user, with no admin prompt.
- This PC has one monitor (2560×1440 at 125%). Multi-monitor and mixed scaling can't be tried on real hardware here. They're covered by unit tests of the coordinate conversions, and 4K speed by test images.
- The app runs without admin rights.
- The repo is `github.com/cch340/cropmark` (renamed `drawer` on 2026-12-17; the Mac code later moved to `macos/`). The Windows app lives in a `windows/` folder next to the Mac code.
- The plan may not build anything (code, scaffolding, installs) before this document is approved.

## Approaches considered

| Approach | Trade-off | Outcome |
|---|---|---|
| C# + WPF (.NET 10) | Native controls, builds today with the installed SDK, quickest to full parity. Not Rust. | Offered first; the owner preferred Rust |
| C# + WinUI 3 | Newest Windows look. Fragile tooling without Visual Studio; awkward full-screen overlays. Not Rust. | Dropped |
| Rust core + web UI (Tauri) | Rich UI is quick to build. About half the code (most of what you see) would be TypeScript, and handing each screenshot to the browser engine delays the overlay. | Offered; not chosen |
| **All Rust: egui UI + Win32/WinRT through the `windows` crate** | One language, one small exe, the snappiest overlay. More work on window plumbing. | **Chosen by the owner** |

## Design

### Stack

| Need | Choice |
|---|---|
| Windows APIs (Win32 and WinRT) | `windows` crate (Microsoft's official bindings) |
| Windows and the event loop | `winit` |
| UI | `egui`, drawn with `egui-wgpu`, with input from `egui-winit`. Not `eframe`: see "Two kinds of window" below. |
| Annotation drawing and the layered windows | `tiny-skia`, with text from `ab_glyph` outlines |
| Tray icon and native menus | `tray-icon` + `muda` |
| Global shortcuts | Win32 `RegisterHotKey`, directly or through `global-hotkey` |
| PNG | `png` or `image` |
| QR codes | `rqrr` (or `rxing`, see Left to the builder) |
| Save dialog, folder picker | `rfd` (native dialogs) |
| Settings file | `serde` + `serde_json` |

Use the current versions at the time of building. In late November 2026 those were egui 0.37, winit 0.30, windows 0.62, tiny-skia 0.12, tray-icon 0.27, muda 0.22, rfd 0.18 and rqrr 0.11.

### Two kinds of window

Several windows need see-through or rounded edges: toasts, pins, the scrolling border and the countdown. GPU-drawn windows (wgpu, DirectX flip-model swapchains) can't be made per-pixel transparent or layered on Windows without fragile tricks. So the app uses two kinds of window:

1. **egui windows:** opaque and interactive, drawn on the GPU. They are the selection overlay (one per monitor), the editor, Settings and the scrolling panel.
   - The app runs its own `winit` event loop. It keeps a map from each window to that window's egui context and surface.
   - There is no hidden root window. `eframe` assumes a root window that keeps updating; a tray app has none, and a hidden root stops updating on Windows.
   - Windows are created on demand. The overlay may keep its windows alive but hidden between captures if that's what it takes to reach the 200 ms target.
   - A new window is created hidden and shown after its first frame is drawn, so it never flashes empty.
2. **Layered windows:** non-interactive or simple windows drawn in software and shown with `UpdateLayeredWindow`, which gives per-pixel alpha.
   - **Toast and countdown:** click-through (`WS_EX_TRANSPARENT`), never activated.
   - **Scrolling border:** click-through.
   - **Pin:** takes mouse and keyboard input, handled as plain Win32 messages. Opacity is applied when drawing. The right-click menu is a native `muda` context menu, so it isn't clipped by a small pin.

   These windows are drawn with tiny-skia, the same library as the annotations.

Every Cropmark window gets `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`. That leaves it out of every kind of screen capture, ours included, which takes care of goal 13. Toasts, pins, the border and overlays are tool windows (`WS_EX_TOOLWINDOW`, so they stay off the taskbar and out of Alt+Tab). The editor and Settings are normal windows, so they show on the taskbar and in Alt+Tab. That's the Windows counterpart of the Mac app's Dock behaviour, and it needs no extra code.

### Process, tray and triggers

- **Single instance:** a named mutex.
  - A second launch with a `cropmark://` argument hands the link to the running instance through `WM_COPYDATA`, sent to a message-only window with a fixed class name. It calls `AllowSetForegroundWindow` first, so the overlay can take focus. Then it exits.
  - A second launch with no argument tells the running instance to show a "Cropmark is already running" toast.
- **Link registration:** on every start, the app writes `HKCU\Software\Classes\cropmark` (`URL Protocol`, `shell\open\command` = `"<current exe path>" "%1"`). Links keep working after the exe is rebuilt or moved.
- **Start at login:** an `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value named `Cropmark`, pointing at the current exe. The Settings toggle shows whether that value exists.
- **Tray icon:** crop marks around a small print, as in `Brand.menuBarImage`. It's drawn at run time with tiny-skia at the size the tray's DPI needs, in white or black to suit the taskbar theme (`SystemUsesLightTheme`), and redrawn when the theme changes.
- **Tray menu:** left- or right-click opens it.
  - The five commands, each showing its shortcut, as on the Mac: only when registration succeeded.
  - Delayed Capture ▸ (four items)
  - Close All Pins
  - Settings…
  - About Cropmark
  - Quit Cropmark
- **Menu delay:** commands started from the menu wait 0.2 s, so the closing menu isn't captured, as on the Mac.
- **Command routing:** every trigger ends in one `start(command, delay, countdown)`, as on the Mac. It does nothing if a capture, overlay or scrolling session is already active.

### Capture

- **Grabbing the screens:** each monitor is captured with GDI `BitBlt` (with `CAPTUREBLT`) from the screen into a top-down 32-bit buffer, at physical pixels and without the cursor.
  - The process is per-monitor DPI aware (v2), so everything is in physical pixels.
  - Each capture records:
    - the monitor's handle
    - its rect in virtual-screen pixels
    - its scale (DPI / 96), the counterpart of the Mac's backing scale
- **Window list for click-to-capture:** collected at capture time with `EnumWindows` (front to back).
  - Kept: visible, not minimized, not cloaked (`DWMWA_CLOAKED`), not Cropmark's own, at least 20 px wide and high once clipped to the monitor.
  - Each window's rect is `DWMWA_EXTENDED_FRAME_BOUNDS`. That excludes the invisible resize border and the shadow; the Mac app also leaves the shadow out.
- **Last area:** the monitor's device name plus a rect in that monitor's pixels. If the monitor is gone or has a different resolution, it falls back to Capture Area, as on the Mac.
- **Full screen:** captures the monitor under the pointer.
- **Permission:** Windows doesn't ask for screen-recording permission, so that whole step from the Mac app goes away.

### Selection overlay

- **Windows:** one borderless, topmost egui window per monitor, exactly covering it. It shows the frozen capture as a texture: smooth when shrunk, sharp pixels when enlarged, though the overlay is always 1:1.
- **Behaviour** as in `docs/modules/selection-overlay.md`:
  - dimming with a hole for the selection or hovered window
  - a hairline edge plus white crop marks with a dark halo
  - a pixel-size label in a dark capsule
  - the magnifier: 15 × 15 pixels, 8 px each (times the monitor's scale), clipped to a circle, with the center pixel outlined. Below it, a capsule with a color dot, the hex code and the position.
  - Drag of 3 px or more selects an area. A click without a drag picks the window that was under the pointer at mouse-down.
- **Focus:** the overlay under the pointer becomes the foreground window, so Esc and C reach it. The process received the hot key or menu click, so Windows allows it to take the foreground. Links get permission from the forwarding instance (see above).
- **Hint bar:** along the bottom, it shows the keys (drag, click a window, C, Esc). It hides while dragging.
- **Pixels and units:** selections are in the monitor's physical pixels, so cropping needs no conversion. Size and position labels show pixels.

### Editor

**Layout:**
- **Toolbar** across the top: Undo · Zoom [−][100% ▾][+] · Copy Text · Pin · Drag · Save · Copy. Copy is the one magenta (primary) button.
- **The canvas** fills the middle. It scrolls when the image is bigger than the window.
- **A floating tool palette** at the bottom center, in a translucent rounded panel:
  - Tool groups: select · draw · text and steps · blur, crop and ruler.
  - Hovering a tool shows a label above the palette straight away.
  - Then the 8 color swatches, a custom color (egui color picker), and the 4 size dots.
  - The canvas keeps the image clear of the palette (`reservedBottom` on the Mac).

**Icons:**
- The tools and toolbar use the Windows 11 icon font, Segoe Fluent Icons (`C:\Windows\Fonts\SegoeIcons.ttf`).
- Text uses Segoe UI Variable, falling back to Segoe UI, then Microsoft YaHei (`msyh.ttc`) so Chinese shows in text fields and Settings.
- The theme follows Windows' light or dark mode. Magenta marks only the selected tool and the Copy button.

**Model** (port of `Annotations.swift` and `EditorCanvasView.swift`):
- `Tool`: the 12 tools with their keys (v a l r o p h t n b c m).
- `StrokeSize`: line widths 2, 3, 5, 8 and font sizes 14, 20, 28, 40. These are multiplied by the capture monitor's scale, as on the Mac.
- `Annotation`: a shape plus color, line width and font size.
  - Shapes: arrow, line, box, oval, highlight, pen, text, step, blur.
  - Geometry is in **image pixels, top-left origin**.
  - Hit testing, bounds, moving and undo names follow the Mac.
- `State { annotations, crop }`. Every change goes through one `commit` that records undo, so redo works too. During a drag-move the state updates live, and one change is committed on mouse-up, as on the Mac.
- Step numbers are worked out at draw time.

**Colors** (sRGB, the macOS system colors the Mac palette uses):

| Color | Value |
|---|---|
| Red | `#FF3B30` |
| Orange | `#FF9500` |
| Yellow | `#FFCC00` |
| Green | `#34C759` |
| Blue | `#007AFF` |
| Magenta | `#E0218A` |
| Black | `#000000` |
| White | `#FFFFFF` |

The chosen size is remembered in settings.

**Renderer:** one function draws annotations onto an RGBA buffer in image pixels with tiny-skia. The editor shows that buffer and export uses it, so what you see is what you copy. The drawing rules are the Mac's:
- **Arrow:** the shaft stops inside the head; the head is 4.5 × the line width, at least 12 px.
- **Line, box, oval, pen:** round caps and joins.
- **Highlight:** the color at 45% with multiply.
- **Text:** semibold (Segoe UI Semibold), with glyph outlines from `ab_glyph` filled as paths.
  - Characters Segoe UI lacks, Chinese included, fall back to Microsoft YaHei Bold (`msyhbd.ttc`). The choice is made per character.
- **Step:** a filled circle of radius `fontSize × 0.8` with a white number.
- **Blur:** pixelation of the whole image, cached once, in blocks of `max(8, min(width, 2400)/120)` px, clipped to the rect.

Selection outlines, crop marks on a draft crop, and ruler lines are drawn by egui on top. They are never part of the export.

**Speed:**
- While drawing, the editor may cache the committed annotations, re-render only the draft, and upload only the changed part of the texture. Whatever it does must keep the 60 fps target on a 4K capture (see Anti-goals).
- The texture uses linear filtering when shrunk and nearest when enlarged, which is the Mac's "sharp pixels once zoomed in".

**Zoom:**
- 100% means one image pixel per physical screen pixel: the size the capture had on screen.
- Fit shrinks the image to the window. Very tall images fit the width and scroll.
- Zooming keeps the point under the pointer, or the view's center, in place.
- Cropping resets the zoom to fit.

**Mouse and keys:** as in `docs/modules/editor.md`, with Ctrl in place of ⌘.

| Keys | Action |
|---|---|
| Ctrl+C | Copy |
| Ctrl+S | Save… |
| Ctrl+Z | Undo |
| Ctrl+Y or Ctrl+Shift+Z | Redo |
| Ctrl + / − / 0 / 9 | Zoom in, zoom out, actual size, fit |
| Ctrl+W | Close |
| Esc | Deselect, or close |
| Delete or Backspace | Delete the selection |
| Arrow keys | Nudge the selection (Shift for 10 px) |
| [ and ] | Smaller or larger |

**Text editing:** an egui text field sits on the canvas at the annotation's position, scaled to the zoom. It commits on Enter, a click elsewhere, a tool change, zooming, and before any export. Esc discards. An emptied text annotation is deleted.

- **Pinyin and other input methods:**
  - The input method is switched on for a window (`set_ime_allowed(true)`) only while a text field has focus, and its candidate window is placed at the text cursor.
  - At all other times it's off for Cropmark's windows. So the one-letter tool keys, `[` `]`, and C and Esc in the overlay reach Cropmark as plain keys even while Pinyin is the active keyboard.
  - Enter that confirms a Pinyin composition doesn't commit the annotation; only Enter with no composition open does.

**Ruler:** hover shows the distances to the nearest edges, using the Mac's `PixelBuffer.span` rule (same color within ±12 per channel). Dragging measures a box. Labels are in pixels.

**Output:**
- **Copy:** writes PNG (the registered `PNG` format) and `CF_DIBV5` to the clipboard, so it pastes into Paint, Word, Teams, Slack and browsers. Then it either flashes "Copied", or, with *Close the editor after copying* on, shows a toast and closes.
- **Save…:** a native Save dialog starting in the save folder.
- **Pin:** pins the rendered image and closes the editor.
- **Drag:** an OLE drag of a temporary PNG file (`CF_HDROP`), so it can be dropped into Explorer, chat apps and browsers.
- **PNG DPI:** PNGs carry `pHYs` = 96 × the capture's scale.
- **Closing:** with unsaved, uncopied changes, closing asks "Discard this screenshot?" with Discard and Cancel.

### Copy Text

- **OCR:** `Windows.Media.Ocr`, with a `SoftwareBitmap` made from the BGRA buffer.
  - **Two engines,** made with `OcrEngine::TryCreateFromLanguage`: English (`en-US`) and Simplified Chinese (`zh-Hans-CN`). Both language packs are installed on this PC. Each engine reads one language, and the profile default here is English only.
    - Run both on the same image, in parallel.
    - **Picking a result:** keep the Chinese result if CJK ideographs make up at least 10% of its non-space characters. Otherwise keep the English one. The Chinese engine reads Latin text less cleanly, which is why English wins otherwise.
    - If one language pack is missing, use the engine that exists.
  - **Joining Chinese words:** the Chinese engine returns words split character by character. Spaces between two CJK characters, or between a CJK character and CJK punctuation, are removed. Spaces between Latin words are kept.
  - Images larger than `OcrEngine::MaxImageDimension` are scaled down first.
  - The words are arranged in reading order with the Mac's rule: pieces whose vertical centers are within half a line height form a line, lines are sorted top to bottom and pieces left to right, and pieces on one line are joined with two spaces.
- **QR codes:** read with `rqrr` on a grayscale copy.
- **Threading:** both run off the UI thread.

### Scrolling capture

- **Border:** a click-through layered window around the area, 28 px outside it (times the monitor's scale). It shows magenta crop marks and a dashed edge.
- **Panel:** a small egui window holding the status, Cancel and Done. It's placed below the area, or above it, or inside at the bottom (as on the Mac).
  - It takes keyboard focus: Enter is Done, Esc is Cancel.
  - Windows sends the scroll wheel to the window under the pointer whatever has focus, so the user can still scroll the page.
- **Capture loop:** a worker thread captures the area (`BitBlt` of that rect) about every 100 ms. It feeds a `ScrollStitcher` that is a straight port of `ScrollStitcher.swift`:
  - Each row is reduced to 64 averaged 8-bit gray values.
  - The shift is searched from 0 to `h − max(h/5, 12)`, over at most about 240 sampled rows.
  - A shift is accepted when the mean difference is ≤ 4/255.
  - Outcomes: started, unchanged, added, lost track, full. "Full" is at 30,000 px.
  - New rows are appended as strips, then joined.
- **Finishing:** Done ends in the same delivery as other captures, so *After capturing* applies.

### Settings and shortcuts

- **Settings file:** `%APPDATA%\Cropmark\settings.json`.

  | Setting | Default |
  |---|---|
  | `afterCapture` | editor |
  | `playSound` | true |
  | `closeEditorAfterCopy` | false |
  | `saveFolder` | `%USERPROFILE%\Pictures\Screenshots`, where Windows saves its own screenshots |
  | `shortcuts` | Ctrl+Shift+1 to 5, in the Mac's order: 1 full screen, 2 area, 3 text, 4 scrolling, 5 last area. These are the same physical keys as ⌃⇧1–5 on the Mac. |
  | `annotationSize` | medium |

  A command missing from stored shortcuts has none, as on the Mac.
- **A shortcut** is a Windows virtual-key code plus modifiers (Ctrl, Alt, Shift, Win), which is exactly what `RegisterHotKey` takes.
  - The key name comes from the keyboard layout (`MapVirtualKey` + `GetKeyNameText`), the Windows counterpart of the Mac's `UCKeyTranslate` rule.
  - It shows as "Ctrl+Shift+2".
  - A shortcut must include Ctrl, Alt or Win. F-keys and Print Screen may stand alone.
- **Recording:** one row records at a time. While recording, all global shortcuts are unregistered.
  - Esc keeps the old shortcut.
  - Delete or Backspace removes it.
  - A valid combination is set and removed from any other command.
  - Anything else beeps and keeps listening.
- **Warnings:** a row shows an orange note when:
  - `RegisterHotKey` failed, because another app or Windows owns the combination
  - the shortcut is Print Screen while Windows' "Use the Print screen key to open screen capture" is on (`HKCU\Control Panel\Keyboard\PrintScreenKeyForSnippingEnabled` = 1, or missing, since on is the Windows 11 default; the Mac also counts a missing value as on). Windows gets that key first. This is the counterpart of the Mac's check for its built-in screenshot shortcuts.

  There's a button that opens that Windows setting (`ms-settings:easeofaccess-keyboard`).
- **Settings window:** one egui window with General, Capture, Shortcuts and About tabs.
  - Magenta only on the toggles and radio buttons.
  - The folder picker is native (`rfd`).
- **Shutter sound:** a short shutter click made up in code (filtered noise bursts) and played from memory with `PlaySound(SND_MEMORY | SND_ASYNC)`. Windows has no built-in shutter sound, and a made-up sound has no licence to worry about.

### Pins, toasts and output details

- **Pin:** opens at the size the capture had on screen, shrunk to 80% of the monitor if needed. Corners are rounded about 8 px (anti-aliased, as part of the layered bitmap). The ✕ appears on hover in the top-right corner.
- **Toast:** a rounded dark capsule with a magenta symbol, title and optional detail. It shows near the top of the monitor under the pointer.
- **File names:** "Screenshot yyyy-MM-dd at HH.mm.ss.png", with " 2", " 3"… added if the name is taken, as on the Mac.

### Code layout

```
windows/
  Cargo.toml             crate "cropmark", binary Cropmark.exe, version 1.0.0
  build.rs               embeds the icon and the version info (embed-resource)
  assets/                cropmark.ico (made from Resources/AppIcon-preview.png)
  scripts/build.ps1      build, stop the running copy, install to %LOCALAPPDATA%\Programs\Cropmark, start it
  src/
    main.rs              start-up, single instance, debug flags
    app/                 event loop, window host (winit + egui-wgpu), tray, hot keys, links, commands
    capture/             screen grab, window list, OCR, QR, capture controller and delivery
    overlay/             selection overlay
    editor/              editor window, canvas, toolbar, palette, zoom, undo
    annotations/         model and renderer (no UI; unit-tested)
    scrolling/           session, panel, stitcher (stitcher has no UI; unit-tested)
    settings/            settings file, shortcuts, Settings window, login item
    ui/                  brand (colors, crop marks, HUD label, fonts, icons), layered windows, toast, pin, export (PNG, clipboard, save, drag)
    debug.rs             debug harness
  README.md              how to build, run and use it on Windows
```

Settings and link registration always point at the installed copy in `%LOCALAPPDATA%\Programs\Cropmark`, never at `target\`. That way rebuilding doesn't hit "file in use" while Cropmark is running, and the build script swaps the copy safely.

The repo's `.gitignore` gains `windows/target/`. `README.md` and `CLAUDE.md` gain a short Windows section pointing at `windows/README.md`.

### Checking it works

The Mac app has no test suite. The Windows app gets two kinds of check.

**Unit tests (`cargo test`)** for everything that has no UI:
- **Stitcher:** cut a tall image into frames at the Mac's sample steps, stitch them, and check the result is identical.
- **Annotations:** hit testing, bounds, constraints, step numbering.
- **Renderer:** draw each annotation type onto a fixed image and check sample pixels.
- **Link parsing.**
- **Shortcut rules.**
- **Reading-order arrangement.**
- **OCR result handling:** choosing between the English and Chinese results, and joining CJK words.
- **Text fallback:** a Chinese text annotation renders real glyphs, not empty boxes.
- **File-name numbering.**
- **Ruler span.**
- **Coordinate conversion:** monitor ↔ image, zoom ↔ view.

**Debug harness** (`Cropmark.exe --debug-…`), mirroring the Mac's:
- `--debug-render img.png --out out.png`
- `--debug-stitch tall.png --frame-height N --steps …`
- `--debug-ocr img.png`
- `--debug-editor img.png [--scale N] [--zoom P]`
- `--debug-overlay img.png`
- `--debug-pin img.png`
- `--debug-settings 0-3`
- `--debug-toast`
- `--debug-capture area|fullscreen|text|scrolling`
- `--quit-after N`

Window-opening flags print `WINDOW x,y,w,h` in virtual-screen pixels, so a screenshot of just that window can be checked. The harness uses a separate settings file, `%APPDATA%\Cropmark\settings-debug.json`, so test data never touches real settings. It also never registers links or the login item.

Windows left out of captures can't be screenshotted for checking, so the harness has a `--show-in-captures` switch that skips that exclusion.

**Scripted input:** sending real key presses or clicks to the desktop could disturb the owner's session. So the harness can also feed synthetic egui input from a small script, `--debug-editor img.png --script steps.txt`, to check editor interactions. The format is the builder's call.

## Left to the builder

These don't change what gets built. Settle them during planning or building:

- **Spike first:** at the start, check one egui-wgpu window and one layered window with `WDA_EXCLUDEFROMCAPTURE`, and run a capture to confirm both are left out. If the 200 ms overlay target needs pre-created hidden overlay windows, do that.
- **Shortcuts:** call `RegisterHotKey` directly or use `global-hotkey`. Either way, report "already registered" per shortcut.
- **QR library:** `rqrr` or `rxing`. Use `rxing` if it adds other barcode types at little cost in build time and size.
- **The magnifier's circle:** a textured triangle-fan mesh, or per-pixel quads.
- **The shutter sound's exact shape.**
- **Scripted input:** the script format.
- **The Mac app's docs:** whether any of `docs/modules/` gets Windows notes, or the Windows docs stay in `windows/` only. This document suggests `windows/README.md` plus a `windows/docs/` folder if it grows.

## Calls made by Claude, not the owner

These came up in writing this document. The owner can overrule any of them:

1. **Default shortcuts are Ctrl+Shift+1 to 5,** to match the Mac. While Cropmark runs, Excel won't get its Ctrl+Shift+1 to 5 number-format shortcuts. They can be changed in Settings.
2. **The default save folder is Pictures\Screenshots**, Windows' own screenshot folder, rather than the Desktop the Mac uses.
3. **The Logi plugin isn't ported now,** because Options+ isn't installed on this PC.
4. **Pins and toasts are software-drawn layered windows,** not egui windows, to get real transparency reliably.
5. **The look is Windows 11 native:** Segoe UI, Segoe Fluent Icons, following light or dark mode, with the Mac's magenta and crop marks. It doesn't imitate macOS glass.
6. **How Copy Text picks between English and Chinese:** run both and keep Chinese when at least 10% of the characters are Chinese. It isn't a setting.
7. **Cropmark's windows are hidden from every capture,** other apps included, since the owner uses Cropmark at this PC, not over Parsec or screen sharing.
