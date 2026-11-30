# Cropmark for Windows Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A native Windows 11 tray app, written entirely in Rust, that does everything the macOS Cropmark app does: capture, mark up, measure, read text (English and Chinese), scrolling capture, pins.

**Architecture:**
- **One process, one winit event loop.** Every trigger (hot key, tray, `cropmark://` link) becomes an `AppEvent`, handled by `App`.
- **Interactive windows** (overlay, editor, Settings, scrolling panel) are egui windows, drawn by a small host. Each window has its own `egui::Context`, `egui_wgpu::Renderer` and surface, and all of them share one wgpu device.
- **See-through windows** (toasts, pins, scrolling border) are Win32 layered windows drawn in software with tiny-skia.
- **Annotations** are drawn by one tiny-skia renderer, used both on screen (through tiled textures) and for export.

**Tech Stack:** Rust 1.100 stable (MSVC). egui / egui-winit / egui-wgpu 0.37 (wgpu 30), winit 0.30, windows 0.62, tiny-skia 0.12, ab_glyph 0.2, image 0.25 (png), png 0.18, tray-icon 0.27 (its `tray_icon::menu` is muda 0.22), rfd 0.18, rqrr 0.11, serde/serde_json, pollster. Dev only: qrcode.

**Spec:** `docs/superpowers/specs/2026-11-30-windows-port-design.md`. Read it before starting. Where the spec or this plan says "as on the Mac", the Swift file named is the reference: copy its numbers and wording.

## Global Constraints

- **Location and identity:**
  - All new code lives in `windows/`.
  - The crate is `cropmark` (lib + bin). The binary is `Cropmark.exe`, version `1.0.0`, `edition = "2024"`.
- **Leave the Mac app alone.** Don't change any Mac file. The only exceptions are a short Windows section in `README.md` and `CLAUDE.md`, and `windows/target/` in `.gitignore`.
- **Platform:**
  - Windows 11 x64.
  - The process is per-monitor DPI aware v2, and **all screen coordinates are physical pixels.**
  - A capture's `scale` = monitor DPI / 96.
- **Annotation geometry** is in **image pixels, top-left origin**, as `egui::Pos2` / `egui::Rect` (f32).
- **Capture exclusion:** every Cropmark window calls `ui::exclude::exclude_from_capture(hwnd)` (`SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`). The only exception is when the harness flag `--show-in-captures` is given.
- **What it may touch:**
  - It writes only to `HKCU`, `%APPDATA%\Cropmark\`, `%LOCALAPPDATA%\Programs\Cropmark\`, `%TEMP%\Cropmark\` and the user's save folder.
  - No admin rights and no network access.
- **Settings files:**
  - The real app uses `%APPDATA%\Cropmark\settings.json`.
  - The debug harness uses `%APPDATA%\Cropmark\settings-debug.json`. It never registers links, the login item or hot keys.
- **Accent:** `MAGENTA = #E0218A`, used only for the one primary or selected thing in each place.
- **Palette** (in this order): Red `#FF3B30`, Orange `#FF9500`, Yellow `#FFCC00`, Green `#34C759`, Blue `#007AFF`, Magenta `#E0218A`, Black `#000000`, White `#FFFFFF`.
- **Stroke sizes:** Small, Medium, Large, Extra large.
  - Line width 2 / 3 / 5 / 8.
  - Font size 14 / 20 / 28 / 40.
  - Palette dot 5 / 8 / 11 / 15.
  - The canvas multiplies line width and font size by the capture's `scale`.
- **Fonts** (all from `%WINDIR%\Fonts`):
  - **UI:** `SegUIVar.ttf`, then `segoeui.ttf`, then `msyh.ttc` (index 0).
  - **Icons:** `SegoeIcons.ttf`.
  - **Annotation text:** `seguisb.ttf` (Semibold), falling back per character to `msyhbd.ttc` (index 0).
  - **Step numbers:** `segoeuib.ttf` (Bold).
- **Default shortcuts:** Ctrl+Shift+1 full screen, Ctrl+Shift+2 area, Ctrl+Shift+3 text, Ctrl+Shift+4 scrolling, Ctrl+Shift+5 last area.
- **Speed:** the overlay is visible within about 200 ms of the trigger, and drawing in the editor keeps 60 fps (≤ 16 ms a frame) on a 3840×2160 capture.
- **Toast wording** (from `CaptureController.swift`, `AppDelegate.swift` and `PinWindow.swift`):
  - "Copied screenshot"
  - "Saved to <folder name>"
  - "Copied and saved"
  - "Couldn't save the screenshot"
  - "Copied QR code" / "Copied N codes"
  - "Copied text (N line[s])"
  - "No text found" with detail "Try selecting a larger area"
  - "Copied #RRGGBB"
  - "Capturing in N…" (0.8 s)
  - "Unknown Cropmark link" with the link as detail
  - "Copied image"
  - "Cropmark is already running"
- **File names:** "Screenshot yyyy-MM-dd at HH.mm.ss.png", then " 2", " 3"… if the name is taken.
- **Running commands:** run all `cargo` commands from `windows/`. If `cargo` isn't on PATH in the current shell, use `~/.cargo/bin/cargo`.
- **Commit messages** end with the line `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Work happens on the branch `windows-port`.

## Review Focus

1. **Display scaling other than 100%.** This PC runs at 125%. A selection, crop, pin size or annotation width that is right at 100% but off by 1.25× here is the most likely bug. Tests: `rects_are_physical_at_125_percent` (Task 7), `release_returns_physical_pixel_rect` (Task 13), `transforms_roundtrip_at_125_percent` (Task 14).
2. **Very tall scrolling captures** (up to 30,000 px) opening in the editor, past the 8,192 px default GPU texture limit. The image must show complete, not black or a crash. Tests: `tiles_stay_under_texture_limit` (Task 14), plus the harness check on a 20,000 px image (Task 14).
3. **Microsoft Pinyin as the active keyboard.**
   - Tool letters, `[` `]`, and the overlay's C and Esc must still act as shortcuts.
   - Enter that confirms a Pinyin composition must not end the text annotation.
   - Covered by a manual check in Task 15, and by `ime_off_without_text_field` (Task 15), which checks the host keeps the input method off unless a text field has focus.
4. **A shortcut that can't be registered, or that Windows takes first (Print Screen).** It must be flagged in Settings and left off the tray menu, never silently dead. Tests: `second_registration_reports_unavailable` (Task 12), `print_screen_warning_when_snipping_owns_it` (Task 18).
5. **Triggers arriving at an awkward time:**
   - a second hot key press while the overlay is up
   - a link opened while Cropmark isn't running
   - a save dialog result arriving after its editor closed

   Each must be ignored or handled, never crash or open two overlays. Tests: `start_ignored_while_busy` (Task 12), `cold_start_link_runs_command` (manual, Task 12), `result_for_closed_window_is_ignored` (Task 14).

---

## File map

```
windows/
  Cargo.toml  build.rs  README.md
  assets/cropmark.ico  assets/cropmark.rc  assets/app-icon-256.png
  examples/make_icon.rs
  scripts/build.ps1
  src/
    main.rs            #![windows_subsystem="windows"]; calls cropmark::run
    lib.rs             module tree; run(args) → debug / app / --version; process init (DPI awareness, console attach)
    screenshot.rs      Screenshot, PixelRect
    debug.rs           --debug-* harness
    annotations/  mod.rs  pixels.rs  text.rs  model.rs  render.rs
    scrolling/    mod.rs  stitcher.rs  session.rs  border.rs  panel.rs
    capture/      mod.rs  screen.rs  windows_list.rs  reading_order.rs  ocr.rs  qr.rs  controller.rs
    app/          mod.rs (App, run)  events.rs  host.rs  scheduler.rs  instance.rs  hotkeys.rs  registry.rs  tray.rs  commands.rs  links.rs
    overlay/      mod.rs  model.rs  window.rs
    editor/       mod.rs  view.rs  history.rs  canvas.rs  tiles.rs  window.rs  palette.rs  text_field.rs  script.rs
    settings/     mod.rs (Settings)  shortcuts.rs  window.rs
    ui/           mod.rs  brand.rs  theme.rs  exclude.rs  layered.rs  toast.rs  pin.rs  png.rs  clipboard.rs  files.rs  sound.rs  drag.rs  console.rs
```

Pure logic (no Windows calls) sits in its own files with `#[cfg(test)] mod tests` in the same file: `pixels`, `model`, `render`, `stitcher`, `reading_order`, `links`, `shortcuts`, `settings`, `files`, `scheduler`, `controller`, `overlay::model`, `editor::{view, history, canvas, tiles}`, `pin`'s sizing functions, `panel_position`.

---

### Task 1: Crate skeleton, process start-up, pixel helpers

**Files:**
- Create: `windows/Cargo.toml`, `windows/src/main.rs`, `windows/src/lib.rs`, `windows/src/screenshot.rs`, `windows/src/ui/mod.rs`, `windows/src/ui/console.rs`, `windows/src/annotations/mod.rs`, `windows/src/annotations/pixels.rs`
- Modify: `.gitignore` (add `windows/target/`)

**Interfaces:**
- Produces:
  - `pub fn run(args: Vec<String>) -> i32`. It calls `init_process()` and then:
    - `--version` prints `Cropmark 1.0.0`
    - `--debug-*` → `debug::run(&args)` (added in Task 4)
    - anything else → `app::run(&args)` (added in Task 12)
  - `pub fn init_process()`: `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`, then `ui::console::attach()`.
  - `ui::console::attach()`: if stdout has no valid handle, `AttachConsole(ATTACH_PARENT_PROCESS)`, so harness output reaches the terminal under the GUI subsystem.
  - `screenshot.rs`:
    - `pub struct PixelRect { pub x: i32, pub y: i32, pub w: u32, pub h: u32 }`, with `from_corners(a: (i32,i32), b: (i32,i32))`, `intersect(&self, other) -> Option<PixelRect>`, `translate(dx, dy)`, `contains(x, y) -> bool`, `to_rect() -> egui::Rect`, `from_rect_rounded(r: egui::Rect) -> PixelRect` (outward to whole pixels, like CG `.integral`).
    - `pub struct Screenshot { pub image: image::RgbaImage, pub scale: f32 }`.
  - `annotations/pixels.rs`:
    - `pub struct Rgb { pub r: u8, pub g: u8, pub b: u8 }`, with `hex() -> String` (`"#E0218A"`) and `is_close(other, tolerance: u8) -> bool`.
    - `pub fn color_at(img: &RgbaImage, x: i64, y: i64) -> Rgb`, which clamps to the image.
    - `pub struct Span { pub left: u32, pub right: u32, pub top: u32, pub bottom: u32 }`.
    - `pub fn span(img: &RgbaImage, x: u32, y: u32, tolerance: u8) -> Span`, a port of `PixelBuffer.span` (callers pass 12).

- [ ] **Step 1: Write `Cargo.toml`.**
  - `[package] name="cropmark" version="1.0.0" edition="2024"`, `[[bin]] name="Cropmark" path="src/main.rs"`, `[lib] path="src/lib.rs"`.
  - Dependencies: those in the Tech Stack line.
    - `egui-winit` with `default-features=false, features=["clipboard","links"]`.
    - `image` with `default-features=false, features=["png"]`.
    - Use wgpu through `egui_wgpu::wgpu`; there's no separate `wgpu` dependency.
  - `windows` features: `Win32_Foundation, Win32_Graphics_Gdi, Win32_Graphics_Dwm, Win32_UI_WindowsAndMessaging, Win32_UI_HiDpi, Win32_UI_Input_KeyboardAndMouse, Win32_UI_Shell, Win32_UI_Shell_Common, Win32_System_Registry, Win32_System_Threading, Win32_System_DataExchange, Win32_System_Memory, Win32_System_Ole, Win32_System_Com, Win32_System_Console, Win32_System_LibraryLoader, Win32_System_SystemServices, Win32_System_WinRT, Win32_Media_Audio, Win32_Security, Media_Ocr, Graphics_Imaging, Storage_Streams, Security_Cryptography, Globalization, Foundation, Foundation_Collections`.
  - `[dev-dependencies] qrcode = "0.14"`.
  - Profiles: `[profile.dev] opt-level = 1`, `[profile.dev.package."*"] opt-level = 3`, `[profile.release] lto = "thin"`.
- [ ] **Step 2: Write the failing tests** in `pixels.rs`:

```rust
#[test] fn hex_is_uppercase_with_hash() { assert_eq!(Rgb{r:0xE0,g:0x21,b:0x8A}.hex(), "#E0218A"); }
#[test] fn color_at_clamps() { let img = test_square(); assert_eq!(color_at(&img,-3,0), color_at(&img,0,0)); assert_eq!(color_at(&img,999,999), color_at(&img,19,19)); }
// test_square(): 20×20 black, white square covering x,y in 5..15
#[test] fn span_finds_same_color_run() { let s = span(&test_square(), 8, 8, 12); assert_eq!((s.left,s.right,s.top,s.bottom),(5,14,5,14)); }
#[test] fn span_tolerates_small_differences() { /* square pixels at 250 and 255 mixed */ let s = span(&noisy_square(), 8, 8, 12); assert_eq!((s.left,s.right),(5,14)); }
```

and in `screenshot.rs`:

```rust
#[test] fn from_rect_rounded_goes_outward() { let r = PixelRect::from_rect_rounded(egui::Rect::from_min_max(egui::pos2(1.4,2.6), egui::pos2(10.2,11.0))); assert_eq!((r.x,r.y,r.w,r.h),(1,2,10,9)); }
#[test] fn intersect_clips() { let a = PixelRect{x:0,y:0,w:100,h:100}; assert_eq!(a.intersect(&PixelRect{x:90,y:-10,w:50,h:50}), Some(PixelRect{x:90,y:0,w:10,h:40})); }
```

- [ ] **Step 3: Run `cargo test --lib`.** Expected: compile errors or FAIL.
- [ ] **Step 4: Implement** the interfaces above, `main.rs` (`std::process::exit(cropmark::run(std::env::args().collect()))`) and `lib.rs`.
- [ ] **Step 5: Check it.** Run `cargo test --lib`: all PASS. Run `cargo run -- --version`: it prints `Cropmark 1.0.0`.
- [ ] **Step 6: Commit** (`git add windows .gitignore`): "Windows: crate skeleton and pixel helpers".

### Task 2: Fonts and text outlines for annotations

**Files:**
- Create: `windows/src/annotations/text.rs`

**Interfaces:**
- Produces:
  - `pub enum Weight { Regular, Semibold, Bold }`
  - `pub enum FontChoice { Latin, Cjk }`
  - `pub struct Fonts`. It loads `segoeui.ttf` (Regular), `seguisb.ttf` (Semibold) and `segoeuib.ttf` (Bold), plus `msyh.ttc` and `msyhbd.ttc` (CJK Regular and Bold, `FontArc::try_from_vec_and_index(.., 0)`), plus `SegoeIcons.ttf`.
    - `pub fn shared() -> &'static Fonts`: a `OnceLock`, loaded from `%WINDIR%\Fonts`. It panics with a clear message if a Latin font is missing; the CJK fonts are optional.
    - `pub fn font_for(&self, c: char, weight: Weight) -> FontChoice`: Latin if the Latin font has a glyph for `c`, else Cjk if that has one, else Latin.
    - `pub fn line_height(&self, size: f32, weight: Weight) -> f32`
    - `pub fn measure(&self, text: &str, size: f32, weight: Weight) -> egui::Vec2`: width with kerning, and line height.
    - `pub fn outline(&self, text: &str, size: f32, weight: Weight, top_left: egui::Pos2) -> Option<tiny_skia::Path>`
    - `pub fn icon_outline(&self, glyph: char, size: f32, center: egui::Pos2) -> Option<tiny_skia::Path>`

**Rules:**
- **Font size** is the em size in pixels. With ab_glyph, use `PxScale::from(size * (ascent_unscaled − descent_unscaled) / units_per_em)` with the Latin font's metrics.
- **Baseline:** the line box's top-left is `top_left`, and the baseline is `top_left.y + ascent`. This matches `NSString.draw(at:)` in a flipped context.
- **Mixed text:** CJK glyphs sit on the same baseline. Advance per glyph comes from the font that drew it.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn latin_and_cjk_pick_the_right_font() { let f = Fonts::shared(); assert_eq!(f.font_for('A', Weight::Semibold), FontChoice::Latin); assert_eq!(f.font_for('你', Weight::Semibold), FontChoice::Cjk); }
#[test] fn line_height_matches_segoe_metrics() { let h = Fonts::shared().line_height(20.0, Weight::Semibold); assert!((25.0..=28.0).contains(&h), "{h}"); }
#[test] fn measure_grows_with_text() { let f = Fonts::shared(); assert!(f.measure("Hello world", 20.0, Weight::Semibold).x > f.measure("Hello", 20.0, Weight::Semibold).x); }
#[test] fn chinese_outline_is_two_full_width_glyphs() { let p = Fonts::shared().outline("你好", 40.0, Weight::Semibold, egui::pos2(0.,0.)).unwrap(); let b = p.bounds(); assert!(b.width() > 60.0 && b.width() < 90.0, "{:?}", b); }
#[test] fn outline_sits_below_top_left() { let p = Fonts::shared().outline("H", 20.0, Weight::Semibold, egui::pos2(10.,10.)).unwrap(); assert!(p.bounds().top() >= 10.0 && p.bounds().bottom() <= 10.0 + 28.0); }
```

- [ ] **Step 2: Run** `cargo test --lib annotations::text`. Expected: FAIL.
- [ ] **Step 3: Implement** `text.rs` with ab_glyph outlines (`outline_glyph` curves → `tiny_skia::PathBuilder` `move_to`/`line_to`/`quad_to`/`cubic_to`).
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit:** "Windows: annotation fonts with Chinese fallback".

### Task 3: Annotation model

**Files:**
- Create: `windows/src/annotations/model.rs`

**Interfaces:**
- Consumes: `Fonts` (Task 2), for text bounds.
- Produces:
  - `pub enum Tool { Select, Arrow, Line, Box, Oval, Pen, Highlight, Text, Step, Blur, Crop, Ruler }`
    - `const ALL: [Tool; 12]`
    - `title()`, with the titles from `Annotations.swift` ("Numbered step", "Ruler"…)
    - `key() -> char` (v a l r o p h t n b c m), `from_key(char) -> Option<Tool>`
    - `icon() -> char`: a Segoe Fluent Icons code point, chosen by the implementer and listed in one `match`.
  - `pub enum StrokeSize { Small, Medium, Large, ExtraLarge }`
    - `line_width()`, `font_size()`, `dot()`, `smaller()`, `larger()`, `title()`
    - serde as `"small" | "medium" | "large" | "extraLarge"`
  - `pub const PALETTE: [(&str, egui::Color32); 8]` (names and values from Global Constraints)
  - `pub enum Shape { Arrow{from: Pos2, to: Pos2}, Line{from: Pos2, to: Pos2}, Box(Rect), Oval(Rect), Highlight(Rect), Pen(Vec<Pos2>), Text{text: String, at: Pos2}, Step{at: Pos2}, Blur(Rect) }`
  - `#[derive(Clone, PartialEq, Debug)] pub struct Annotation { pub shape: Shape, pub color: Color32, pub line_width: f32, pub font_size: f32 }`, with:
    - `step_radius()` (`font_size × 0.8`)
    - `action_name()`
    - `is_tiny()`
    - `bounds(&self, fonts: &Fonts) -> Rect`
    - `contains(&self, p: Pos2, tolerance: f32, fonts: &Fonts) -> bool`
    - `offset(&self, d: Vec2) -> Annotation`
  - `pub fn constrained(tool: Tool, start: Pos2, p: Pos2) -> Pos2`
  - `pub fn annotation_from_drag(tool: Tool, a: Pos2, b: Pos2, color: Color32, size: StrokeSize, scale: f32) -> Annotation`: Line, Box, Oval, Highlight and Blur map to their shapes; anything else becomes Arrow, as `EditorCanvasView.annotation(from:to:)` does.
  - `pub fn step_numbers(annotations: &[Annotation]) -> Vec<Option<u32>>`

All rules are ported from `Annotations.swift` and `EditorCanvasView.swift` (`constrained`).

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn arrow_shorter_than_4px_is_tiny() { assert!(arrow((0.,0.),(3.,0.)).is_tiny()); assert!(!arrow((0.,0.),(4.,0.)).is_tiny()); }
#[test] fn thin_box_is_tiny() { assert!(boxed(Rect::from_min_size(pos2(0.,0.), vec2(3.,10.))).is_tiny()); }
#[test] fn blank_text_is_tiny() { assert!(text("  ").is_tiny()); }
#[test] fn one_point_pen_is_tiny() { assert!(pen(&[(1.,1.)]).is_tiny()); }
#[test] fn line_hit_uses_half_width_plus_tolerance() { let a = line((0.,0.),(100.,0.), 4.0); assert!(a.contains(pos2(50.,5.), 3.0, f())); assert!(!a.contains(pos2(50.,5.1), 3.0, f())); }
#[test] fn step_hit_uses_radius() { let s = step((50.,50.), 20.0); /* r = 16 */ assert!(s.contains(pos2(66.,50.), 0.0, f())); assert!(!s.contains(pos2(67.,50.), 0.0, f())); }
#[test] fn arrow_bounds_pad_by_twice_width() { assert_eq!(arrow_w((10.,10.),(20.,30.), 3.0).bounds(f()), Rect::from_min_max(pos2(4.,4.), pos2(26.,36.))); }
#[test] fn offset_moves_every_point() { assert_eq!(pen(&[(1.,1.),(2.,3.)]).offset(vec2(10.,20.)).shape, Shape::Pen(vec![pos2(11.,21.), pos2(12.,23.)])); }
#[test] fn shift_snaps_lines_to_45_degrees() { let p = constrained(Tool::Line, pos2(0.,0.), pos2(10.,9.)); assert!((p.x - p.y).abs() < 1e-3 && (p.x - 9.5114).abs() < 1e-3); }
#[test] fn shift_makes_squares() { assert_eq!(constrained(Tool::Box, pos2(0.,0.), pos2(10.,-3.)), pos2(10.,-10.)); }
#[test] fn drag_sizes_scale_with_capture() { let a = annotation_from_drag(Tool::Box, pos2(0.,0.), pos2(50.,50.), PALETTE[0].1, StrokeSize::Medium, 1.25); assert_eq!(a.line_width, 3.75); assert_eq!(a.font_size, 25.0); }
#[test] fn steps_number_in_order_and_renumber() { let v = vec![step((0.,0.),20.), arrow((0.,0.),(9.,9.)), step((5.,5.),20.)]; assert_eq!(step_numbers(&v), vec![Some(1), None, Some(2)]); }
#[test] fn tool_keys_round_trip() { for t in Tool::ALL { assert_eq!(Tool::from_key(t.key()), Some(t)); } }
#[test] fn size_steps_clamp() { assert_eq!(StrokeSize::Small.smaller(), StrokeSize::Small); assert_eq!(StrokeSize::ExtraLarge.larger(), StrokeSize::ExtraLarge); }
```

(`arrow`, `line`, `boxed`, `pen`, `text`, `step`, `f()` are small test helpers in the test module.)

- [ ] **Step 2: Run** `cargo test --lib annotations::model`. Expected: FAIL.
- [ ] **Step 3: Implement** `model.rs`.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit:** "Windows: annotation model".

### Task 4: Annotation renderer, export, debug harness

**Files:**
- Create: `windows/src/annotations/render.rs`, `windows/src/debug.rs`
- Modify: `windows/src/lib.rs` (route `--debug-*`)

**Interfaces:**
- Consumes: `Annotation`, `step_numbers` (Task 3), `Fonts` (Task 2), `PixelRect` (Task 1).
- Produces:
  - `pub fn pixelate_block(width: u32) -> u32`, which is `max(8, min(width, 2400) / 120)`.
  - `pub struct Renderer`, which owns the base image as a premultiplied `tiny_skia::Pixmap` and a lazily made pixelated copy. Each pixelated block is the average of its pixels, with blocks aligned to (0,0).
    - `pub fn new(base: RgbaImage) -> Self`
    - `pub fn size(&self) -> (u32, u32)`
    - `pub fn base(&self) -> &RgbaImage`
    - `pub fn render_region(&self, annotations: &[Annotation], region: PixelRect, fonts: &Fonts) -> RgbaImage`: the base plus all annotations, cut to `region`.
    - `pub fn export(&self, annotations: &[Annotation], crop: Option<Rect>, fonts: &Fonts) -> RgbaImage`: `region = crop.map(PixelRect::from_rect_rounded)`, or the whole image.
  - `pub fn run(args: &[String]) -> i32` in `debug.rs`. It parses `--out`, `--quit-after N` and `--show-in-captures` once, for every debug flag.

**Drawing rules** (port `AnnotationRenderer.draw` exactly):
- **Arrow:** `headLength = min(len, max(w*4.5, 12))`, `headHalfWidth = headLength*0.55`. The shaft ends at `headLength*0.6` before the tip with a round cap. The head is filled and stroked at `w*0.5` with a round join.
- **Line and pen:** round caps (pen also has round joins).
- **Box:** a rounded rect with radius = line width.
- **Oval:** stroked.
- **Highlight:** fills the color at 45% with `BlendMode::Multiply`.
- **Text:** `Fonts::outline(.., Semibold, at)` filled.
- **Step:** a filled circle of radius `r`, a white stroke of `max(1, w*0.5)`, and the number in Bold at size `r*1.15`, centered.
- **Blur:** draws the pixelated copy clipped to the rect.

- [ ] **Step 1: Write the failing tests** (in `render.rs`, using solid-color test bases):

```rust
#[test] fn block_size_follows_mac_rule() { assert_eq!(pixelate_block(800), 8); assert_eq!(pixelate_block(2560), 20); }
#[test] fn highlight_multiplies() { let out = render_one(white(100,100), highlight(rect(0,0,100,100), rgb(0xFF,0xCC,0x00))); assert_close(px(&out,50,50), (255,232,140), 2); let out = render_one(black(100,100), highlight(rect(0,0,100,100), rgb(0xFF,0xCC,0x00))); assert_close(px(&out,50,50), (0,0,0), 1); }
#[test] fn blur_pixelates_only_inside() { let out = render_one(checker(200,200), blur(rect(0,0,40,40))); assert_eq!(px(&out,1,1), px(&out,6,6)); assert_eq!(px(&out,100,100), px(&checker(200,200),100,100)); }
#[test] fn arrow_tip_reaches_target() { let out = render_one(white(200,100), arrow_red((10.,50.),(190.,50.), 5.0)); assert_close(px(&out,187,50), (255,59,48), 30); assert_eq!(px(&out,196,50), (255,255,255)); }
#[test] fn step_circle_is_filled_with_color() { let out = render_one(white(100,100), step_at((50.,50.), 20.0, rgb(0,122,255))); assert_close(px(&out,38,50), (0,122,255), 30); }
#[test] fn export_cuts_to_crop() { let r = Renderer::new(gradient(100,100)); let out = r.export(&[], Some(Rect::from_min_size(pos2(10.,10.), vec2(20.,20.))), f()); assert_eq!(out.dimensions(), (20,20)); assert_eq!(out.get_pixel(0,0), gradient(100,100).get_pixel(10,10)); }
#[test] fn region_render_matches_export() { let r = Renderer::new(gradient(300,200)); let anns = sample_annotations(); let a = r.render_region(&anns, PixelRect{x:50,y:40,w:120,h:90}, f()); let b = r.export(&anns, Some(Rect::from_min_size(pos2(50.,40.), vec2(120.,90.))), f()); assert_eq!(a, b); }
```

- [ ] **Step 2: Run** `cargo test --lib annotations::render`. Expected: FAIL.
- [ ] **Step 3: Implement** `render.rs`. In `debug.rs`, add `--debug-render img.png --out out.png`.
  - It draws one of each type onto `img.png`, positioned as in `DebugHarness.renderSample`. Step numbers 1 and 2, the text "Cropmark 你好".
  - It saves `out.png` and prints `RULER span left,right,top,bottom` for the image's center pixel.
- [ ] **Step 4: Check it.**
  - Run `cargo test --lib`: PASS.
  - Run `cargo run --release -- --debug-render ..\docs\images\editor.png --out %TEMP%\render.png`. Open `render.png`: every type is visible, correctly placed and upright, and the Chinese characters are real glyphs.
- [ ] **Step 5: Commit:** "Windows: annotation renderer and debug harness".

### Task 5: Scrolling stitcher

**Files:**
- Create: `windows/src/scrolling/mod.rs`, `windows/src/scrolling/stitcher.rs`
- Modify: `windows/src/debug.rs`

**Interfaces:**
- Produces:
  - `pub enum Outcome { Started, Unchanged, Added(u32), LostTrack, Full }`
  - `pub struct Stitcher`, with `MAX_HEIGHT: u32 = 30_000`, `new()`, `add(&mut self, frame: &RgbaImage) -> Outcome`, `height() -> u32` and `compose(&self) -> Option<RgbaImage>`.
  - `pub fn row_fingerprints(frame: &RgbaImage) -> Vec<u8>`: 64 columns per row. Each value is the area average of luma `(299r + 587g + 114b) / 1000` over the columns `[i*w/64, (i+1)*w/64)`.
  - `pub fn best_shift(previous: &[u8], next: &[u8], height: usize) -> Option<usize>`: a straight port of `ScrollStitcher.bestShift`. Use `minOverlap = max(h/5, 12)`, `rowStep = max(1, overlap/240)`, accept when the score is ≤ 4.0, and the smallest score wins.
- `add` copies the bottom `shift` rows into a new strip, as `ScrollStitcher.add` does, including the size-mismatch → `Unchanged` rule.

- [ ] **Step 1: Write the failing tests.** `tall(w, h)` makes deterministic per-row noise: each row has 32-px blocks whose gray comes from an LCG seeded by the row index.

```rust
#[test] fn stitches_mac_sample_steps_exactly() { let src = tall(800, 3000); let mut s = Stitcher::new(); let mut top = 0; for step in [0,40,120,90,250,15,300,0,180] { top += step; let o = s.add(&crop(&src, top, 700)); if step == 0 && top > 0 { assert_eq!(o, Outcome::Unchanged); } } let out = s.compose().unwrap(); assert_eq!(out, crop(&src, 0, top + 700)); }
#[test] fn big_jump_loses_track() { let src = tall(800, 3000); let mut s = Stitcher::new(); s.add(&crop(&src,0,700)); assert_eq!(s.add(&crop(&src,600,700)), Outcome::LostTrack); }
#[test] fn stops_at_max_height() { let src = tall(64, 31_000); let mut s = Stitcher::new(); let mut top = 0; let mut last = s.add(&crop(&src, 0, 1000)); while last != Outcome::Full && top + 750 + 1000 <= 31_000 { top += 750; last = s.add(&crop(&src, top, 1000)); } assert_eq!(last, Outcome::Full); assert!(s.height() <= Stitcher::MAX_HEIGHT); }
#[test] fn different_size_frame_is_ignored() { let mut s = Stitcher::new(); s.add(&tall(800,700)); assert_eq!(s.add(&tall(801,700)), Outcome::Unchanged); }
```

- [ ] **Step 2: Run** `cargo test --lib scrolling::stitcher`. Expected: FAIL.
- [ ] **Step 3: Implement** `stitcher.rs`. Add `--debug-stitch tall.png --frame-height N --steps a,b,c [--out r.png]` to `debug.rs`. It prints each outcome, `identical to the original` or `DIFFERENT`, and `ms/frame` (the average `add` time).
- [ ] **Step 4: Check it.**
  - Run the tests: PASS.
  - Run `cargo run --release -- --debug-stitch <a 2560-wide tall PNG made by the harness or any long screenshot> --frame-height 1300 --steps 40,120,90,250,15,300,0,180`. It prints `identical to the original`, with ms/frame ≤ 20.
- [ ] **Step 5: Commit:** "Windows: scrolling stitcher".

### Task 6: Commands, links, shortcuts, settings, file names

**Files:**
- Create: `windows/src/app/mod.rs` (module declarations only for now), `windows/src/app/commands.rs`, `windows/src/app/links.rs`, `windows/src/settings/mod.rs`, `windows/src/settings/shortcuts.rs`, `windows/src/ui/files.rs`

**Interfaces:**
- **`commands.rs`:** `#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, Serialize, Deserialize)] pub enum Command { Area, FullScreen, Text, Scrolling, LastArea }`.
  - serde names `"area","fullscreen","text","scrolling","lastarea"`
  - `ALL` in that order (the menu order)
  - `title()`: "Capture Area", "Capture Full Screen", "Copy Text from Area", "Scrolling Capture", "Capture Last Area"
  - `key() -> &'static str`: the serde name
  - `default_shortcut() -> Shortcut`
- **`links.rs`:** `pub enum LinkAction { Run(Command), Settings, Unknown(String) }` and `pub fn parse_link(url: &str) -> Option<LinkAction>`.
  - `None` unless the scheme is `cropmark:` (case-insensitive).
  - The host is lowercased with `-` removed, and `/`, `?` and anything after are ignored.
- **`shortcuts.rs`:** `#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)] pub struct Shortcut { pub vk: u16, pub mods: u32 }`.
  - `MOD_ALT=1, MOD_CONTROL=2, MOD_SHIFT=4, MOD_WIN=8`
  - `is_valid()`: needs Ctrl, Alt or Win, except that F1–F24 (`0x70..=0x87`) and Print Screen (`0x2C`) may stand alone.
  - `display()`: order Win, Ctrl, Alt, Shift, then the key, joined with `+`.
  - `pub fn key_name(vk: u16) -> String`. Fixed names for F-keys, Space, Enter, Tab, Backspace, Delete, Insert, Home, End, Page Up, Page Down, Left, Right, Up, Down, Esc and Print Screen. Otherwise `MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR)` uppercased, falling back to `GetKeyNameTextW`.
  - `pub fn snipping_owns_print_screen(registry_value: Option<u32>) -> bool`, which is `registry_value != Some(0)`.
- **`settings/mod.rs`:** `pub enum AfterCapture { Editor, Copy, Save, CopyAndSave, Pin }`.
  - serde `"editor","copy","save","copyAndSave","pin"`
  - `title()`, copied from `Preferences.swift`
  - `ALL`
- **The `Settings` struct:**

  ```rust
  #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)] #[serde(rename_all = "camelCase", default)]
  pub struct Settings { pub after_capture: AfterCapture, pub play_sound: bool, pub close_editor_after_copy: bool,
                        pub save_folder: PathBuf, pub shortcuts: Option<BTreeMap<Command, Shortcut>>, pub annotation_size: StrokeSize }
  ```

  - `Default`: editor, true, false, `<FOLDERID_Pictures>\Screenshots`, `None`, Medium.
  - `shortcut(c) -> Option<Shortcut>`: a `None` map means the defaults; a present map is read as is.
  - `set_shortcut(c, Option<Shortcut>)`: fills the map from the defaults if it was `None`, sets the value, and removes the same combination from any other command.
  - `restore_default_shortcuts()`
  - `pub fn load(path: &Path) -> Settings`: a missing file gives the defaults. An unreadable or corrupt file is renamed to `settings.json.bad`, and the defaults are used.
  - `pub fn save(&self, path: &Path) -> io::Result<()>`: writes to `.tmp`, then renames.
  - `pub fn path(debug: bool) -> PathBuf`
- **`files.rs`:**
  - `pub struct LocalTime { pub year: u16, pub month: u16, pub day: u16, pub hour: u16, pub minute: u16, pub second: u16 }`, with `now()` (`GetLocalTime`).
  - `pub fn screenshot_file_name(t: &LocalTime) -> String`
  - `pub fn unique_path(folder: &Path, file_name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf`

- [ ] **Step 1: Write the failing tests:**

```rust
// links
#[test] fn parses_hosts() { assert_eq!(parse_link("cropmark://area"), Some(LinkAction::Run(Command::Area))); assert_eq!(parse_link("CROPMARK://Last-Area/"), Some(LinkAction::Run(Command::LastArea))); assert_eq!(parse_link("cropmark://fullscreen?x=1"), Some(LinkAction::Run(Command::FullScreen))); assert_eq!(parse_link("cropmark://settings"), Some(LinkAction::Settings)); assert_eq!(parse_link("cropmark://nope"), Some(LinkAction::Unknown("nope".into()))); assert_eq!(parse_link("https://example.com"), None); }
// shortcuts
#[test] fn ctrl_shift_2() { let s = Shortcut{vk:0x32, mods:MOD_CONTROL|MOD_SHIFT}; assert!(s.is_valid()); assert_eq!(s.display(), "Ctrl+Shift+2"); }
#[test] fn win_first() { assert_eq!(Shortcut{vk:0x53, mods:MOD_WIN|MOD_SHIFT}.display(), "Win+Shift+S"); }
#[test] fn shift_letter_is_invalid() { assert!(!Shortcut{vk:0x41, mods:MOD_SHIFT}.is_valid()); }
#[test] fn f_keys_and_print_screen_may_stand_alone() { assert!(Shortcut{vk:0x74, mods:0}.is_valid()); assert!(Shortcut{vk:0x2C, mods:0}.is_valid()); assert_eq!(Shortcut{vk:0x2C, mods:0}.display(), "Print Screen"); }
#[test] fn missing_snipping_value_counts_as_on() { assert!(snipping_owns_print_screen(None)); assert!(snipping_owns_print_screen(Some(1))); assert!(!snipping_owns_print_screen(Some(0))); }
// settings
#[test] fn defaults_match_mac_order() { let s = Settings::default(); assert_eq!(s.shortcut(Command::FullScreen), Some(Shortcut{vk:0x31, mods:6})); assert_eq!(s.shortcut(Command::LastArea), Some(Shortcut{vk:0x35, mods:6})); }
#[test] fn setting_a_taken_combo_moves_it() { let mut s = Settings::default(); s.set_shortcut(Command::Area, Some(Shortcut{vk:0x31, mods:6})); assert_eq!(s.shortcut(Command::FullScreen), None); }
#[test] fn removed_shortcut_stays_removed_after_reload() { let dir = tempdir(); let mut s = Settings::default(); s.set_shortcut(Command::Text, None); s.save(&dir.join("s.json")).unwrap(); assert_eq!(Settings::load(&dir.join("s.json")).shortcut(Command::Text), None); }
#[test] fn json_uses_mac_style_names() { let mut s = Settings::default(); s.after_capture = AfterCapture::CopyAndSave; let j = serde_json::to_string(&s).unwrap(); assert!(j.contains("\"afterCapture\":\"copyAndSave\"")); }
#[test] fn corrupt_file_gives_defaults_and_keeps_a_copy() { let p = tempdir().join("s.json"); fs::write(&p, "{nope").unwrap(); assert_eq!(Settings::load(&p), Settings::default()); assert!(p.with_extension("json.bad").exists()); }
// files
#[test] fn file_name_format() { assert_eq!(screenshot_file_name(&LocalTime{year:2026,month:11,day:30,hour:21,minute:5,second:9}), "Screenshot 2026-11-30 at 21.05.09.png"); }
#[test] fn numbering_skips_taken_names() { let taken = ["X.png", "X 2.png"]; let p = unique_path(Path::new("C:\\f"), "X.png", |p| taken.iter().any(|t| p.ends_with(t))); assert!(p.ends_with("X 3.png")); }
```

(`tempdir()` is a test helper: a fresh folder under `%TEMP%\cropmark-tests\`.)

- [ ] **Step 2: Run** `cargo test --lib`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement** the files above.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit:** "Windows: commands, links, shortcuts and settings".

### Task 7: Screen capture and window list

**Files:**
- Create: `windows/src/capture/mod.rs`, `windows/src/capture/screen.rs`, `windows/src/capture/windows_list.rs`
- Modify: `windows/src/debug.rs`

**Interfaces:**
- **`screen.rs`:**
  - `pub struct MonitorInfo { pub handle: isize, pub device: String, pub rect: PixelRect, pub work: PixelRect, pub scale: f32 }`. `rect` and `work` are in virtual-screen physical pixels, and `scale` is `GetDpiForMonitor(MDT_EFFECTIVE_DPI) / 96`.
  - `pub fn monitors() -> Vec<MonitorInfo>`
  - `pub fn monitor_under_cursor(monitors: &[MonitorInfo]) -> usize`
  - `pub fn capture_rect(rect: PixelRect) -> Result<RgbaImage, String>`: `BitBlt(SRCCOPY | CAPTUREBLT)` from `GetDC(None)` into a top-down 32-bpp DIB section, converted BGRA → RGBA with alpha 255.
  - `pub struct MonitorShot { pub monitor: MonitorInfo, pub image: RgbaImage }`
  - `pub fn capture_all() -> Vec<MonitorShot>`
- **`windows_list.rs`:**
  - `pub struct WindowRect { pub rect: PixelRect, pub title: String }`
  - `pub fn visible_windows(own_pid: u32) -> Vec<WindowRect>`: front to back with `EnumWindows`. It keeps windows that are visible, not iconic, not cloaked (`DWMWA_CLOAKED`), not owned by `own_pid` and not `WS_EX_TOOLWINDOW` without a title. The rect is `DWMWA_EXTENDED_FRAME_BOUNDS`.
  - `pub fn rects_for_monitor(windows: &[WindowRect], monitor: PixelRect) -> Vec<PixelRect>`: translated to monitor-local coordinates, clipped, and dropped when narrower or shorter than 20 px. Order is kept.

- [ ] **Step 1: Write the failing tests** (pure):

```rust
#[test] fn rects_are_clipped_and_small_ones_dropped() { let w = vec![wr(-50,10,200,100), wr(100,100,15,300), wr(1900,1000,100,100)]; let r = rects_for_monitor(&w, PixelRect{x:0,y:0,w:1920,h:1080}); assert_eq!(r, vec![PixelRect{x:0,y:10,w:150,h:100}, PixelRect{x:1900,y:1000,w:20,h:80}]); }
#[test] fn rects_are_physical_at_125_percent() { let w = vec![wr(2660,140,1000,800)]; let r = rects_for_monitor(&w, PixelRect{x:2560,y:0,w:3200,h:1800}); assert_eq!(r, vec![PixelRect{x:100,y:140,w:1000,h:800}]); }
```

- [ ] **Step 2: Run** `cargo test --lib capture`. Expected: FAIL.
- [ ] **Step 3: Implement** `screen.rs` and `windows_list.rs`. Add `--debug-grab [--rect x,y,w,h] --out shot.png` to `debug.rs`.
  - Without `--rect`, it grabs the monitor under the pointer.
  - It prints one `MONITOR device x,y,w,h scale` line per monitor and `WINDOWS n`.
- [ ] **Step 4: Check it.**
  - Run the tests: PASS.
  - Run `cargo run --release -- --debug-grab --out %TEMP%\grab.png`. It prints `MONITOR \\.\DISPLAY1 0,0,2560,1440 1.25` and `grab.png` is the full screen at 2560×1440.
- [ ] **Step 5: Commit:** "Windows: screen capture and window list".

### Task 8: Copy Text: OCR in English and Chinese, QR codes

**Files:**
- Create: `windows/src/capture/reading_order.rs`, `windows/src/capture/ocr.rs`, `windows/src/capture/qr.rs`
- Modify: `windows/src/debug.rs`

**Interfaces:**
- **`reading_order.rs`:**
  - `pub struct Piece { pub rect: egui::Rect, pub text: String }`
  - `pub fn arrange(pieces: Vec<Piece>) -> String`: the Mac rule with top-left coordinates.
    - Sort by center y, ascending.
    - A piece joins the current line if `|anchor.cy − p.cy| < min(anchor.h, p.h) × 0.5`, where the anchor is that line's first piece.
    - Sort each line by min x and join with two spaces. Join lines with `\n`.
  - `pub fn join_cjk(text: &str) -> String`: removes a space whose neighbours are both CJK (ideographs U+3400–9FFF, U+F900–FAFF, punctuation U+3000–303F, U+FF00–FFEF).
  - `pub fn cjk_ratio(text: &str) -> f32`: CJK ideographs ÷ non-space characters.
  - `pub fn choose(english: Option<String>, chinese: Option<String>) -> String`: Chinese if `cjk_ratio(chinese) >= 0.10`, else English. Whichever exists if one is missing; `""` if both are.
- **`ocr.rs`:**
  - `pub struct TextResult { pub text: String, pub codes: Vec<String> }`
  - `pub fn recognize(image: &RgbaImage) -> TextResult`: blocking, and called on a worker thread.
    - It calls `RoInitialize(RO_INIT_MULTITHREADED)` once per thread.
    - It builds `OcrEngine::TryCreateFromLanguage` for `en-US` and `zh-Hans-CN`.
    - If needed, it scales the image down to `OcrEngine::MaxImageDimension`.
    - It makes a `SoftwareBitmap::CreateCopyFromBuffer(.., Bgra8, w, h, Premultiplied)` from a `CryptographicBuffer::CreateFromByteArray`.
    - It runs both engines on two threads and turns each `OcrLine` into a `Piece` (union of word rects, scaled back; text = `join_cjk(line.Text)`).
    - Then `choose(arrange(en), arrange(zh))`, with `codes = qr::read_codes(image)`.
- **`qr.rs`:** `pub fn read_codes(image: &RgbaImage) -> Vec<String>`: rqrr on luma, de-duplicated, in order.

- [ ] **Step 1: Write the failing tests:**

```rust
// reading_order (pure)
#[test] fn same_line_joins_left_to_right_with_two_spaces() { assert_eq!(arrange(vec![p(200,10,80,20,"world"), p(10,12,80,20,"Hello")]), "Hello  world"); }
#[test] fn lines_go_top_to_bottom() { assert_eq!(arrange(vec![p(10,60,80,20,"two"), p(10,10,80,20,"one")]), "one\ntwo"); }
#[test] fn cjk_spaces_removed_latin_kept() { assert_eq!(join_cjk("你 好 ， 世 界 Hello World"), "你好，世界 Hello World"); }
#[test] fn chinese_wins_at_ten_percent() { assert_eq!(choose(Some("abc".into()), Some("你abcdefghi".into())), "你abcdefghi"); assert_eq!(choose(Some("Hello".into()), Some("He11o".into())), "Hello"); }
// ocr (integration, real engines on this PC)
#[test] fn reads_english() { let img = text_image("Hello Cropmark 2026", 48.0); assert!(recognize(&img).text.contains("Hello Cropmark 2026")); }
#[test] fn reads_chinese() { let img = text_image("你好世界", 48.0); assert!(recognize(&img).text.contains("你好世界")); }
#[test] fn reads_qr() { let img = qr_image("https://example.com/cropmark"); assert_eq!(read_codes(&img), vec!["https://example.com/cropmark".to_string()]); }
#[test] fn blank_image_has_no_text() { let r = recognize(&white(400,200)); assert!(r.text.trim().is_empty() && r.codes.is_empty()); }
```

(`text_image` draws black text on white with the Task 4 `Renderer` and a text annotation. `qr_image` uses the `qrcode` dev-dependency, with 8 px modules and a 4-module margin.)

- [ ] **Step 2: Run** `cargo test --lib capture::`. Expected: FAIL.
- [ ] **Step 3: Implement** the three files. Add `--debug-ocr img.png` to `debug.rs`; it prints `TEXT:` and the text, then one `CODE: …` line per code.
- [ ] **Step 4: Run the tests.** Expected: PASS.
- [ ] **Step 5: Commit:** "Windows: OCR in English and Chinese, QR codes".

### Task 9: Window host, egui theme, brand drawing

This is the riskiest task. Before building on it, prove it works: real windows, real exclusion from capture, and a measured show time.

**Files:**
- Create: `windows/src/app/host.rs`, `windows/src/app/events.rs`, `windows/src/ui/theme.rs`, `windows/src/ui/brand.rs`, `windows/src/ui/exclude.rs`
- Modify: `windows/src/debug.rs`

**Interfaces:**
- **`events.rs`:** `pub enum AppEvent { … }`. Every later task adds its variants here. This task adds `Wake`, `CloseWindow(WindowId)` and `Repaint(WindowId)`.
- **`exclude.rs`:**
  - `pub fn set_show_in_captures(on: bool)` (a process-wide flag)
  - `pub fn exclude_from_capture(hwnd: HWND)`: does nothing when the flag is on.
- **`theme.rs`:**
  - `pub const ICON_FAMILY: &str = "icons";`
  - `pub fn install(ctx: &egui::Context)`: font bytes are read once into a `OnceLock<&'static [u8]>`. Proportional = SegUIVar, segoeui, msyh. Monospace keeps egui's default, then msyh. The `icons` family = SegoeIcons.
    - Visuals follow `system_dark_mode()`.
    - The selection and slider color is `MAGENTA`.
    - Corner radius 6.
  - `pub fn icon(glyph: char, size: f32) -> egui::RichText`
  - `pub fn system_dark_mode() -> bool`: `HKCU\…\Themes\Personalize\AppsUseLightTheme == 0`.
- **`brand.rs`:**
  - `pub const MAGENTA: Color32`
  - `pub fn crop_marks_segments(rect: Rect, length: f32, gap: f32) -> [(Pos2, Pos2); 8]`: a port of `CropMarks.path`.
  - `pub fn paint_crop_marks(p: &egui::Painter, rect: Rect, color: Color32, width: f32, length: f32, gap: f32)`: a halo of black at 45% and width+2, then the color.
  - `pub fn crop_marks_path(rect: tiny_skia::Rect, length: f32, gap: f32) -> tiny_skia::Path`
  - `pub fn paint_hud_label(p: &egui::Painter, text: &str, center: Pos2, keep_inside: Rect)`: a dark capsule with white text in tabular digits.
- **`host.rs`:**

  ```rust
  pub struct AppCtx<'a> { pub window: WindowId, pub settings: &'a mut Settings, pub events: &'a mut Vec<AppEvent>, pub fonts: &'static Fonts }
  pub trait UiWindow {
      fn ui(&mut self, ctx: &egui::Context, app: &mut AppCtx);
      fn raw_event(&mut self, _e: &winit::event::WindowEvent, _app: &mut AppCtx) -> bool { false } // true = consumed, egui never sees it
      fn close_requested(&mut self, _app: &mut AppCtx) -> bool { true }                            // false = stay open
  }
  pub enum WindowKind { Normal { min_size: (u32, u32) }, Overlay, Panel }   // Overlay/Panel: borderless, topmost, WS_EX_TOOLWINDOW, skip taskbar
  pub struct WindowSpec { pub title: String, pub rect: PixelRect /* outer, physical */, pub kind: WindowKind, pub focus: bool }
  pub struct Host { /* Option<Gpu>, HashMap<WindowId, Hosted> */ }
  impl Host {
      pub fn new() -> Self;
      pub fn open(&mut self, el: &ActiveEventLoop, spec: WindowSpec, content: Box<dyn UiWindow>) -> WindowId;
      pub fn close(&mut self, id: WindowId);
      pub fn is_open(&self, id: WindowId) -> bool;
      pub fn winit(&self, id: WindowId) -> Option<&winit::window::Window>;
      pub fn hwnd(&self, id: WindowId) -> Option<HWND>;
      pub fn content_mut<T: UiWindow + 'static>(&mut self, id: WindowId) -> Option<&mut T>;   // via Any
      pub fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, e: WindowEvent, settings: &mut Settings, events: &mut Vec<AppEvent>);
      pub fn next_repaint(&self) -> Option<Instant>;
      pub fn request_repaint(&self, id: WindowId);
  }
  ```

  - **GPU, created on the first `open`:** `wgpu::Instance` with `Backends::DX12`, an adapter with `PowerPreference::LowPower` and `compatible_surface`, and a device with `required_limits: adapter.limits()`.
  - **Per window:**
    - `Arc<Window>`, a `Surface<'static>`, and a surface format from `egui_wgpu::preferred_framebuffer_format`.
    - Present mode `AutoVsync` and alpha `Opaque`.
    - Its own `egui::Context` (with `theme::install`), `egui_winit::State::new(ctx, ViewportId::ROOT, el, Some(scale), None, Some(max_texture_side))` and `egui_wgpu::Renderer::new(&device, format, RendererOptions::default())`.
  - **Repaints:** `ctx.set_request_repaint_callback` records each window's next repaint `Instant`. `App::about_to_wait` (Task 12; the harness's own loop in this task) uses `ControlFlow::WaitUntil(min)`.
  - **Creating a window:** windows start hidden (`with_visible(false)`). After the first frame is presented, call `set_visible(true)`, and `focus_window()` if `spec.focus`. Right after creation:
    - `exclude_from_capture(hwnd)`
    - for Overlay and Panel, also add `WS_EX_TOOLWINDOW` with `SetWindowLongPtrW(GWL_EXSTYLE)`.
  - **Events:** `raw_event` runs first. If it doesn't consume the event, it goes to `egui_winit::State::on_window_event`. `CloseRequested` asks `close_requested`. `Resized` reconfigures the surface.
  - **The input method** is left to `egui_winit::State::handle_platform_output`. It switches IME on only while egui reports `ime.is_some()`, which happens only when a text field has focus.

- [ ] **Step 1: Write the failing tests** (pure):

```rust
#[test] fn crop_marks_continue_the_edges() { let s = crop_marks_segments(Rect::from_min_size(pos2(10.,10.), vec2(20.,20.)), 16.0, 5.0); assert!(s.contains(&(pos2(5.,10.), pos2(-11.,10.)))); assert!(s.contains(&(pos2(30.,35.), pos2(30.,51.)))); }
```

- [ ] **Step 2: Run** `cargo test --lib ui::brand`. Expected: FAIL.
- [ ] **Step 3: Implement** the files above. Add `--debug-hello` to `debug.rs`.
  - It runs a minimal winit loop (its own `ApplicationHandler`) that opens a Normal window (640×400, a label, a text field, an `icon()` row of the 12 tool glyphs, a magenta button) and an Overlay-kind window (400×300 at 100,100, filled magenta).
  - For each window it prints `WINDOW x,y,w,h <kind> "<title>"`, plus `SHOWN_MS n` from `open()` to visible.
  - It closes after `--quit-after N` seconds.
- [ ] **Step 4: Check it visually.** Run `cargo run --release -- --debug-hello --show-in-captures --quit-after 6` in the background. Meanwhile run `cargo run --release -- --debug-grab --rect <the printed WINDOW rect> --out %TEMP%\hello.png`, and look at `hello.png`. Expected:
  - Segoe UI text, Windows 11 icons, and a magenta button.
  - It's crisp at 125%.
- [ ] **Step 5: Check the exclusion.** Run the same without `--show-in-captures` and grab the Overlay window's rect. `hello.png` must show whatever is behind it, not magenta. Add `--debug-exclusion` to `debug.rs`, which automates this: it opens the magenta Overlay window, grabs its rect, and prints `EXCLUDED OK` if under 1% of the pixels are `#E0218A`, else `EXCLUDED FAIL`. Expected: `EXCLUDED OK`.
- [ ] **Step 6: Record the result.** Note `SHOWN_MS` in the commit message. If it's over 150 ms for the Overlay, Task 13 must keep its overlay windows alive and hidden between captures.
- [ ] **Step 7: Commit:** "Windows: egui window host, theme and brand drawing".

### Task 10: Layered windows and toasts

**Files:**
- Create: `windows/src/ui/layered.rs`, `windows/src/ui/toast.rs`
- Modify: `windows/src/app/events.rs`, `windows/src/debug.rs`

**Interfaces:**
- **`layered.rs`:**
  - `pub enum LayeredInput { Down { x: i32, y: i32 }, DoubleClick { x: i32, y: i32 }, Move { x: i32, y: i32 }, Leave, Wheel { notches: f32, x: i32, y: i32 }, RightClick { x: i32, y: i32 }, Key { vk: u16 }, Timer }`
  - `pub struct LayeredWindow`:
    - `pub fn new(id: u32, rect: PixelRect, click_through: bool, proxy: EventLoopProxy<AppEvent>) -> LayeredWindow`
      - It registers the class `CropmarkLayered` once, with `CS_DBLCLKS`.
      - The window is `WS_POPUP` with `WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`, plus `WS_EX_TRANSPARENT | WS_EX_NOACTIVATE` when `click_through`.
      - It's excluded from capture.
      - Its wndproc sends `AppEvent::Layered { id, input }`.
    - `pub fn update(&self, pixmap: &tiny_skia::Pixmap, at: (i32, i32), opacity: u8)`: `UpdateLayeredWindow` with a premultiplied BGRA top-down DIB section, `AC_SRC_ALPHA` and `SourceConstantAlpha = opacity`.
    - `show(&self, activate: bool)`, `hide(&self)`, `hwnd()`, `set_timer(ms)`, `kill_timer()`
    - `begin_move(&self)`: `ReleaseCapture` + `SendMessageW(WM_NCLBUTTONDOWN, HTCAPTION)`.
    - `Drop` destroys the window.
- **Events:** `AppEvent::Layered { id: u32, input: LayeredInput }`.
- **`toast.rs`:**
  - `pub struct ToastContent { pub title: String, pub detail: Option<String>, pub glyph: char, pub duration: Duration }`, with a constructor `ToastContent::new(title, glyph)` (1.8 s) and `.detail(..)`, `.duration(..)` builders.
  - `pub fn render_toast(c: &ToastContent, scale: f32, fonts: &Fonts) -> tiny_skia::Pixmap`
    - A capsule (radius = height/2) filled `rgba(32,32,32,0.92)` with a 1 px `rgba(255,255,255,0.12)` edge and a 12 px soft shadow.
    - A magenta glyph at 18 px, the title Semibold 14 px in white, and the detail Regular 12 px at 70% white. All sizes × `scale`.
  - `pub struct Toasts`:
    - `pub fn show(&mut self, c: ToastContent, monitor: &MonitorInfo, proxy: &EventLoopProxy<AppEvent>)`: replaces any current toast. It's horizontally centred on `monitor.work`, with its top at `work.y + 36 × scale`.
    - `pub fn on_timer(&mut self, now: Instant)`: fades in over 0.15 s, holds for `duration`, fades out over 0.3 s, then destroys the window. The timer runs every 16 ms while fading.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn toast_corners_are_transparent_and_middle_opaque() { let p = render_toast(&ToastContent::new("Copied screenshot", '\u{E8C8}'), 1.25, Fonts::shared()); assert_eq!(p.pixel(0,0).unwrap().alpha(), 0); assert!(p.pixel(p.width()/2, p.height()/2).unwrap().alpha() > 200); }
#[test] fn detail_makes_toast_taller() { let a = render_toast(&ToastContent::new("No text found", 'x'), 1.0, Fonts::shared()); let b = render_toast(&ToastContent::new("No text found", 'x').detail("Try selecting a larger area"), 1.0, Fonts::shared()); assert!(b.height() > a.height()); }
```

- [ ] **Step 2: Run** `cargo test --lib ui::toast`. Expected: FAIL.
- [ ] **Step 3: Implement** both files. Add `--debug-toast` (a sample toast with detail, as in `DebugHarness`) to `debug.rs`. Extend `--debug-exclusion` to also show a magenta layered window and check it.
- [ ] **Step 4: Check it.**
  - Run the tests: PASS.
  - With `--debug-toast --show-in-captures --quit-after 4`, grab its `WINDOW` rect. The capsule has anti-aliased rounded ends over the desktop, with no black box behind it.
  - `--debug-exclusion` prints `EXCLUDED OK` for both windows.
- [ ] **Step 5: Commit:** "Windows: layered windows and toasts".

### Task 11: PNG, saving, clipboard, shutter sound

**Files:**
- Create: `windows/src/ui/png.rs`, `windows/src/ui/clipboard.rs`, `windows/src/ui/sound.rs`

**Interfaces:**
- **`png.rs`:**
  - `pub fn encode_png(image: &RgbaImage, scale: f32) -> Vec<u8>`: the png crate, RGBA8, with `pHYs` = `round(96 × scale / 0.0254)` pixels per metre.
  - `pub fn write_png(image, scale, path: &Path) -> io::Result<()>`
  - `pub fn save_png(image, scale, folder: &Path) -> io::Result<PathBuf>`: creates the folder, then `unique_path(folder, &screenshot_file_name(&LocalTime::now()), Path::exists)`.
  - `pub fn temp_png(image, scale) -> io::Result<PathBuf>`: saves under `%TEMP%\Cropmark\`.
- **`clipboard.rs`:**
  - `pub fn copy_image(image: &RgbaImage, scale: f32) -> Result<(), String>`: `OpenClipboard` (5 tries, 20 ms apart), `EmptyClipboard`, then the registered format `"PNG"` (from `encode_png`) and `CF_DIBV5` (BI_BITFIELDS, 32 bpp, bottom-up, sRGB).
  - `pub fn copy_text(text: &str) -> Result<(), String>`: `CF_UNICODETEXT`.
- **`sound.rs`:**
  - `pub fn shutter_wav() -> Vec<u8>`: 44.1 kHz mono 16-bit, 120 ms long. Two noise bursts start at 0 ms and 45 ms. Each is white noise through a one-pole low-pass (a = 0.35), with exponential decay τ = 6 ms and peak amplitude 0.5. A fixed seed makes the bytes repeatable.
  - `pub fn play_shutter()`: `PlaySoundW(ptr, None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT)` from a `static OnceLock<Vec<u8>>`.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn png_carries_dpi() { let bytes = encode_png(&solid(10,10), 1.25); let info = png_info(&bytes); assert_eq!(info.pixel_dims.unwrap().xppu, 4724); let bytes = encode_png(&solid(10,10), 1.0); assert_eq!(png_info(&bytes).pixel_dims.unwrap().xppu, 3780); }
#[test] fn png_round_trips_pixels() { let img = gradient(37,23); assert_eq!(image::load_from_memory(&encode_png(&img,1.0)).unwrap().to_rgba8(), img); }
#[test] fn save_never_overwrites() { let d = tempdir(); let a = save_png(&solid(4,4),1.0,&d).unwrap(); let b = save_png(&solid(4,4),1.0,&d).unwrap(); assert_ne!(a, b); assert!(a.exists() && b.exists()); }
#[test] fn shutter_is_a_valid_wav() { let w = shutter_wav(); assert_eq!(&w[0..4], b"RIFF"); assert_eq!(&w[8..12], b"WAVE"); assert_eq!(w.len(), 44 + 5292 * 2); assert_eq!(shutter_wav(), w); }
#[test] #[ignore = "uses the real clipboard"] fn clipboard_round_trip() { copy_image(&gradient(20,10),1.0).unwrap(); assert!(clipboard_has_format("PNG") && clipboard_has_format_id(CF_DIBV5)); }
```

- [ ] **Step 2: Run** `cargo test --lib ui::`. Expected: FAIL.
- [ ] **Step 3: Implement** the three files.
- [ ] **Step 4: Check it.**
  - Run `cargo test --lib ui::`: PASS.
  - Run the ignored test once by hand (`cargo test --lib clipboard_round_trip -- --ignored`), then paste into Paint. The image appears.
- [ ] **Step 5: Commit:** "Windows: PNG export, clipboard and shutter sound".

### Task 12: App shell: single instance, hot keys, tray, links, full-screen capture

**Files:**
- Create: `windows/src/app/scheduler.rs`, `windows/src/app/instance.rs`, `windows/src/app/hotkeys.rs`, `windows/src/app/registry.rs`, `windows/src/app/tray.rs`, `windows/src/capture/controller.rs`
- Modify: `windows/src/app/mod.rs`, `windows/src/app/events.rs`, `windows/src/lib.rs`

**Interfaces:**
- **New `AppEvent` variants:**
  - `Run { command: Command, delay: Duration, countdown: u32 }`
  - `Link(String)`, `AlreadyRunning`, `HotKey(i32)`
  - `Menu(tray_icon::menu::MenuId)`
  - `ThemeChanged`, `OpenSettings`, `OpenAbout`, `CloseAllPins`, `Quit`
  - `Toast(ToastContent)`, `Deliver(Screenshot)`
- **`scheduler.rs`:** `pub struct Scheduler<T>`, with `new()`, `add(&mut self, at: Instant, item: T)`, `pop_due(&mut self, now: Instant) -> Vec<T>` (in time order), `next(&self) -> Option<Instant>` and `clear()`.
- **`instance.rs`:**
  - `pub enum Instance { Primary(OwnedMutex), Secondary }`
  - `pub fn acquire() -> Instance`: the mutex `Local\Cropmark.SingleInstance`.
  - `pub fn forward_to_primary(link: Option<&str>) -> bool`: finds the window class `CropmarkMessageWindow`, calls `AllowSetForegroundWindow(pid)`, then sends `WM_COPYDATA` (`dwData` 1 = link UTF-16, 2 = already running).
  - `pub struct MessageWindow`, made by `pub fn create_message_window(proxy: EventLoopProxy<AppEvent>) -> MessageWindow`. It's a hidden top-level `WS_EX_TOOLWINDOW` window (not message-only, so it gets broadcasts). Its wndproc maps:
    - `WM_HOTKEY` → `HotKey(id)`
    - `WM_COPYDATA` → `Link` or `AlreadyRunning`
    - `WM_SETTINGCHANGE` with the string "ImmersiveColorSet" → `ThemeChanged`
- **`hotkeys.rs`:** `pub struct HotKeys`, with:
  - `pub fn new(hwnd: HWND) -> Self`
  - `pub fn register_all(&mut self, settings: &Settings) -> Vec<Command>`: returns the commands that failed. It uses `MOD_NOREPEAT`, with id = index + 1.
  - `pub fn unregister_all(&mut self)`, `pub fn command_for(&self, id: i32) -> Option<Command>`
  - `pub fn registered(&self, c: Command) -> bool`
- **`registry.rs`:**
  - `pub fn register_link_protocol(exe: &Path) -> io::Result<()>`
  - `pub fn launch_at_login() -> bool`, `pub fn set_launch_at_login(exe: &Path, on: bool) -> io::Result<()>`
  - `pub fn print_screen_setting() -> Option<u32>`
  - `pub fn taskbar_is_light() -> bool`
  - Each wraps a private version that takes a root subkey, so tests can use `Software\CropmarkTest`.
- **`tray.rs`:**
  - `pub fn tray_icon_rgba(size: u32, light_taskbar: bool) -> Vec<u8>`: the crop marks around a print, as in `Brand.menuBarImage`, scaled from its 18 px design. Black on a light taskbar, white on a dark one.
  - `pub enum TrayAction { Run(Command), Delayed(Command, u32), CloseAllPins, Settings, About, Quit }`
  - `pub struct Tray`:
    - `pub fn new(registered: &dyn Fn(Command) -> Option<Shortcut>) -> Tray`
    - `pub fn rebuild_menu(&mut self, registered: &dyn Fn(Command) -> Option<Shortcut>)`: the label is `"<title>\t<shortcut.display()>"` only when the shortcut is registered.
    - `pub fn set_light_taskbar(&mut self, light: bool)`
    - `pub fn action(&self, id: &MenuId) -> Option<TrayAction>`
  - The tray uses `with_menu_on_left_click(true)`. The menu order is as on the Mac: the five commands; Delayed Capture ▸ (Area in 3 / 10 Seconds, Full Screen in 3 / 10 Seconds); separator; Close All Pins; separator; Settings…; About Cropmark; Quit Cropmark.
- **`controller.rs`** (pure):
  - `pub struct LastArea { pub device: String, pub monitor_size: (u32, u32), pub rect: PixelRect }`
  - `pub fn last_area_target(last: &LastArea, monitors: &[MonitorInfo]) -> Option<(usize, PixelRect)>`: `None` if the device is gone or its size changed.
  - `pub struct Delivery { pub editor: bool, pub copy: bool, pub save: bool, pub pin: bool }`, `pub fn delivery_for(a: AfterCapture) -> Delivery`
  - `#[derive(Default)] pub struct Busy { pub overlay: bool, pub scrolling: bool, pub countdown: bool }`, with `pub fn any(&self) -> bool`.
- **`app/mod.rs`:**
  - `pub fn run(args: &[String]) -> i32`:
    - `acquire()`. A secondary instance forwards (`args[1]` if it starts with `cropmark:`) and exits 0.
    - Then `register_link_protocol(current_exe)`, create the event loop with the `AppEvent` user event, `OleInitialize`, then `create_message_window`, `HotKeys::register_all`, `Tray::new`.
    - If `args[1]` is a link, queue `Link(args[1])`.
  - `pub struct App` implements `ApplicationHandler<AppEvent>`. It owns the `Host`, `Settings`, `HotKeys`, `Tray`, `Toasts`, `Scheduler<AppEvent>`, `Busy`, `Option<LastArea>`, the unavailable-command list and the proxy. `about_to_wait` fires due scheduler items and sets `WaitUntil(min(host.next_repaint, scheduler.next))`.
  - **Starting a command** (Mac `CaptureController.start`):
    - Ignore it if `busy.any()`.
    - Menu commands use `delay = 200 ms`.
    - A countdown shows "Capturing in N…" each second for 0.8 s, then runs.
  - **In this task**, `FullScreen` grabs the monitor under the pointer and sends `Deliver(Screenshot { image, scale })`. `Area`, `Text`, `Scrolling` and `LastArea` show a toast "Not built yet" until Tasks 13 and 17.
  - **`Deliver`:** play the shutter if `play_sound`, then follow `delivery_for`, with the Mac's toasts.
    - `Copy` → "Copied screenshot".
    - `Save` → "Saved to <folder name>"; on error "Couldn't save the screenshot" with the error as detail.
    - `CopyAndSave` → "Copied and saved".
    - **For now**, `Editor` and `Pin` act as `Copy`. Tasks 14 and 16 replace them.
  - **Links:** `parse_link`. `Unknown` → toast "Unknown Cropmark link" with the link as detail.
  - **Already running:** toast "Cropmark is already running".
  - **Theme change:** `tray.set_light_taskbar`.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn scheduler_pops_due_in_order() { let t0 = Instant::now(); let mut s = Scheduler::new(); s.add(t0 + ms(30), 'b'); s.add(t0 + ms(10), 'a'); assert_eq!(s.pop_due(t0 + ms(20)), vec!['a']); assert_eq!(s.next(), Some(t0 + ms(30))); }
#[test] fn last_area_falls_back_when_monitor_changes() { let la = LastArea{device:"\\\\.\\DISPLAY1".into(), monitor_size:(2560,1440), rect:PixelRect{x:10,y:10,w:100,h:100}}; assert!(last_area_target(&la, &[mon("\\\\.\\DISPLAY1",2560,1440)]).is_some()); assert!(last_area_target(&la, &[mon("\\\\.\\DISPLAY1",1920,1080)]).is_none()); assert!(last_area_target(&la, &[mon("\\\\.\\DISPLAY2",2560,1440)]).is_none()); }
#[test] fn delivery_matches_setting() { let d = delivery_for(AfterCapture::CopyAndSave); assert!(d.copy && d.save && !d.editor && !d.pin); }
#[test] fn start_ignored_while_busy() { assert!(Busy{overlay:true, scrolling:false, countdown:false}.any()); assert!(!Busy::default().any()); }
#[test] fn tray_icon_is_drawn_in_taskbar_color() { let px = tray_icon_rgba(32, true); assert!(px.chunks(4).any(|c| c == [0,0,0,255])); assert!(!px.chunks(4).any(|c| c[0] > 200 && c[3] > 200)); }
#[test] fn registry_round_trip() { set_run_value_in(TEST_ROOT, Path::new("C:\\x\\Cropmark.exe"), true).unwrap(); assert!(run_value_exists_in(TEST_ROOT)); set_run_value_in(TEST_ROOT, Path::new("C:\\x\\Cropmark.exe"), false).unwrap(); assert!(!run_value_exists_in(TEST_ROOT)); delete_test_root(); }
#[test] fn second_registration_reports_unavailable() { let a = message_only_hwnd(); let b = message_only_hwnd(); let s = settings_with(Command::Area, Shortcut{vk:0x7B /*F12*/, mods: MOD_CONTROL|MOD_ALT|MOD_SHIFT|MOD_WIN}); let mut h1 = HotKeys::new(a); let mut h2 = HotKeys::new(b); assert!(!h1.register_all(&s).contains(&Command::Area)); assert!(h2.register_all(&s).contains(&Command::Area)); h1.unregister_all(); }
```

- [ ] **Step 2: Run** `cargo test --lib app:: capture::controller`. Expected: FAIL.
- [ ] **Step 3: Implement** the files above, and `lib.rs` routing to `app::run`.
- [ ] **Step 4: Check the tests.** Run `cargo test --lib`: PASS.
- [ ] **Step 5: Check it by hand.** Run `cargo run --release` (the real app, using real `settings.json`). Expected:
  - The tray icon appears in the taskbar colour, and the menu matches the order above with shortcuts shown.
  - Ctrl+Shift+1 copies the screen, with the shutter sound and a "Copied screenshot" toast. Paste it into Paint.
  - `start cropmark://fullscreen` in a terminal does the same.
  - `start cropmark://bogus` shows "Unknown Cropmark link".
  - Running `Cropmark.exe` a second time shows "Cropmark is already running".
  - Quit from the menu, then run `start cropmark://fullscreen` with no instance running (the cold-start link). It starts, captures and copies.
- [ ] **Step 6: Commit:** "Windows: tray app with hot keys, links and full-screen capture".

### Task 13: Selection overlay; Area, Text and Last Area

**Files:**
- Create: `windows/src/overlay/mod.rs`, `windows/src/overlay/model.rs`, `windows/src/overlay/window.rs`
- Modify: `windows/src/app/mod.rs`, `windows/src/app/events.rs`, `windows/src/debug.rs`

**Interfaces:**
- **`model.rs`:**
  - `pub struct OverlayModel { pub size: (u32, u32), pub windows: Vec<PixelRect>, pub pointer: Option<Pos2>, … }`
  - `new(size, windows)`
  - `pointer_moved(p)`, `press(p)`, `drag(p)`
  - `release(p) -> Option<PixelRect>`: a drag of ≥ 3 px gives that rect, rounded outward and clipped to the monitor. A smaller drag gives the window that was under the press point, or `None`, in which case the overlay stays open.
  - `hovered_window() -> Option<PixelRect>` (the first window containing the pointer)
  - `highlight() -> Option<Rect>` (the drag rect while dragging, else the hovered window)
  - `dragging() -> bool`
- **`window.rs`:** `pub struct OverlayWindow`, which implements `UiWindow`.
  - `pub fn new(monitor_index: usize, shot: Arc<RgbaImage>, model: OverlayModel, scale: f32) -> Self`
  - Its texture uses `TextureOptions { magnification: Nearest, minification: Linear, .. }`.
  - **Drawing**, ported from `SelectionOverlay.swift`:
    - the backdrop
    - dimming with black at 0.38, with a hole for the highlight
    - a magenta 0.07 tint on a hovered window
    - a white 0.75 hairline edge
    - `paint_crop_marks`
    - a HUD size label "W × H"
    - the magnifier: 15×15 cells at 8 px × scale, as a circle. The circle is a textured triangle-fan mesh sampling the backdrop texture with `Nearest`, with grid lines, the center cell outlined, and a 45% black shadow ring. Below it, a capsule with a color dot, `#RRGGBB` and `x, y`.
    - the hint bar along the bottom: keycaps "Drag" Area · "Click" Window · "C" Copy color · "Esc" Cancel. It's hidden while dragging.
  - **Cursor:** crosshair.
  - **Input:**
    - mouse → model
    - right-click or Esc → `OverlayDone { monitor, outcome: Cancelled }`
    - C → `ColorPicked(hex)`
- **`AppEvent` additions:** `OverlayDone { monitor: usize, outcome: OverlayOutcome }` with `pub enum OverlayOutcome { Selected(PixelRect), Cancelled, ColorPicked(String) }`, and `CopyText(Screenshot)`, `OcrDone(TextResult)`.
- **`App` flow for Area, Text, Scrolling and LastArea:**
  - `capture_all()` plus `visible_windows(own pid)`.
  - One `OverlayWindow` per monitor (`WindowKind::Overlay`, `rect = monitor.rect`, `focus` = the monitor under the pointer).
  - `busy.overlay = true`.
- **When the overlay finishes**, the first `OverlayDone` closes all overlays and clears `busy.overlay`.
  - **Selected:**
    - Crop that monitor's shot.
    - Store `LastArea { device, monitor_size, rect }`.
    - Then: Area → `Deliver`; Text → `CopyText`; Scrolling → toast "Not built yet" until Task 17.
  - **Color picked:** copy the hex, toast "Copied #RRGGBB".
- **`CopyText`:** spawn a thread running `recognize`, then send `OcrDone`.
  - Codes found → copy them joined with `\n`, toast "Copied QR code" or "Copied N codes".
  - Else text → copy it, toast "Copied text (N line[s])".
  - Else toast "No text found" with detail "Try selecting a larger area".
- **LastArea:** use `last_area_target`, crop with no overlay, then `Deliver`. If there's no target, fall back to Area.
- **Overlay speed:** if Task 9 recorded `SHOWN_MS` > 150, keep one hidden `OverlayWindow` per monitor between captures, and swap in a new texture and model on each capture.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn short_drag_picks_window_under_press() { let mut m = OverlayModel::new((1000,800), vec![r(100,100,300,200)]); m.press(pos2(150.,150.)); m.drag(pos2(152.,151.)); assert_eq!(m.release(pos2(152.,151.)), Some(r(100,100,300,200))); }
#[test] fn three_px_drag_selects_area() { let mut m = OverlayModel::new((1000,800), vec![]); m.press(pos2(10.,10.)); m.drag(pos2(13.,10.)); assert_eq!(m.release(pos2(13.5,20.2)), Some(r(10,10,4,11))); }
#[test] fn click_on_nothing_keeps_overlay_open() { let mut m = OverlayModel::new((1000,800), vec![]); m.press(pos2(5.,5.)); assert_eq!(m.release(pos2(5.,5.)), None); }
#[test] fn topmost_window_wins() { let mut m = OverlayModel::new((1000,800), vec![r(0,0,500,500), r(0,0,900,700)]); m.pointer_moved(pos2(100.,100.)); assert_eq!(m.hovered_window(), Some(r(0,0,500,500))); }
#[test] fn release_returns_physical_pixel_rect() { let mut m = OverlayModel::new((3200,1800), vec![]); m.press(pos2(100.,100.)); m.drag(pos2(1350.,850.)); assert_eq!(m.release(pos2(1350.,850.)), Some(r(100,100,1250,750))); }
#[test] fn drag_is_clipped_to_monitor() { let mut m = OverlayModel::new((1000,800), vec![]); m.press(pos2(900.,700.)); m.drag(pos2(1200.,900.)); assert_eq!(m.release(pos2(1200.,900.)), Some(r(900,700,100,100))); }
```

- [ ] **Step 2: Run** `cargo test --lib overlay`. Expected: FAIL.
- [ ] **Step 3: Implement** the model, the window and the App wiring. Add `--debug-overlay img.png` (an overlay over a given image on the monitor under the pointer) and `--debug-capture area|fullscreen|text` (the real flow, but in the harness, printing `OVERLAY_SHOWN_MS n` and the outcome) to `debug.rs`.
- [ ] **Step 4: Check it.**
  - Run the tests: PASS.
  - Run `--debug-overlay ..\docs\images\editor.png --show-in-captures --quit-after 6`, and grab the area around the printed `MOUSE x,y`. Expected:
    - the dim with a hole
    - the magnifier circle with a sharp pixel grid and the hex capsule
    - the hint bar
    - it looks right at 125%
  - `--debug-capture area` prints `OVERLAY_SHOWN_MS` ≤ 200.
- [ ] **Step 5: Check it in the real app.**
  - Ctrl+Shift+2: drag → copied; click a window → copied exactly that window, with no shadow.
  - Ctrl+Shift+3 over English and over Chinese text → the right text is copied.
  - Ctrl+Shift+5 → the same area again.
  - Press C → the color is copied.
  - Repeat with Microsoft Pinyin as the active keyboard: C and Esc still work.
- [ ] **Step 6: Commit:** "Windows: selection overlay, area, text and last-area capture".

### Task 14: Editor core

**Files:**
- Create: `windows/src/editor/mod.rs`, `view.rs`, `history.rs`, `tiles.rs`, `canvas.rs`, `palette.rs`, `window.rs` (all in `windows/src/editor/`)
- Modify: `windows/src/app/mod.rs`, `windows/src/app/events.rs`, `windows/src/debug.rs`

**Interfaces:**
- **`view.rs`:**
  - `pub enum ZoomMode { Fit, Percent(f32) }`
  - `pub const ZOOM_STEPS: [f32; 16] = [10.,25.,33.,50.,67.,75.,100.,125.,150.,200.,300.,400.,600.,800.,1200.,1600.];`
  - `pub fn fit_zoom(region: Vec2, available: Vec2, padding: f32, reserved_bottom: f32) -> f32`: Mac `fit(to:)` in physical pixels with `pixelScale = 1`.
    - `aw = max(avail.x − 2·pad, 50)`, `ah = max(avail.y − 2·pad − reserved, 50)`
    - `fitW = min(1, aw/region.x)`, `fitBoth = min(fitW, ah/region.y)`
    - The result is `fitW` if `region.y·fitW > 2·ah`, else `fitBoth`.
  - `pub fn next_zoom_step(current_percent: f32, up: bool) -> f32`: the next `ZOOM_STEPS` entry strictly beyond the current one, clamped to 5–1600.
  - `pub struct ViewTransform { pub zoom_px: f32, pub origin: Pos2, pub region: Rect, pub pixels_per_point: f32 }`:
    - `image_to_screen(p: Pos2) -> Pos2` (egui points)
    - `screen_to_image(p: Pos2) -> Pos2` (clamped to the region)
    - `screen_to_image_unclamped(p: Pos2) -> Pos2`
  - Percent = `zoom_px × 100`, and 100% = one image pixel per physical screen pixel.
- **`history.rs`:**
  - `#[derive(Clone, PartialEq, Debug, Default)] pub struct DocState { pub annotations: Vec<Annotation>, pub crop: Option<Rect> }`
  - `#[derive(Default)] pub struct History`, with:
    - `commit(&mut self, current: &mut DocState, next: DocState, action: &str)`
    - `undo(&mut self, current: &mut DocState) -> Option<String>`, `redo(..) -> Option<String>`
    - `can_undo()`, `can_redo()`, `undo_name() -> Option<&str>`
    - `change_count() -> u64`, which goes up on commit, undo and redo
- **`tiles.rs`:**
  - `pub const TILE: u32 = 512;`
  - `pub fn tile_range(image: (u32, u32), area: Rect) -> Vec<(u32, u32)>`
  - `pub struct Tiles`:
    - `new(size)`
    - `refresh(&mut self, ctx: &egui::Context, renderer: &Renderer, anns: &[Annotation], fonts: &Fonts, area: Option<Rect>)`: `None` means all tiles. Each tile is a `TextureHandle` with `magnification: Nearest, minification: Linear, mipmap_mode: Some(Linear)`.
    - `paint(&self, painter: &egui::Painter, view: &ViewTransform)`: only tiles inside the region and on screen.
- **`canvas.rs`:**

  ```rust
  pub enum CanvasKey { Char(char), Delete, Escape, Arrow { dx: f32, dy: f32 }, Smaller, Larger }
  pub enum Dirty { None, Area(Rect), All }
  pub struct Canvas { pub renderer: Renderer, pub scale: f32, pub state: DocState, pub history: History,
                      pub tool: Tool, pub color: Color32, pub size: StrokeSize, pub selected: Option<usize>, pub zoom_mode: ZoomMode, /* draft, draft_crop, move, pen points */ }
  impl Canvas {
      pub fn new(shot: Screenshot, size: StrokeSize) -> Self;
      pub fn region(&self) -> Rect;
      pub fn press(&mut self, p: Pos2, clicks: u32, zoom_px: f32);    // p in image px; Mac mouseDown
      pub fn drag_to(&mut self, p: Pos2, shift: bool, zoom_px: f32);  // Mac mouseDragged (pen adds a point when ≥ 1 screen px from the last)
      pub fn release(&mut self, p: Pos2);                              // Mac mouseUp (crop ≥ 8 px → commit "Crop", tool = Select, zoom_mode = Fit)
      pub fn key(&mut self, k: CanvasKey) -> bool;                     // false = not handled (Escape with nothing selected → window closes)
      pub fn set_tool(&mut self, t: Tool); pub fn set_color(&mut self, c: Color32); pub fn set_size(&mut self, s: StrokeSize); // restyle selection: one commit
      pub fn undo(&mut self); pub fn redo(&mut self);
      pub fn visible_annotations(&self) -> Vec<Annotation>;            // state + draft (minus text being edited)
      pub fn take_dirty(&mut self) -> Dirty;                           // commit/undo/redo/crop → All; draft or move → Area(old ∪ new bounds, padded by 2·line width + 2)
      pub fn render_final(&mut self, fonts: &Fonts) -> RgbaImage;      // commits pending text (Task 15) then renderer.export(state, crop)
  }
  ```

  - Hit tolerance is `6 / zoom_px` image pixels.
  - Nudging is 1 px, or 10 with Shift, in image pixels × `scale`, as on the Mac.
  - The size set on the canvas is written back to `settings.annotation_size` by the window.
- **`palette.rs`:** `pub fn palette(ui: &mut egui::Ui, canvas: &mut Canvas, hint: &mut Option<String>)`.
  - Groups: [Select] · [Arrow, Line, Box, Oval, Pen, Highlight] · [Text, Step] · [Blur, Crop, Ruler].
  - Then the 8 swatches, a custom color (`egui::color_picker::color_edit_button_srgba`), and 4 size dots.
  - The selected tool's background is magenta.
  - Hovering sets `hint` to "Arrow (A)" style text, drawn in a capsule above the palette.
  - The palette is a translucent rounded panel (`rgba(40,40,40,0.85)` dark, `rgba(250,250,250,0.9)` light) centred 16 px above the bottom. `reserved_bottom` = its height + 32.
- **`window.rs`:** `pub struct EditorWindow`, which implements `UiWindow`. `pub fn new(shot: Screenshot, settings: &Settings) -> Self`.
  - **Window size and placement** (Mac `sizeWindow`):
    - natural = image + 40 padding + palette height
    - clamped to at least 640×420 and at most 90% × 85% of the work area of the monitor under the pointer
    - centred on that work area
  - **Toolbar** across the top: Undo · Zoom [−][NN% ▾][+] (the menu has Zoom to Fit, Actual Size, then 25/50/100/200/400%) · Copy Text · Pin · Drag (wired in Task 15) · Save · Copy (magenta, primary).
  - **Canvas:**
    - centred, with scrollbars when larger than the window
    - wheel scrolls, Shift+wheel scrolls sideways, Ctrl+wheel zooms around the pointer
    - zooming keeps the image point under the pointer, or the view's center, in place
  - **Keys:** Ctrl+C, Ctrl+S, Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z, Ctrl + / = / − / 0 / 9, Ctrl+W, plus the canvas keys. Esc goes to `canvas.key`; if that returns false, the window closes.
  - **Copy:** `render_final` → `copy_image`.
    - If `close_editor_after_copy`: toast "Copied screenshot" and close.
    - Else the Copy button reads "Copied" for 1 s.
    - Either way, record the clean change count.
  - **Save:** an rfd `AsyncFileDialog` (the save folder, the default file name, the PNG filter, `set_parent` to this window), run on a worker thread with `pollster::block_on`. It sends `AppEvent::SaveChosen { window, path: Option<PathBuf> }`. The App routes it with `pub fn result_target(open: &[WindowId], window: WindowId) -> Option<WindowId>` (in `app/mod.rs`): to the editor if it's still open, otherwise dropped.
  - **Pin:** `AppEvent::Pin(Screenshot { image: render_final, scale })`, then close.
  - **Copy Text:** `CopyText(Screenshot { image: plain region crop, scale })`.
  - **Closing:** when `change_count != clean`, closing shows an egui modal "Discard this screenshot?" with Discard and Cancel.
  - Each frame: `take_dirty()` → `tiles.refresh` → paint the tiles, then egui overlays (selection outline: 1 px magenta plus small square handles, draft crop marks).
- **`AppEvent` additions:** `OpenEditor(Screenshot)`, `Pin(Screenshot)` (handled in Task 16; until then it copies), `SaveChosen { window: WindowId, path: Option<PathBuf> }`.
- **`App` changes:** `Deliver` with `editor` → `OpenEditor` → host opens `EditorWindow` (`WindowKind::Normal { min_size: (640, 420) }`, `focus: true`).

- [ ] **Step 1: Write the failing tests:**

```rust
// view
#[test] fn small_images_are_never_enlarged() { assert_eq!(fit_zoom(vec2(300.,200.), vec2(1200.,900.), 20., 80.), 1.0); }
#[test] fn wide_images_fit_both() { let z = fit_zoom(vec2(4000.,1000.), vec2(1240.,940.), 20., 80.); assert!((z - 0.3).abs() < 1e-4); }
#[test] fn tall_images_fit_width_and_scroll() { let z = fit_zoom(vec2(1000.,20000.), vec2(1240.,940.), 20., 80.); assert_eq!(z, 1.0); }
#[test] fn zoom_steps() { assert_eq!(next_zoom_step(100.,true),125.); assert_eq!(next_zoom_step(100.,false),75.); assert_eq!(next_zoom_step(110.,true),125.); assert_eq!(next_zoom_step(1600.,true),1600.); }
#[test] fn transforms_roundtrip_at_125_percent() { let v = ViewTransform{zoom_px:0.5, origin:pos2(20.,30.), region:Rect::from_min_size(pos2(100.,50.), vec2(800.,600.)), pixels_per_point:1.25}; let p = pos2(345.,222.); let s = v.image_to_screen(p); assert!((v.screen_to_image(s) - p).length() < 1e-3); assert!((s.x - (20. + (345.-100.)*0.5/1.25)).abs() < 1e-3); }
// history
#[test] fn undo_redo_and_change_count() { let mut h = History::default(); let mut s = DocState::default(); h.commit(&mut s, with_one_arrow(), "Arrow"); assert_eq!(h.undo_name(), Some("Arrow")); h.undo(&mut s); assert_eq!(s, DocState::default()); h.redo(&mut s); assert_eq!(s, with_one_arrow()); assert_eq!(h.change_count(), 3); }
#[test] fn new_commit_clears_redo() { let mut h = History::default(); let mut s = DocState::default(); h.commit(&mut s, with_one_arrow(), "Arrow"); h.undo(&mut s); h.commit(&mut s, with_one_box(), "Box"); assert!(!h.can_redo()); }
// tiles
#[test] fn tiles_stay_under_texture_limit() { let t = tile_range((2560, 30000), Rect::from_min_size(pos2(0.,0.), vec2(2560.,30000.))); assert_eq!(t.len(), 5 * 59); assert!(TILE <= 8192); }
#[test] fn tile_range_covers_partial_area() { assert_eq!(tile_range((2000,2000), Rect::from_min_max(pos2(500.,10.), pos2(530.,20.))), vec![(0,0),(1,0)]); }
// canvas (no egui needed)
#[test] fn drag_creates_arrow_at_capture_scale() { let mut c = canvas(1.25); c.set_tool(Tool::Arrow); c.press(pos2(10.,10.),1,1.); c.drag_to(pos2(100.,10.),false,1.); c.release(pos2(100.,10.)); assert_eq!(c.state.annotations.len(), 1); assert_eq!(c.state.annotations[0].line_width, 3.75); }
#[test] fn click_without_drag_adds_nothing() { let mut c = canvas(1.); c.set_tool(Tool::Box); c.press(pos2(10.,10.),1,1.); c.release(pos2(11.,11.)); assert!(c.state.annotations.is_empty()); }
#[test] fn move_is_one_undo_step() { let mut c = canvas_with_box(); c.set_tool(Tool::Select); c.press(pos2(15.,15.),1,1.); c.drag_to(pos2(25.,25.),false,1.); c.drag_to(pos2(35.,35.),false,1.); c.release(pos2(35.,35.)); assert_eq!(c.history.undo_name(), Some("Move")); c.undo(); assert_eq!(c.state, canvas_with_box().state); }
#[test] fn nudge_and_delete() { let mut c = canvas_with_box_selected(); c.key(CanvasKey::Arrow{dx:1.,dy:0.}); c.key(CanvasKey::Delete); assert!(c.state.annotations.is_empty()); }
#[test] fn letter_keys_pick_tools_and_brackets_resize() { let mut c = canvas(1.); c.key(CanvasKey::Char('r')); assert_eq!(c.tool, Tool::Box); c.key(CanvasKey::Larger); assert_eq!(c.size, StrokeSize::Large); }
#[test] fn color_change_restyles_selection_once() { let mut c = canvas_with_box_selected(); let n = c.history.change_count(); c.set_color(PALETTE[4].1); assert_eq!(c.state.annotations[0].color, PALETTE[4].1); assert_eq!(c.history.change_count(), n + 1); }
#[test] fn crop_commits_and_returns_to_select() { let mut c = canvas(1.); c.set_tool(Tool::Crop); c.press(pos2(10.,10.),1,1.); c.drag_to(pos2(60.,60.),false,1.); c.release(pos2(60.,60.)); assert_eq!(c.state.crop, Some(Rect::from_min_max(pos2(10.,10.), pos2(60.,60.)))); assert_eq!(c.tool, Tool::Select); assert_eq!(c.zoom_mode, ZoomMode::Fit); }
#[test] fn escape_deselects_first() { let mut c = canvas_with_box_selected(); assert!(c.key(CanvasKey::Escape)); assert!(!c.key(CanvasKey::Escape)); }
#[test] fn pen_skips_points_closer_than_one_screen_pixel() { let mut c = canvas(1.); c.set_tool(Tool::Pen); c.press(pos2(0.,0.),1,0.5); c.drag_to(pos2(1.,0.),false,0.5); c.drag_to(pos2(3.,0.),false,0.5); c.release(pos2(3.,0.)); assert_eq!(pen_points(&c), 2); }
// app routing
#[test] fn result_for_closed_window_is_ignored() { let w = unsafe { WindowId::dummy() }; assert_eq!(result_target(&[], w), None); assert_eq!(result_target(&[w], w), Some(w)); }
```

- [ ] **Step 2: Run** `cargo test --lib editor`. Expected: FAIL.
- [ ] **Step 3: Implement** `view.rs`, `history.rs`, `tiles.rs` and `canvas.rs` until the tests pass. Then build `palette.rs`, `window.rs` and the App wiring.
- [ ] **Step 4: Add `--debug-editor img.png [--zoom P]`** to `debug.rs`. It opens the editor on the image with scale = the current monitor's scale, and prints `WINDOW …`.
- [ ] **Step 5: Check it.**
  - Run the tests: PASS.
  - Grab the editor window (with `--show-in-captures`) on `docs\images\editor.png`. Expected: the toolbar, the canvas centred, the floating palette at the bottom, and the magenta Copy button.
  - Make a 2560×20000 test image (the harness flag `--debug-make-tall out.png` writes the Task 5 `tall()` pattern). `--debug-editor` on it shows the top of the image at fit-to-width, and scrolling reaches the bottom with no black tiles.
- [ ] **Step 6: Check it in the real app.** Ctrl+Shift+2 → the editor opens. Draw each drag tool, the pen and steps. Select, move, nudge, delete, undo and redo, change color and size on a selection, zoom with Ctrl+wheel, then Copy and paste into Paint, and Save. The saved PNG matches what was on screen.
- [ ] **Step 7: Commit:** "Windows: editor with tools, undo, zoom, copy and save".

### Task 15: Editor: text with Pinyin, crop and ruler drawing, drag out, scripted checks

**Files:**
- Create: `windows/src/editor/text_field.rs`, `windows/src/editor/script.rs`, `windows/src/ui/drag.rs`
- Modify: `windows/src/editor/canvas.rs`, `windows/src/editor/window.rs`, `windows/src/ui/theme.rs` (an `annotation` font family: seguisb, then msyhbd), `windows/src/debug.rs`

**Interfaces:**
- **`canvas.rs` additions:**
  - `pub struct TextEditState { pub index: Option<usize>, pub at: Pos2, pub text: String }`
  - `pub fn text_edit(&self) -> Option<&TextEditState>`
  - `pub fn begin_text(&mut self, at: Pos2, index: Option<usize>)`
  - `pub fn set_text(&mut self, s: &str)`
  - `pub fn commit_text(&mut self)`: an emptied existing text annotation → commit "Delete". New text → `add`. Changed text → commit "Text".
  - `pub fn discard_text(&mut self)`
  - `press` with the Text tool, and a double-click on text with the Select tool, call `begin_text` as `EditorCanvasView.mouseDown` does.
  - Tool change, zoom change, export and a press elsewhere each call `commit_text` first.
- **`text_field.rs`:** `pub fn show(ui: &mut egui::Ui, canvas: &mut Canvas, view: &ViewTransform) -> TextFieldResult { None, Commit, Discard }`.
  - It's a frameless single-line `egui::TextEdit` in an `egui::Area` at `view.image_to_screen(at)`.
  - Font: the `annotation` family at `font_size × zoom_px / pixels_per_point`, in the annotation's color. It requests focus when opened.
  - **Enter commits only when no composition is active.** Track `egui::Event::Ime(ImeEvent::Preedit(s))` with non-empty `s`, and don't commit on an Enter key event in the same frame as, or while, a preedit is open. Esc discards.
- **Ruler and crop drawing** (in `window.rs`):
  - **Ruler:** hover uses `span(base, x, y, 12)` clipped to the region. Draw magenta 1 px lines with 4 px end ticks, and HUD pills "N px", positioned as in `drawMeasurements`. A drag draws a box with "W × H px". Nothing is stored.
  - **Crop draft:** dim outside at 0.45 and `paint_crop_marks` in white.
- **`drag.rs`:** `pub fn drag_file_out(hwnd: HWND, path: &Path) -> Result<(), String>`: `SHCreateItemFromParsingName` → `BindToHandler(BHID_DataObject)` → `SHDoDragDrop(hwnd, data, None, DROPEFFECT_COPY)`.
  - **The Drag button:** pressing and moving it by 4 px or more calls `render_final` → `temp_png` → `drag_file_out`.
- **`script.rs`:** `pub fn run_line(canvas: &mut Canvas, line: &str, fonts: &Fonts) -> Result<Option<String>, String>`. The commands, in image pixels:
  - `tool <name>`, `color #RRGGBB`, `size small|medium|large|xl`
  - `press x y [clicks]`, `drag x y [shift]`, `release x y`
  - `key <char>|delete|escape|left|right|up|down|[|]`
  - `type <text>`, `commit`, `undo`, `redo`, `zoom <percent>|fit`
  - `export <path.png>`, `assert-count N`, `assert-pixel x y #RRGGBB tol`
  - `print`
- **Running a script:** `--debug-editor img.png --script steps.txt` runs one line per frame, prints `OK` or `FAIL <line>: <why>`, and prints `FRAME_MS avg max` measured while the drag lines run.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn typing_then_commit_adds_text() { let mut c = canvas(1.); c.set_tool(Tool::Text); c.press(pos2(20.,20.),1,1.); c.set_text("你好 Cropmark"); c.commit_text(); assert!(matches!(&c.state.annotations[0].shape, Shape::Text{text, ..} if text == "你好 Cropmark")); }
#[test] fn emptied_text_is_deleted() { let mut c = canvas_with_text("hi"); c.set_tool(Tool::Text); c.press(pos2(21.,21.),1,1.); c.set_text(""); c.commit_text(); assert!(c.state.annotations.is_empty()); assert_eq!(c.history.undo_name(), Some("Delete")); }
#[test] fn editing_text_hides_it_from_drawing() { let mut c = canvas_with_text("hi"); c.set_tool(Tool::Select); c.press(pos2(21.,21.),2,1.); assert!(c.visible_annotations().is_empty()); }
#[test] fn tool_change_commits_pending_text() { let mut c = canvas(1.); c.set_tool(Tool::Text); c.press(pos2(20.,20.),1,1.); c.set_text("x"); c.set_tool(Tool::Arrow); assert_eq!(c.state.annotations.len(), 1); }
#[test] fn script_draws_and_asserts() { let mut c = canvas_white(200,100); for l in ["tool arrow","color #FF3B30","press 10 50","drag 190 50","release 190 50","assert-count 1","assert-pixel 186 50 #FF3B30 40"] { assert!(run_line(&mut c, l, Fonts::shared()).is_ok(), "{l}"); } }
#[test] fn ime_off_without_text_field() {
    // egui-winit calls set_ime_allowed(platform_output.ime.is_some()), so this checks the input that decides it.
    let ctx = egui::Context::default(); let mut s = String::new(); let id = egui::Id::new("t");
    let out = ctx.run(Default::default(), |ctx| { egui::CentralPanel::default().show(ctx, |ui| { ui.label("canvas"); }); });
    assert!(out.platform_output.ime.is_none());
    ctx.memory_mut(|m| m.request_focus(id));
    let out = ctx.run(Default::default(), |ctx| { egui::CentralPanel::default().show(ctx, |ui| { ui.add(egui::TextEdit::singleline(&mut s).id(id)); }); });
    assert!(out.platform_output.ime.is_some());
}
```

- [ ] **Step 2: Run** `cargo test --lib editor`. Expected: FAIL.
- [ ] **Step 3: Implement** the interfaces above.
- [ ] **Step 4: Check it with scripts.**
  - Run the tests: PASS.
  - Write `windows/tests/scripts/arrow-4k.txt`: draw 20 arrows across a 3840×2160 image, assert the count, and export. Run `--debug-editor <3840×2160 image from --debug-make-tall or a real 4K PNG> --script ..\tests\scripts\arrow-4k.txt`. It prints `OK` and `FRAME_MS avg ≤ 16`.
- [ ] **Step 5: Check it by hand** in the real app:
  - **Text:** type English, then switch to Microsoft Pinyin and type 你好. The candidate window sits at the text cursor, and Enter that picks a candidate doesn't end the text. Enter again commits.
  - **With Pinyin still active:** press `r`, `[` and `]` on the canvas. They switch the tool and size, and no Pinyin composition opens.
  - **Crop** shows crop marks and resets to fit. The **ruler** shows distances in px.
  - **Drag** the Drag button into an Explorer folder: a PNG lands there.
- [ ] **Step 6: Commit:** "Windows: editor text with Pinyin, crop, ruler, drag out and scripted checks".

### Task 16: Pins

**Files:**
- Create: `windows/src/ui/pin.rs`
- Modify: `windows/src/app/mod.rs`, `windows/src/debug.rs`

**Interfaces:**
- `pub fn initial_pin_size(image: (u32, u32), work: PixelRect) -> (u32, u32)`: the natural size (1:1), times `min(1, 0.8·work.w/w, 0.8·work.h/h)`. Aspect is kept.
- `pub fn resized(current: (f32, f32), natural: (f32, f32), notches: f32, scale: f32) -> (f32, f32)`: `factor = 1 + notches × 0.1`, `width = clamp(current.w × factor, 60·scale, natural.w × 4)`, height from the aspect.
- `pub fn render_pin(image: &RgbaImage, size: (u32, u32), hover: bool, opacity: u8, scale: f32) -> tiny_skia::Pixmap`: the image scaled bilinearly, rounded corners of 8·scale, a 1 px black 25% border, and when hovering, a 22·scale ✕ circle 8·scale in from the top-right.
- `pub struct Pin { pub id: u32, window: LayeredWindow, image: RgbaImage, scale: f32, natural, size, opacity, hover }`:
  - `pub fn new(id: u32, shot: Screenshot, monitor: &MonitorInfo, proxy) -> Pin`: centred on the monitor under the pointer.
  - `pub fn input(&mut self, i: LayeredInput) -> PinAction`
  - `pub enum PinAction { None, Close, Copy, ShowMenu(i32, i32) }`
- **Input handling:**
  - `Down` on ✕ → Close. Otherwise `begin_move`.
  - `DoubleClick` or `Key(VK_ESCAPE)` → Close.
  - `Wheel` → resize, keeping the top-left corner.
  - `Move` / `Leave` → hover redraw.
  - `RightClick` → a muda `Menu` via `show_context_menu_for_hwnd`: Copy; Opacity ▸ 100% / 75% / 50% / 25% (a check mark on the current one); Actual Size; Close.
- **App:**
  - `pins: Vec<Pin>`
  - `AppEvent::Pin` → `Pin::new`
  - `Layered { id, .. }` → the matching pin
  - Copy → `copy_image`, toast "Copied image"
  - Close All Pins in the tray → drop them all
  - `Deliver` with `pin` now pins (this replaces Task 12's stand-in)

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn pin_opens_at_capture_size_or_80_percent() { assert_eq!(initial_pin_size((800,600), PixelRect{x:0,y:0,w:2560,h:1400}), (800,600)); assert_eq!(initial_pin_size((4000,1000), PixelRect{x:0,y:0,w:2560,h:1400}), (2048,512)); }
#[test] fn wheel_resizes_within_limits() { assert_eq!(resized((400.,300.),(400.,300.), 1.0, 1.0), (440.,330.)); assert_eq!(resized((70.,52.5),(400.,300.), -5.0, 1.0).0, 60.); assert_eq!(resized((1590.,1192.5),(400.,300.), 5.0, 1.0).0, 1600.); }
#[test] fn pin_has_rounded_transparent_corners() { let p = render_pin(&solid(200,100), (200,100), false, 255, 1.0); assert_eq!(p.pixel(0,0).unwrap().alpha(), 0); assert_eq!(p.pixel(100,50).unwrap().alpha(), 255); }
#[test] fn opacity_applies() { let p = render_pin(&solid(200,100), (200,100), false, 128, 1.0); assert!((p.pixel(100,50).unwrap().alpha() as i32 - 128).abs() <= 1); }
```

- [ ] **Step 2: Run** `cargo test --lib ui::pin`. Expected: FAIL.
- [ ] **Step 3: Implement** `pin.rs` and the App wiring. Add `--debug-pin img.png` to `debug.rs`.
- [ ] **Step 4: Check it.**
  - Run the tests: PASS.
  - With `--debug-pin --show-in-captures`, grab the pin: rounded, anti-aliased corners over the desktop.
  - In the real app: pin from the editor. Drag it, wheel-resize it, use the right-click menu (opacity, copy, actual size), double-click to close, then Close All Pins.
  - A new capture over a pin doesn't contain the pin.
- [ ] **Step 5: Commit:** "Windows: pins".

### Task 17: Scrolling capture

**Files:**
- Create: `windows/src/scrolling/session.rs`, `windows/src/scrolling/border.rs`, `windows/src/scrolling/panel.rs`
- Modify: `windows/src/app/mod.rs`, `windows/src/app/events.rs`, `windows/src/debug.rs`

**Interfaces:**
- **`border.rs`:** `pub fn render_border(area: (u32, u32), scale: f32) -> tiny_skia::Pixmap`. The pixmap is the area plus 28·scale on each side. It draws a dashed 1·scale white edge with a dark halo exactly on the area's edge, and magenta crop marks (`crop_marks_path`, length 16·scale, gap 5·scale) outside the corners. Everything else is transparent.
- **`panel.rs`:**
  - `pub fn panel_position(area: PixelRect, panel: (u32, u32), work: PixelRect, gap: u32, scale: f32) -> (i32, i32)`: below the border (`area.bottom + 28·scale + gap`) if it fits in `work`, else above it (`area.y − 28·scale − gap − panel.h`), else inside the area at its bottom (`area.bottom − panel.h − gap`). Always horizontally centred on the area and clamped to `work`.
  - `pub struct ScrollStatus { pub pixels: u32, pub lost_track: bool, pub problem: Option<String> }`
  - `pub struct ScrollPanel`, which implements `UiWindow` (`WindowKind::Panel`, `focus: true`).
    - It shows a status glyph (orange when lost or failing, else magenta), a title and a detail.
    - Wording from `ScrollingCapture.swift`: "Scroll down slowly" / "Lost track" / "Can't capture" and "N px captured" (thousands separator) / "Scroll back a little, then go slower" / the problem text.
    - Buttons Cancel and Done (magenta). Enter → Done, Esc → Cancel. It sends `ScrollFinish { keep: bool }`.
- **`session.rs`:** `pub struct ScrollSession { stop: Arc<AtomicBool>, … }`.
  - `pub fn start(area: PixelRect, proxy: EventLoopProxy<AppEvent>) -> ScrollSession`. Its worker thread loops: `capture_rect(area)` → `Stitcher::add` → `ScrollUpdate { outcome, height }` → sleep 100 ms, until stopped.
    - On `Full` it stops by itself and sends `ScrollFinish { keep: true }`.
    - On a capture error it sends `ScrollUpdate` with the problem "Capture failed: <err>".
  - `pub fn finish(self, keep: bool) -> Option<RgbaImage>`: stops, joins, and composes if keeping.
- **`AppEvent` additions:** `ScrollUpdate { outcome: Outcome, height: u32, problem: Option<String> }`, `ScrollFinish { keep: bool }`.
- **App flow:**
  - Overlay `Selected` with Scrolling: `busy.scrolling = true`. Area in virtual-screen pixels = the selection translated by `monitor.rect`.
  - Show the border (a click-through `LayeredWindow`) and the panel, then start the session.
  - `ScrollUpdate` → update the panel status (a lost track sets `lost_track = true`; `Added` clears it).
  - `ScrollFinish` → finish, close the border and panel, clear `busy.scrolling`, and if keeping, `Deliver(Screenshot { image, scale: monitor.scale })`.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn panel_goes_below_then_above_then_inside() { let work = PixelRect{x:0,y:0,w:2560,h:1400}; assert_eq!(panel_position(PixelRect{x:500,y:200,w:600,h:400}, (300,80), work, 12, 1.25).1, 200+400+35+12); assert_eq!(panel_position(PixelRect{x:500,y:1000,w:600,h:380}, (300,80), work, 12, 1.25).1, 1000-35-12-80); assert_eq!(panel_position(PixelRect{x:0,y:0,w:2560,h:1400}, (300,80), work, 12, 1.25).1, 1400-80-12); }
#[test] fn border_leaves_area_transparent_and_marks_corners() { let p = render_border((600,400), 1.25); let m = 35; assert_eq!(p.pixel(m + 300, m + 200).unwrap().alpha(), 0); assert!(p.pixel(m - 12, m).unwrap().alpha() > 0); assert!(p.pixel(m, m - 12).unwrap().alpha() > 0); }
```

(The first assertion uses 28 × 1.25 = 35 as the border margin for an area at 125%.)

- [ ] **Step 2: Run** `cargo test --lib scrolling`. Expected: FAIL.
- [ ] **Step 3: Implement** the three files and the App wiring. Add `--debug-capture scrolling` to `debug.rs`: a 600×400 × scale area around the pointer, no overlay.
- [ ] **Step 4: Check it.**
  - Run the tests: PASS.
  - In the real app, press Ctrl+Shift+4 over a long web page in a browser. Select the content area and scroll down with the wheel. The panel counts pixels up, and Done opens the editor with one tall image without seams.
  - Scrolling up shows "Lost track".
  - Esc cancels.
- [ ] **Step 5: Commit:** "Windows: scrolling capture".

### Task 18: Settings window and shortcut recorder

**Files:**
- Create: `windows/src/settings/window.rs`
- Modify: `windows/src/app/mod.rs`, `windows/src/app/events.rs`, `windows/src/debug.rs`

**Interfaces:**
- `pub enum SettingsTab { General, Capture, Shortcuts, About }`
- `pub enum RecorderResult { Keep, Remove, Set(Shortcut), Reject }`
- `pub fn recorder_key(vk: u16, mods: u32) -> RecorderResult`:
  - Esc (with no modifiers) → Keep
  - Delete or Backspace (with no modifiers) → Remove
  - `Shortcut { vk, mods }.is_valid()` → Set
  - anything else → Reject
- `pub fn shortcut_warning(c: Command, s: Option<Shortcut>, unavailable: &[Command], print_screen_setting: Option<u32>) -> Option<&'static str>`:
  - `"Windows opens screen capture with this key. Turn that off in Settings › Accessibility › Keyboard."` when `s` is Print Screen with no modifiers and `snipping_owns_print_screen(setting)`
  - else `"Another app or Windows already uses this shortcut."` when `unavailable.contains(&c)`
  - else `None`
- `pub struct SettingsWindow`, which implements `UiWindow`. `pub fn new(tab: SettingsTab, unavailable: Vec<Command>) -> Self`. Fixed width 560 px × scale, and its height follows the tab.
  - **General:**
    - "Open at login": reads and writes `registry::launch_at_login` / `set_launch_at_login(current_exe)`.
    - "Play shutter sound".
  - **Capture:**
    - "After capturing": a radio list of `AfterCapture::title()`.
    - "Close the editor after copying".
    - "Save folder": the path, plus "Choose…" (an rfd async folder picker sending `AppEvent::FolderChosen { window, path }`).
  - **Shortcuts:**
    - One row per `Command`: the title, then a button showing `display()`, or "None", or "Type shortcut…" while recording (magenta outline).
    - An orange warning line under the row from `shortcut_warning`.
    - "Restore Defaults".
    - When the Print Screen warning shows, a button "Open keyboard settings" (`ms-settings:easeofaccess-keyboard`).
  - **About:** the icon (`assets/app-icon-256.png` via `include_bytes!`), "Cropmark", "Version 1.0.0" (`env!("CARGO_PKG_VERSION")`), "Windows version of Cropmark for macOS".
  - **Recording:** handled in `raw_event` on `KeyboardInput` while recording.
    - The VK comes from the winit physical key: `PhysicalKeyExtScancode::to_scancode` → `MapVirtualKeyW(sc, MAPVK_VSC_TO_VK_EX)`.
    - Modifiers come from `ModifiersChanged` (super = Win).
    - Print Screen is handled on key release.
    - `Reject` → `MessageBeep(MB_OK)`.
    - Only one row records at a time.
- **`AppEvent` additions:** `RecordingShortcut(bool)` (true → `hotkeys.unregister_all()`; false → re-register), `SettingsChanged` (save the settings file, re-register, rebuild the tray menu, update the window's `unavailable`), `FolderChosen { window, path }`.
- **Tray:** "Settings…" opens on General, and "About Cropmark" on About. `cropmark://settings` opens General. Only one Settings window at a time; a second request focuses the open one and switches the tab.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn recorder_rules() { assert_eq!(recorder_key(0x1B, 0), RecorderResult::Keep); assert_eq!(recorder_key(0x2E, 0), RecorderResult::Remove); assert_eq!(recorder_key(0x08, 0), RecorderResult::Remove); assert_eq!(recorder_key(0x32, MOD_CONTROL|MOD_SHIFT), RecorderResult::Set(Shortcut{vk:0x32, mods:6})); assert_eq!(recorder_key(0x41, MOD_SHIFT), RecorderResult::Reject); }
#[test] fn print_screen_warning_when_snipping_owns_it() { let ps = Some(Shortcut{vk:0x2C, mods:0}); assert!(shortcut_warning(Command::Area, ps, &[], None).unwrap().contains("Windows opens screen capture")); assert!(shortcut_warning(Command::Area, ps, &[], Some(0)).is_none()); }
#[test] fn unavailable_warning() { assert!(shortcut_warning(Command::Text, Some(Shortcut{vk:0x33, mods:6}), &[Command::Text], None).unwrap().contains("already uses")); }
```

- [ ] **Step 2: Run** `cargo test --lib settings::window`. Expected: FAIL.
- [ ] **Step 3: Implement** the window and the App wiring. Add `--debug-settings 0-3` to `debug.rs`.
- [ ] **Step 4: Check it.**
  - Run the tests: PASS.
  - Grab each tab with `--debug-settings N --show-in-captures`: tidy, with Segoe UI, magenta only on toggles and radios.
  - In the real app:
    - Record Ctrl+Alt+A for Capture Area: it works at once, and the tray menu shows it.
    - Record Print Screen: the orange warning and the settings button appear.
    - Remove a shortcut with Delete: the tray item loses its shortcut.
    - Restore Defaults.
    - Toggle "Open at login": the `Run` value appears and disappears in `regedit`.
- [ ] **Step 5: Commit:** "Windows: settings window and shortcut recorder".

### Task 19: Icon, build script, docs, end-to-end check

**Files:**
- Create: `windows/examples/make_icon.rs`, `windows/assets/cropmark.ico`, `windows/assets/app-icon-256.png`, `windows/assets/cropmark.rc`, `windows/build.rs`, `windows/scripts/build.ps1`, `windows/README.md`
- Modify: `windows/Cargo.toml` (`[build-dependencies] embed-resource = "3"`, plus the image `ico` feature for the example only), `windows/src/app/host.rs` (window icon from `app-icon-256.png`), `README.md`, `CLAUDE.md`

**Interfaces:**
- **`make_icon.rs`:** `cargo run --example make_icon` reads `../Resources/AppIcon-preview.png` and writes `assets/cropmark.ico` (16, 20, 24, 32, 40, 48, 64, 256) and `assets/app-icon-256.png`.
- **`cropmark.rc`:**
  - `1 ICON "cropmark.ico"`
  - a `VERSIONINFO` with 1.0.0.0, "Cropmark", "Cropmark screenshot and markup"
  - an embedded manifest: per-monitor v2 DPI awareness, Common Controls v6, `activeCodePage` UTF-8
- **`build.rs`:** `embed_resource::compile("assets/cropmark.rc", embed_resource::NONE)`. If that fails, it prints `cargo:warning=` and continues, so a missing `rc.exe` only loses the Explorer icon.
- **`build.ps1`:** `param([switch]$Run)`.
  - `cargo build --release` (it stops on failure).
  - `Stop-Process -Name Cropmark -ErrorAction SilentlyContinue`, then wait until it has exited.
  - Copy `target\release\Cropmark.exe` to `$env:LOCALAPPDATA\Programs\Cropmark\`.
  - If `$Run`, start the installed copy.
- **`windows/README.md`:** for the owner. It covers:
  - how to build (`scripts\build.ps1 -Run`), test (`cargo test`) and use the debug flags
  - shortcuts and editor keys (Ctrl in place of ⌘)
  - links
  - settings
  - known limits: hidden from Parsec and screen sharing; one monitor tested; no installer
- **Root `README.md` and `CLAUDE.md`:** each gets a short "Windows" section pointing to `windows/README.md` and listing the commands.

- [ ] **Step 1: Generate the icons.** Run `cargo run --example make_icon` and check that `assets/cropmark.ico` exists, with 8 images.
- [ ] **Step 2: Wire up the resources.** Add `build.rs` and the `.rc` file, and set the window icon in the host. Run `cargo build --release` and check in Explorer that `Cropmark.exe` shows the icon and Properties → Details shows version 1.0.0.
- [ ] **Step 3: Install it.** Write `build.ps1` and run `powershell -File windows\scripts\build.ps1 -Run`. Cropmark runs from `%LOCALAPPDATA%\Programs\Cropmark`, and `HKCU\Software\Classes\cropmark\shell\open\command` points there.
- [ ] **Step 4: Write the docs:** `windows/README.md` and the root `README.md` / `CLAUDE.md` sections.
- [ ] **Step 5: Run everything.** Run `cargo test` (all PASS) and `cargo clippy --all-targets -- -D warnings` (clean, or explicitly allowed with a reason).
- [ ] **Step 6: The end-to-end check, on the installed copy:**
  - each of the five shortcuts
  - each tray item, including the delayed captures with their countdown toasts
  - `start cropmark://area`
  - every After-capturing choice
  - an editor round trip with every tool
  - a Chinese Copy Text
  - a pin
  - a scrolling capture
  - recording a shortcut
  - open at login, followed by a sign-out and sign-in

  Note anything that fails and fix it before the last commit.
- [ ] **Step 7: Commit:** "Windows: icon, build script and docs".
