//! The editor window: actions in a toolbar, the screenshot on a zoomable, scrolling canvas,
//! and the floating tool palette. Copy, Save, Pin, Drag and Copy Text come from here, and
//! closing with unsaved markup asks first. The canvas overlays (selection, crop being dragged,
//! ruler) and the text field are drawn here too. Port of the Mac `EditorWindowController` and
//! `EditorCanvasView.draw`.

use super::canvas::{Canvas, CanvasKey, Dirty};
use super::palette;
use super::script::ScriptRun;
use super::text_field::{self, TextFieldResult};
use super::tiles::{Tiles, visible_area};
use super::view::{self, MAX_PERCENT, MIN_PERCENT, PADDING, ViewTransform, ZoomMode, fit_zoom, next_zoom_step};
use crate::annotations::model::Tool;
use crate::app::events::AppEvent;
use crate::app::host::{AppCtx, Cropmark, UiWindow};
use crate::capture::screen::MonitorInfo;
use crate::settings::Settings;
use crate::ui::brand::{accent, paint_crop_marks, paint_hud_label};
use crate::ui::files::{LocalTime, screenshot_file_name};
use crate::ui::theme::icon;
use crate::ui::toast::{ToastContent, glyphs};
use crate::{PixelRect, Screenshot};
use egui::{Align, Button, Color32, Event, FontId, Id, Key, Layout, Painter, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use drawer_shell::Proxy;

/// The toolbar's height in points.
pub const TOOLBAR_HEIGHT: f32 = 52.0;
/// Kept clear under the image for the palette (Mac `reservedBottom`).
pub const RESERVED_BOTTOM: f32 = palette::HEIGHT + 32.0;
/// The smallest window, in points.
pub const MIN_SIZE: (f32, f32) = (740.0, 440.0);
/// How long the Copy button says "Copied".
const COPIED_FOR: Duration = Duration::from_secs(1);

/// Segoe Fluent Icons glyphs for the toolbar.
mod glyph {
    pub const UNDO: char = '\u{E7A7}';
    pub const REDO: char = '\u{E7A6}';
    pub const ZOOM_OUT: char = '\u{E71F}';
    pub const ZOOM_IN: char = '\u{E8A3}';
    pub const CHEVRON_DOWN: char = '\u{E70D}';
    pub const PIN: char = '\u{E718}';
    pub const DRAG: char = '\u{E7C9}';
    pub const SAVE: char = '\u{E74E}';
    pub const COPY: char = '\u{E8C8}';
    pub const SPLIT: char = '\u{E8A9}';
    pub const CHECK: char = '\u{E73E}';
}

/// Mac `sizeWindow`: the client size (physical pixels) that shows the image at 100% with the
/// padding, palette strip and toolbar around it, at least `MIN_SIZE` and at most 90% × 85% of
/// the work area. `scale` is the monitor's.
pub fn client_size(image: (u32, u32), scale: f32, work: PixelRect) -> (u32, u32) {
    let natural_w = image.0 as f32 + 2.0 * PADDING * scale;
    let natural_h = image.1 as f32 + (2.0 * PADDING + RESERVED_BOTTOM + TOOLBAR_HEIGHT) * scale;
    let w = natural_w.max(MIN_SIZE.0 * scale).min(work.w as f32 * 0.9);
    let h = natural_h.max(MIN_SIZE.1 * scale).min(work.h as f32 * 0.85);
    (w.round() as u32, h.round() as u32)
}

/// Centres a window with this client size and frame (left, top, right, bottom) on the work
/// area. Returns the outer top-left and the client size, as `WindowSpec` wants.
pub fn placement(client: (u32, u32), frame: (i32, i32, i32, i32), work: PixelRect) -> PixelRect {
    let (l, t, r, b) = frame;
    let outer_w = client.0 as i32 + l + r;
    let outer_h = client.1 as i32 + t + b;
    let x = (work.x + (work.w as i32 - outer_w) / 2).max(work.x);
    let y = (work.y + (work.h as i32 - outer_h) / 2).max(work.y);
    PixelRect { x, y, w: client.0, h: client.1 }
}

/// The editor's `WindowSpec` rect on `monitor` (the one under the pointer).
pub fn initial_rect(image: (u32, u32), monitor: &MonitorInfo) -> PixelRect {
    placement(client_size(image, monitor.scale, monitor.work), frame_insets(monitor.scale), monitor.work)
}

/// The narrowest the editor may be (points) so every toolbar button shows in full and the
/// tool palette fits: the buttons (`buttons` wide), a gap, the zoom group (`zoom` wide) and
/// the toolbar's side margins, or the palette with its margins, whichever is wider.
pub fn toolbar_width(buttons: f32, zoom: f32) -> f32 {
    const MARGINS: f32 = 2.0 * 12.0;
    const GAP: f32 = 16.0;
    (buttons + GAP + zoom + MARGINS).max(palette::WIDTH + 2.0 * palette::MARGIN).ceil()
}

/// Keeps `window` at least `width` points wide (`toolbar_width`), widening it now if it's
/// narrower: Windows only applies a new minimum at the next resize.
pub fn apply_min_width(window: &winit::window::Window, width: f32) {
    use winit::dpi::{LogicalSize, PhysicalSize};
    window.set_min_inner_size(Some(LogicalSize::new(width, MIN_SIZE.1)));
    let scale = window.scale_factor();
    let size = window.inner_size();
    let needed = (width as f64 * scale).ceil() as u32;
    if size.width < needed {
        let _ = window.request_inner_size(PhysicalSize::new(needed, size.height));
    }
}

/// `MIN_SIZE` in physical pixels on a monitor of this scale.
pub fn min_size(scale: f32) -> (u32, u32) {
    ((MIN_SIZE.0 * scale).round() as u32, (MIN_SIZE.1 * scale).round() as u32)
}

/// The title bar and borders of a normal window at this scale: (left, top, right, bottom).
fn frame_insets(scale: f32) -> (i32, i32, i32, i32) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
    use windows::Win32::UI::WindowsAndMessaging::{WS_EX_WINDOWEDGE, WS_OVERLAPPEDWINDOW};
    let mut r = RECT::default();
    let dpi = (96.0 * scale).round() as u32;
    match unsafe { AdjustWindowRectExForDpi(&mut r, WS_OVERLAPPEDWINDOW, false, WS_EX_WINDOWEDGE, dpi) } {
        Ok(()) => (-r.left, -r.top, r.right, r.bottom),
        Err(_) => {
            let s = |v: f32| (v * scale).round() as i32;
            (s(8.0), s(31.0), s(8.0), s(8.0))
        }
    }
}

/// One frame of pointer input during a press on the canvas.
#[derive(Clone, Copy, Debug)]
struct PointerFrame {
    /// Where the pointer is, in screen points.
    screen: Pos2,
    /// The image pixel under it.
    image: Pos2,
    down: bool,
    released: bool,
    shift: bool,
}

/// Mac `mouseDragged` then `mouseUp` for one frame of a press in progress. Returns whether the
/// button is still held. When the button comes up in the same frame as the last move, that move
/// is dragged to first, so a quick drag ends where the button came up rather than a frame short.
fn continue_press(canvas: &mut Canvas, last_pointer: &mut Option<Pos2>, frame: PointerFrame, zoom_px: f32) -> bool {
    if (frame.down || frame.released) && *last_pointer != Some(frame.screen) {
        canvas.drag_to(frame.image, frame.shift, zoom_px);
        *last_pointer = Some(frame.screen);
    }
    if frame.released {
        canvas.release(frame.image);
        return false;
    }
    true
}

/// What the toolbar and shortcuts ask for; done after the frame's UI.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Copy,
    Save,
    Pin,
    /// The Drag button was pressed and moved: drag the finished image out as a PNG file.
    DragOut,
    CopyText,
    Undo,
    Redo,
    ZoomIn,
    ZoomOut,
    ZoomTo(f32),
    Fit,
    Close,
    /// Start splitting the screenshot into rows.
    Split,
    SplitSend,
    SplitCancel,
    /// Editing a Clipmark image: send the finished picture back to replace the clip.
    UpdateClip,
}

impl Action {
    fn is_zoom(&self) -> bool {
        matches!(self, Action::ZoomIn | Action::ZoomOut | Action::ZoomTo(_) | Action::Fit)
    }
}

pub struct EditorWindow {
    canvas: Canvas,
    tiles: Tiles,
    proxy: Proxy<AppEvent>,
    dark: bool,
    hint: Option<String>,
    /// `change_count` at the last copy or save (Mac `cleanChangeCount`).
    clean: u64,
    /// "Discard this screenshot?" is showing.
    confirming: bool,
    /// The window asked to close; nothing more happens.
    closed: bool,
    copied_until: Option<Instant>,
    /// The Save dialog is open.
    saving: bool,
    /// Where the Save dialog said to write, waiting for the next frame.
    save_to: Option<PathBuf>,
    /// The size last written to settings.
    remembered_size: crate::annotations::model::StrokeSize,
    /// Last frame's transform and scroll viewport (screen points), for zoom anchors.
    view: Option<ViewTransform>,
    viewport: Rect,
    /// A zoom waiting for the next layout: keep this image point at this viewport offset.
    anchor: Option<(Pos2, Vec2)>,
    scroll_to: Option<Vec2>,
    /// For the harness: scroll this fraction of the way down on the first frame.
    debug_scroll: Option<f32>,
    pressing: bool,
    last_pointer: Option<Pos2>,
    /// Time, position and count of the last press, for double-clicks.
    last_click: Option<(f64, Pos2, u32)>,
    /// A menu or popup was open as this frame began: a press on the canvas only closes it.
    popup_was_open: bool,
    started: bool,
    /// The image pixel under the pointer while the ruler is chosen (Mac `hoverPoint`).
    ruler_hover: Option<Pos2>,
    /// This press on the Drag button has already started a drag.
    dragged_out: bool,
    /// A harness script, run one line per frame (`--script`).
    script: Option<ScriptRun>,
    frames: u64,
    /// Split into rows, while it's open.
    split: Option<super::split_ui::SplitMode>,
    /// The harness asked to open in Split into rows (and to add to an existing collection).
    debug_split: Option<bool>,
    /// The width (points) the toolbar and palette need, as measured last frame.
    needed_width: f32,
    /// The minimum width last asked of the window (points).
    min_width: f32,
    /// Editing this Clipmark clip's image: Update Clip sends the result back.
    clip: Option<i64>,
}

impl EditorWindow {
    pub fn new(shot: Screenshot, settings: &Settings, proxy: Proxy<AppEvent>) -> Self {
        let size = shot.image.dimensions();
        EditorWindow {
            canvas: Canvas::new(shot, settings.annotation_size, settings.default_tool),
            tiles: Tiles::new(size),
            proxy,
            dark: crate::ui::theme::dark_mode(),
            hint: None,
            clean: 0,
            confirming: false,
            closed: false,
            copied_until: None,
            saving: false,
            save_to: None,
            remembered_size: settings.annotation_size,
            view: None,
            viewport: Rect::NOTHING,
            anchor: None,
            scroll_to: None,
            debug_scroll: None,
            pressing: false,
            last_pointer: None,
            last_click: None,
            popup_was_open: false,
            started: false,
            ruler_hover: None,
            dragged_out: false,
            script: None,
            frames: 0,
            split: None,
            debug_split: None,
            needed_width: MIN_SIZE.0,
            min_width: MIN_SIZE.0,
            clip: None,
        }
    }

    /// Runs a harness script, one line per frame from the second frame on (see `script`).
    pub fn set_script(&mut self, text: &str) {
        self.script = Some(ScriptRun::new(text));
    }

    /// The harness script has run to its end or failed.
    pub fn script_finished(&self) -> bool {
        self.script.as_ref().is_some_and(ScriptRun::finished)
    }

    /// "Cropmark — 1920 × 1080 px" (the Mac shows the size as the window's subtitle).
    pub fn title(&self) -> String {
        let (w, h) = self.canvas.renderer.size();
        match self.clip {
            Some(_) => format!("Cropmark — editing a clip, {w} × {h} px"),
            None => format!("Cropmark — {w} × {h} px"),
        }
    }

    /// Edits Clipmark clip `clip`'s image: the toolbar leads with Update Clip.
    pub fn for_clip(mut self, clip: i64) -> Self {
        self.clip = Some(clip);
        self
    }

    /// Starts at a fixed zoom instead of fitting (harness `--zoom`).
    pub fn set_zoom_percent(&mut self, percent: f32) {
        self.canvas.set_zoom(ZoomMode::Percent(percent.clamp(MIN_PERCENT, MAX_PERCENT)));
    }

    /// Scrolls this fraction (0–1) of the way down on the first frame (harness `--scroll`).
    pub fn set_debug_scroll(&mut self, fraction: f32) {
        self.debug_scroll = Some(fraction.clamp(0.0, 1.0));
    }

    /// The Save dialog's answer (routed here by the App while this window is open).
    pub fn save_chosen(&mut self, path: Option<PathBuf>) {
        self.saving = false;
        self.save_to = path;
    }

    /// The current zoom as a percentage (100% = one image pixel per screen pixel).
    fn percent(&self) -> f32 {
        match (self.canvas.zoom_mode, self.view) {
            (ZoomMode::Percent(p), _) => p,
            (ZoomMode::Fit, Some(v)) => v.zoom_px * 100.0,
            (ZoomMode::Fit, None) => 100.0,
        }
    }

    /// Zooms to `percent`, keeping the image point under `anchor` (or the view's centre) where
    /// it is (Mac `setZoom(percent:anchor:)`).
    /// The text being typed is committed first (`Canvas::set_zoom`).
    fn zoom(&mut self, percent: f32, anchor: Option<Pos2>) {
        if let Some(v) = self.view
            && self.viewport.is_positive()
        {
            let at = anchor.unwrap_or(self.viewport.center());
            self.anchor = Some((v.screen_to_image_unclamped(at), at - self.viewport.min));
        }
        self.canvas.set_zoom(ZoomMode::Percent(percent.clamp(MIN_PERCENT, MAX_PERCENT)));
    }

    fn zoom_to_fit(&mut self) {
        self.canvas.set_zoom(ZoomMode::Fit);
        self.anchor = None;
        self.scroll_to = Some(Vec2::ZERO);
    }

    fn close(&mut self, app: &mut AppCtx) {
        if !self.closed {
            self.closed = true;
            app.events.push(AppEvent::CloseWindow(app.window));
        }
    }

    /// Closes, or asks first when there's markup that wasn't copied or saved.
    fn request_close(&mut self, app: &mut AppCtx) {
        if needs_confirmation(&mut self.canvas, self.clean) {
            self.confirming = true;
        } else {
            self.close(app);
        }
    }

    fn act(&mut self, action: Action, app: &mut AppCtx) {
        match action {
            Action::Copy => self.copy(app),
            Action::Save => self.save(app),
            Action::Pin => {
                let image = self.canvas.render_final(app.fonts);
                app.events.push(AppEvent::Pin(Screenshot { image, scale: self.canvas.scale }));
                self.close(app);
            }
            Action::DragOut => self.drag_out(app),
            Action::CopyText => {
                let image = self.canvas.plain_image();
                app.events.push(AppEvent::CopyText(Screenshot { image, scale: self.canvas.scale }));
            }
            Action::Undo => self.canvas.undo(),
            Action::Redo => self.canvas.redo(),
            Action::ZoomIn => self.zoom(next_zoom_step(self.percent(), true), None),
            Action::ZoomOut => self.zoom(next_zoom_step(self.percent(), false), None),
            Action::ZoomTo(p) => self.zoom(p, None),
            Action::Fit => self.zoom_to_fit(),
            Action::Close => self.request_close(app),
            Action::Split => self.start_split(app),
            Action::SplitCancel => self.split = None,
            Action::UpdateClip => {
                if let Some(clip) = self.clip {
                    let image = self.canvas.render_final(app.fonts);
                    app.events.push(AppEvent::ClipEdited { clip, image });
                    self.close(app);
                }
            }
            Action::SplitSend => self.send_split(app),
        }
    }

    /// Opens Split into rows on the finished screenshot (Cropmark finds the rows; the person
    /// adjusts them).
    fn start_split(&mut self, app: &mut AppCtx) {
        let image = self.canvas.render_final(app.fonts);
        let plain = self.canvas.plain_image();
        let t = drawer_win::files::LocalTime::now();
        const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        let name = format!("Rows, {} {} {:02}:{:02}", t.day, MONTHS[(t.month as usize).clamp(1, 12) - 1], t.hour, t.minute);
        let mut split = super::split_ui::SplitMode::new(image, plain, name);
        split.to_collection = app.settings.rows_into_collection;
        self.split = Some(split);
        self.zoom_to_fit();
    }

    /// Cuts the rows and reads their text on a worker thread; they reach Clipmark through the
    /// app (`AppEvent::RowsReady`).
    fn send_split(&mut self, app: &mut AppCtx) {
        let Some(mode) = self.split.take() else { return };
        let job = mode.job();
        let n = job.rows();
        if n == 0 {
            app.events.push(AppEvent::Toast(ToastContent::new("No rows to send", glyphs::INFO)));
            return;
        }
        let toast = ToastContent::new(format!("Reading {n} row{}…", if n == 1 { "" } else { "s" }), glyphs::TEXT).duration(Duration::from_secs(3));
        app.events.push(AppEvent::Toast(toast));
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let batch = job.run(crate::capture::ocr::recognize_words);
            let _ = proxy.send_event(AppEvent::RowsReady(batch));
        });
    }

    /// Opens straight into Split into rows (the harness, `--split`); `into` adds to the first
    /// collection, leaving out the first row (`--into`).
    pub fn set_debug_split(&mut self, into: bool) {
        self.debug_split = Some(into);
    }

    /// Mac `copy(_:)`.
    fn copy(&mut self, app: &mut AppCtx) {
        let image = self.canvas.render_final(app.fonts);
        match crate::ui::clipboard::copy_image(&image, self.canvas.scale) {
            Ok(()) => {
                self.clean = self.canvas.history.change_count();
                if app.settings.close_editor_after_copy {
                    app.events.push(AppEvent::Toast(ToastContent::new("Copied screenshot", glyphs::COPY)));
                    self.close(app);
                } else {
                    self.copied_until = Some(Instant::now() + COPIED_FOR);
                }
            }
            Err(e) => app.events.push(AppEvent::Toast(ToastContent::new("Couldn't copy the screenshot", glyphs::WARNING).detail(e))),
        }
    }

    /// Mac `DragSourceView`: writes the finished image to a temporary PNG and drags that file.
    /// Returns once it's dropped or cancelled.
    fn drag_out(&mut self, app: &mut AppCtx) {
        let image = self.canvas.render_final(app.fonts);
        // On Windows a winit window id is its HWND.
        let hwnd = windows::Win32::Foundation::HWND(u64::from(app.window) as isize as *mut std::ffi::c_void);
        let result = crate::ui::png::temp_png(&image, self.canvas.scale)
            .map_err(|e| e.to_string())
            .and_then(|path| crate::ui::drag::drag_file_out(hwnd, &path));
        crate::ui::drag::post_button_up(hwnd);
        if let Err(e) = result {
            app.events.push(AppEvent::Toast(ToastContent::new("Couldn't drag the screenshot", glyphs::WARNING).detail(e)));
        }
    }

    /// Opens the Save dialog on a worker thread; its answer comes back as `SaveChosen`.
    fn save(&mut self, app: &mut AppCtx) {
        if self.saving {
            return;
        }
        self.canvas.commit_text();
        self.saving = true;
        let window = app.window;
        let folder = app.settings.save_folder.clone();
        let name = screenshot_file_name(&LocalTime::now());
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            // On Windows a winit window id is its HWND.
            let parent = Parent(u64::from(window) as isize);
            let dialog = rfd::AsyncFileDialog::new()
                .set_directory(&folder)
                .set_file_name(name)
                .add_filter("PNG image", &["png"])
                .set_parent(&parent);
            let path = pollster::block_on(dialog.save_file()).map(|f| f.path().to_path_buf());
            let _ = proxy.send_event(AppEvent::SaveChosen { window, path });
        });
    }

    /// Mac `write(to:)`.
    fn write(&mut self, path: PathBuf, app: &mut AppCtx) {
        let path = with_png_extension(path);
        let image = self.canvas.render_final(app.fonts);
        match crate::ui::png::write_png(&image, self.canvas.scale, &path) {
            Ok(()) => self.clean = self.canvas.history.change_count(),
            Err(e) => {
                let content = ToastContent::new("Couldn't save the screenshot", glyphs::WARNING).detail(e.to_string());
                app.events.push(AppEvent::Toast(content));
            }
        }
    }

    /// Shortcuts and canvas keys, unless a text field or the close prompt has the keyboard.
    /// While text is being typed its field gets every key, Enter and Esc included.
    fn keys(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        if self.confirming || ctx.text_edit_focused() || self.canvas.text_edit().is_some() {
            return;
        }
        if self.split.is_some() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                actions.push(Action::SplitCancel);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Enter)) {
                actions.push(Action::SplitSend);
            }
            return;
        }
        let popup_open = egui::Popup::is_any_open(ctx);
        for event in ctx.input(|i| i.events.clone()) {
            match event {
                Event::Copy => actions.push(Action::Copy),
                Event::Key { key, pressed: true, modifiers, .. } if modifiers.command => match key {
                    Key::S => actions.push(Action::Save),
                    Key::Z if modifiers.shift => actions.push(Action::Redo),
                    Key::Z => actions.push(Action::Undo),
                    Key::Y => actions.push(Action::Redo),
                    Key::Plus | Key::Equals => actions.push(Action::ZoomIn),
                    Key::Minus => actions.push(Action::ZoomOut),
                    Key::Num0 => actions.push(Action::ZoomTo(100.0)),
                    Key::Num9 => actions.push(Action::Fit),
                    Key::W => actions.push(Action::Close),
                    _ => {}
                },
                Event::Key { key, pressed: true, modifiers, .. } if !modifiers.alt => {
                    let step = if modifiers.shift { 10.0 } else { 1.0 };
                    let k = match key {
                        Key::Escape if popup_open => None,
                        Key::Escape => Some(CanvasKey::Escape),
                        Key::Delete | Key::Backspace => Some(CanvasKey::Delete),
                        Key::ArrowLeft => Some(CanvasKey::Arrow { dx: -step, dy: 0.0 }),
                        Key::ArrowRight => Some(CanvasKey::Arrow { dx: step, dy: 0.0 }),
                        Key::ArrowUp => Some(CanvasKey::Arrow { dx: 0.0, dy: -step }),
                        Key::ArrowDown => Some(CanvasKey::Arrow { dx: 0.0, dy: step }),
                        _ => None,
                    };
                    if let Some(k) = k
                        && !self.canvas.key(k)
                        && k == CanvasKey::Escape
                    {
                        actions.push(Action::Close);
                    }
                }
                Event::Text(text) => {
                    for c in text.chars() {
                        let k = match c {
                            '[' => CanvasKey::Smaller,
                            ']' => CanvasKey::Larger,
                            c => CanvasKey::Char(c),
                        };
                        self.canvas.key(k);
                    }
                }
                _ => {}
            }
        }
    }

    /// Undo and Redo, then the actions with Copy as the one accent button, then zoom on the
    /// right (the Windows 11 look shared by Drawer's tools).
    fn toolbar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        use drawer_shell::widgets::{accent_button, icon_button};
        let copied = self.copied_until.is_some_and(|t| Instant::now() < t);
        let p = drawer_shell::style::palette(ui);
        let frame = egui::Frame::new().fill(p.window).inner_margin(egui::Margin::symmetric(12, 0));
        let response = egui::Panel::top("editor toolbar").exact_size(TOOLBAR_HEIGHT).resizable(false).show_separator_line(false).frame(frame).show(ui, |ui| {
            if let Some(split) = &mut self.split {
                match split.bar(ui) {
                    super::split_ui::SplitChoice::Send => actions.push(Action::SplitSend),
                    super::split_ui::SplitChoice::Cancel => actions.push(Action::SplitCancel),
                    super::split_ui::SplitChoice::None => {}
                }
                return;
            }
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let undo_tip = match self.canvas.history.undo_name() {
                    Some(name) => format!("Undo {name} (Ctrl+Z)"),
                    None => "Undo (Ctrl+Z)".into(),
                };
                if icon_button(ui, glyph::UNDO, &undo_tip, self.canvas.history.can_undo()).clicked() {
                    actions.push(Action::Undo);
                }
                let redo_tip = match self.canvas.history.redo_name() {
                    Some(name) => format!("Redo {name} (Ctrl+Y)"),
                    None => "Redo (Ctrl+Y)".into(),
                };
                if icon_button(ui, glyph::REDO, &redo_tip, self.canvas.history.can_redo()).clicked() {
                    actions.push(Action::Redo);
                }
                let (sep, _) = ui.allocate_exact_size(vec2(9.0, 22.0), Sense::hover());
                ui.painter().line_segment([sep.center_top(), sep.center_bottom()], Stroke::new(1.0, p.control_border));
                let label = if copied { "Copied" } else { "Copy" };
                // Editing a Clipmark image, Update Clip is the one accent button.
                if self.clip.is_some() {
                    if accent_button(ui, Some(glyph::CHECK), "Update Clip").on_hover_text("Replace the clip in Clipmark with this picture, and close").clicked() {
                        actions.push(Action::UpdateClip);
                    }
                    if ui.add(labelled(glyph::COPY, label)).on_hover_text("Copy to the clipboard (Ctrl+C)").clicked() {
                        actions.push(Action::Copy);
                    }
                } else if accent_button(ui, Some(glyph::COPY), label).on_hover_text("Copy to the clipboard (Ctrl+C)").clicked() {
                    actions.push(Action::Copy);
                }
                if ui.add(labelled(glyph::SAVE, "Save")).on_hover_text("Save as PNG (Ctrl+S)").clicked() {
                    actions.push(Action::Save);
                }
                self.drag_button(ui, actions);
                if ui.add(labelled(glyph::PIN, "Pin")).on_hover_text("Pin: float this screenshot above all windows").clicked() {
                    actions.push(Action::Pin);
                }
                if ui.add(labelled(glyphs::TEXT, "Copy Text")).on_hover_text("Copy the text in this screenshot").clicked() {
                    actions.push(Action::CopyText);
                }
                if self.clip.is_none() && ui.add(labelled(glyph::SPLIT, "Split Rows")).on_hover_text("Cut a table into one image per row, for Clipmark").clicked() {
                    actions.push(Action::Split);
                }
                // Every button is shown in full: the window is kept at least as wide as the
                // buttons, the gap and the zoom group need (`needed_width`).
                let buttons = ui.cursor().min.x - ui.max_rect().left();
                let zoom = ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), Layout::right_to_left(Align::Center), |ui| self.zoom_control(ui, actions)).inner;
                self.needed_width = toolbar_width(buttons, zoom.width());
            });
        });
        // The line under the toolbar.
        let r = response.response.rect;
        ui.painter().line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(1.0, p.card_border));
        if let Some(t) = self.copied_until {
            match t.checked_duration_since(Instant::now()) {
                Some(left) => ui.ctx().request_repaint_after(left),
                None => self.copied_until = None,
            }
        }
    }

    /// A handle, not a button: pressing it and moving 4 pixels drags the finished image out
    /// (Mac `DragSourceView`).
    fn drag_button(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let response = ui.add(labelled(glyph::DRAG, "Drag").sense(Sense::drag())).on_hover_text("Drag the image into another app");
        let held = response.is_pointer_button_down_on();
        if response.hovered() || held {
            ui.ctx().set_cursor_icon(if held { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        let (origin, pos, down) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos(), i.pointer.primary_down()));
        if held
            && !self.dragged_out
            && let (Some(origin), Some(pos)) = (origin, pos)
            && drag_out_started(origin, pos, ui.ctx().pixels_per_point())
        {
            self.dragged_out = true;
            actions.push(Action::DragOut);
        }
        if !down {
            self.dragged_out = false;
        }
    }

    /// [−][Fit · 46% ▾][+] in one outlined group; the middle opens the presets (Mac
    /// `makeZoomControl`). Laid out right to left.
    fn zoom_control(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) -> Rect {
        let p = drawer_shell::style::palette(ui);
        egui::Frame::new().fill(p.control).stroke(Stroke::new(1.0, p.control_border)).corner_radius(4).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let size = vec2(34.0, 30.0);
            let quiet = |b: Button<'static>| b.frame_when_inactive(false).corner_radius(0).min_size(size);
            if ui.add(quiet(Button::new(icon(glyph::ZOOM_IN, 14.0)))).on_hover_text("Zoom in (Ctrl+=)").clicked() {
                actions.push(Action::ZoomIn);
            }
            let percent = self.percent().round() as i32;
            let text = match self.canvas.zoom_mode {
                ZoomMode::Fit => format!("Fit · {percent}%"),
                ZoomMode::Percent(_) => format!("{percent}%"),
            };
            let button = Button::new((RichText::new(text).size(13.0), icon(glyph::CHEVRON_DOWN, 9.0))).frame_when_inactive(false).corner_radius(0).min_size(vec2(84.0, 30.0));
            let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, |ui| {
                ui.set_min_width(200.0);
                if ui.add(Button::new("Zoom to fit").shortcut_text("Ctrl+9")).clicked() {
                    actions.push(Action::Fit);
                }
                if ui.add(Button::new("Actual size").shortcut_text("Ctrl+0")).clicked() {
                    actions.push(Action::ZoomTo(100.0));
                }
                ui.separator();
                for p in [25.0, 50.0, 100.0, 200.0, 400.0] {
                    if ui.button(format!("{p}%")).clicked() {
                        actions.push(Action::ZoomTo(p));
                    }
                }
            });
            response.on_hover_text("Zoom presets");
            if ui.add(quiet(Button::new(icon(glyph::ZOOM_OUT, 14.0)))).on_hover_text("Zoom out (Ctrl+−)").clicked() {
                actions.push(Action::ZoomOut);
            }
        })
        .response
        .rect
    }

    /// The canvas: the image centred in a scroll area, drawn from tiles, with selection and
    /// crop overlays on top.
    fn canvas_ui(&mut self, ui: &mut egui::Ui, app: &mut AppCtx) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let viewport = ui.available_rect_before_wrap();
        self.viewport = viewport;

        // Ctrl + wheel (and a touchpad pinch) zooms around the pointer.
        let (zoom_delta, hover) = ctx.input(|i| (i.zoom_delta(), i.pointer.hover_pos()));
        if zoom_delta != 1.0
            && !self.confirming
            && let Some(p) = hover.filter(|p| viewport.contains(*p))
        {
            self.zoom(self.percent() * zoom_delta, Some(p));
        }

        let region = self.canvas.region();
        let zoom_px = match self.canvas.zoom_mode {
            ZoomMode::Fit => fit_zoom(region.size(), viewport.size() * ppp, PADDING * ppp, RESERVED_BOTTOM * ppp),
            ZoomMode::Percent(p) => p / 100.0,
        };
        let layout = view::layout(region.size(), zoom_px, ppp, viewport.size(), RESERVED_BOTTOM);
        if let Some((point, at)) = self.anchor.take() {
            self.scroll_to = Some(view::anchored_scroll(&layout, region, zoom_px, ppp, point, at, viewport.size()));
        }
        if let Some(f) = self.debug_scroll.take() {
            self.scroll_to = Some(vec2(0.0, (layout.content.y - viewport.height()).max(0.0) * f));
        }

        let source = egui::scroll_area::ScrollSource { scroll_bar: true, drag: egui::scroll_area::DragScroll::Never, mouse_wheel: true };
        let mut area = egui::ScrollArea::both()
            .id_salt("editor canvas")
            .auto_shrink(false)
            .content_margin(egui::Margin::ZERO)
            .scroll_source(source)
            .animated(false);
        if let Some(offset) = self.scroll_to.take() {
            area = area.scroll_offset(offset);
        }
        let output = area.show(ui, |ui| {
            let (rect, response) = ui.allocate_exact_size(layout.content, Sense::click_and_drag());
            let origin = view::snap(rect.min + layout.image, ppp);
            let view = ViewTransform { zoom_px, origin, region, pixels_per_point: ppp };
            // A soft shadow under the screenshot, so it reads as the document.
            let shadow = egui::Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if self.dark { 120 } else { 36 }) };
            ui.painter().add(shadow.as_shape(view.screen_rect(), 2.0));
            if let Some(split) = &mut self.split {
                split.pointer(&ctx, &response, &view, region);
            } else {
                self.pointer(&ctx, &response, &view);
                self.track_ruler(&ctx, &response, &view);
            }
            if self.split.is_none() && (response.hovered() || self.pressing) {
                ctx.set_cursor_icon(match self.canvas.tool {
                    Tool::Select => egui::CursorIcon::Default,
                    Tool::Text => egui::CursorIcon::Text,
                    _ => egui::CursorIcon::Crosshair,
                });
            }
            self.paint(ui, &view, app);
            if let Some(split) = &self.split {
                split.paint(ui, &view, region);
            }
            view
        });
        self.viewport = output.inner_rect;
        self.view = Some(output.inner);
    }

    /// Mouse input in image pixels: press, drag and release (Mac `mouseDown`/`Dragged`/`Up`).
    fn pointer(&mut self, ctx: &egui::Context, response: &egui::Response, view: &ViewTransform) {
        if self.confirming {
            return;
        }
        let (pressed, down, released, pos, shift, time) = ctx.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.modifiers.shift,
                i.time,
            )
        });
        let Some(pos) = pos else { return };
        let p = view.screen_to_image_unclamped(pos);
        if pressed && !self.pressing && response.hovered() && !self.popup_was_open {
            self.pressing = true;
            let clicks = self.count_clicks(pos, time);
            self.canvas.press(p, clicks, view.zoom_px);
            self.last_pointer = Some(pos);
        }
        if self.pressing {
            let frame = PointerFrame { screen: pos, image: p, down, released, shift };
            self.pressing = continue_press(&mut self.canvas, &mut self.last_pointer, frame, view.zoom_px);
        }
    }

    /// Mac `mouseMoved`/`mouseExited` for the ruler: the pixel under the pointer, and moving
    /// without the button clears the last measured box.
    fn track_ruler(&mut self, ctx: &egui::Context, response: &egui::Response, view: &ViewTransform) {
        if self.canvas.tool != Tool::Ruler {
            self.ruler_hover = None;
            return;
        }
        let (hover, moved) = ctx.input(|i| (i.pointer.hover_pos(), i.pointer.delta() != Vec2::ZERO));
        self.ruler_hover = hover.filter(|_| response.hovered() || self.pressing).map(|p| view.screen_to_image_unclamped(p));
        if moved && !self.pressing {
            self.canvas.measure = None;
        }
    }

    /// 1 for a single press, 2 for the second of a double-click, and so on.
    fn count_clicks(&mut self, pos: Pos2, time: f64) -> u32 {
        let n = match self.last_click {
            Some((t, p, n)) if time - t < 0.5 && p.distance(pos) < 4.0 => n + 1,
            _ => 1,
        };
        self.last_click = Some((time, pos, n));
        n
    }

    /// Marks the tiles the canvas changed since the last call as stale. Returns whether any were.
    fn invalidate_changes(&mut self) -> bool {
        match self.canvas.take_dirty() {
            Dirty::None => return false,
            Dirty::Area(r) => self.tiles.invalidate(Some(r)),
            Dirty::All => self.tiles.invalidate(None),
        }
        true
    }

    fn paint(&mut self, ui: &egui::Ui, view: &ViewTransform, app: &AppCtx) {
        self.invalidate_changes();
        let painter = ui.painter();
        let visible = visible_area(view, painter.clip_rect());
        let annotations = self.canvas.visible_annotations();
        self.tiles.refresh(ui.ctx(), &self.canvas.renderer, &annotations, app.fonts, visible);

        let screen = view.screen_rect();
        let shadow = egui::Shadow { offset: [0, 2], blur: 12, spread: 0, color: Color32::from_black_alpha(89) };
        painter.add(shadow.as_shape(screen, 0.0));
        painter.rect_filled(screen, 0.0, Color32::WHITE);
        self.tiles.paint(painter, view);

        // The selection: an accent-colored outline 4 points outside its bounds, with corner handles.
        if let Some(i) = self.canvas.selected
            && Some(i) != self.canvas.editing()
            && let Some(a) = self.canvas.state.annotations.get(i)
        {
            let r = view.image_rect_to_screen(a.bounds(app.fonts)).expand(4.0);
            let clipped = painter.with_clip_rect(screen.intersect(painter.clip_rect()));
            clipped.rect_stroke(r, 0.0, Stroke::new(1.0, accent()), StrokeKind::Middle);
            for corner in [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()] {
                let handle = Rect::from_center_size(corner, Vec2::splat(6.0));
                clipped.rect_filled(handle, 1.0, Color32::WHITE);
                clipped.rect_stroke(handle, 1.0, Stroke::new(1.0, accent()), StrokeKind::Inside);
            }
        }
        let keep_inside = painter.clip_rect();
        if let Some(crop) = self.canvas.draft_crop {
            paint_crop_draft(painter, view, crop, keep_inside);
        }
        if self.canvas.tool == Tool::Ruler {
            self.paint_ruler(painter, view, keep_inside);
        }
    }

    /// Mac `drawMeasurements`: a dragged box with its size, or the distances from the pixel
    /// under the pointer to where its color ends, in the accent color with end ticks and labels.
    fn paint_ruler(&self, painter: &Painter, view: &ViewTransform, keep_inside: Rect) {
        let stroke = Stroke::new(1.0, accent());
        if let Some(m) = self.canvas.measure {
            let v = view.image_rect_to_screen(m);
            painter.rect_stroke(v, 0.0, stroke, StrokeKind::Middle);
            paint_hud_label(painter, &size_label(m), pos2(v.center().x, v.max.y + 14.0), keep_inside);
            return;
        }
        let Some(p) = self.ruler_hover else { return };
        let Some(reach) = ruler_span(self.canvas.renderer.base(), self.canvas.region(), p) else { return };
        let mid = pos2(p.x.floor() + 0.5, p.y.floor() + 0.5);
        let h1 = view.image_to_screen(pos2(reach.min.x, mid.y));
        let h2 = view.image_to_screen(pos2(reach.max.x, mid.y));
        let v1 = view.image_to_screen(pos2(mid.x, reach.min.y));
        let v2 = view.image_to_screen(pos2(mid.x, reach.max.y));
        painter.line_segment([h1, h2], stroke);
        painter.line_segment([v1, v2], stroke);
        let tick = vec2(0.0, 4.0);
        for end in [h1, h2] {
            painter.line_segment([end - tick, end + tick], stroke);
        }
        for end in [v1, v2] {
            painter.line_segment([end - tick.yx(), end + tick.yx()], stroke);
        }
        let cursor = view.image_to_screen(p);
        paint_hud_label(painter, &px_label(reach.width()), pos2((h1.x + h2.x) / 2.0, cursor.y - 16.0), keep_inside);
        // The vertical distance sits just right of the pointer, its left edge 14 points away.
        let label = px_label(reach.height());
        let width = painter.layout_no_wrap(label.clone(), FontId::proportional(12.0), Color32::WHITE).size().x + 16.0;
        paint_hud_label(painter, &label, pos2(cursor.x + 14.0 + width / 2.0, (v1.y + v2.y) / 2.0), keep_inside);
    }

    /// "Discard this screenshot?" with Discard and Cancel (Mac `windowShouldClose`).
    fn discard_prompt(&mut self, ctx: &egui::Context, app: &mut AppCtx) {
        if !self.confirming {
            return;
        }
        let modal = egui::Modal::new(Id::unique("editor discard")).show(ctx, |ui| {
            ui.set_width(320.0);
            ui.label(RichText::new("Discard this screenshot?").strong().size(16.0));
            ui.add_space(4.0);
            ui.label("Your markup on this screenshot will be lost.");
            ui.add_space(14.0);
            let mut choice = None;
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(Button::new("Cancel").min_size(vec2(80.0, 28.0))).clicked() {
                    choice = Some(false);
                }
                if ui.add(Button::new("Discard").min_size(vec2(80.0, 28.0))).clicked() {
                    choice = Some(true);
                }
            });
            choice
        });
        match modal.inner {
            Some(true) => self.close(app),
            Some(false) => self.confirming = false,
            None if modal.should_close() => self.confirming = false,
            None => {}
        }
    }
}

impl UiWindow<Cropmark> for EditorWindow {
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut AppCtx) {
        let ctx = ui.ctx().clone();
        if !self.started {
            self.started = true;
            // Ctrl + / − / 0 are the editor's zoom, not egui's.
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
        }
        if let Some(path) = self.save_to.take() {
            self.write(path, app);
        }
        if let Some(into) = self.debug_split.take() {
            self.start_split(app);
            if into && let Some(split) = &mut self.split {
                split.into = crate::split::collections().first().map(|c| c.id);
                split.header = super::split_ui::Header::Skip;
            }
        }
        self.frames += 1;
        // A harness script runs a line at the start of each frame after the first, so the
        // frame draws what it did.
        if self.frames > 1
            && let Some(run) = &mut self.script
            && !run.finished()
        {
            for line in run.step(&mut self.canvas, app.fonts) {
                println!("{line}");
            }
            ctx.request_repaint();
        }
        self.popup_was_open = egui::Popup::is_any_open(&ctx);
        let mut actions = Vec::new();
        self.keys(&ctx, &mut actions);
        self.toolbar(ui, &mut actions);
        // Split Rows' bar fits itself to the width; the normal toolbar sets the minimum.
        if self.split.is_none() && (self.needed_width - self.min_width).abs() >= 1.0 {
            self.min_width = self.needed_width;
            app.events.push(AppEvent::EditorMinWidth { window: app.window, width: self.min_width });
        }
        // Zooms apply before the canvas lays out, so this frame shows them; the rest after.
        let (zooms, actions): (Vec<Action>, Vec<Action>) = actions.into_iter().partition(Action::is_zoom);
        for a in zooms {
            self.act(a, app);
        }

        self.dark = ui.visuals().dark_mode;
        let bg = drawer_shell::style::palette_for(self.dark).canvas;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(bg)).show(ui, |ui| {
            self.canvas_ui(ui, app);
            if let Some(view) = self.view {
                match text_field::show(ui, &mut self.canvas, &view) {
                    TextFieldResult::Commit => self.canvas.commit_text(),
                    TextFieldResult::Discard => self.canvas.discard_text(),
                    TextFieldResult::None => {}
                }
            }
        });
        if self.split.is_none() {
            palette::palette(ui, &mut self.canvas, &mut self.hint);
        } else {
            split_hint(ui);
        }
        self.discard_prompt(&ctx, app);

        for a in actions {
            if !self.closed {
                self.act(a, app);
            }
        }
        // The text field, palette and toolbar act after the canvas has painted: what they
        // changed is drawn next frame.
        if self.invalidate_changes() {
            ctx.request_repaint();
        }
        // The size is remembered between editors (Mac `annotationSize`).
        if self.canvas.size != self.remembered_size {
            self.remembered_size = self.canvas.size;
            app.settings.annotation_size = self.canvas.size;
        }
    }

    fn close_requested(&mut self, _app: &mut AppCtx) -> bool {
        if self.closed || !needs_confirmation(&mut self.canvas, self.clean) {
            self.closed = true;
            true
        } else {
            self.confirming = true;
            false
        }
    }

    fn clear_color(&self) -> [f32; 4] {
        let c = drawer_shell::style::palette_for(self.dark).canvas;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }

    fn frame_done(&mut self, work: Duration) {
        if let Some(run) = &mut self.script {
            run.frame_done(work);
        }
    }

    /// New tiles render and upload again as they come into view; the new context gets the
    /// editor's options again on the next frame.
    fn gpu_reset(&mut self) {
        self.tiles = Tiles::new(self.canvas.renderer.size());
        self.started = false;
    }
}

/// Mac `windowShouldClose`: whether closing must ask first, because there's markup that wasn't
/// copied or saved since `clean` (the change count then). The text being typed is committed
/// first, so it counts, and it's kept if the user cancels.
fn needs_confirmation(canvas: &mut Canvas, clean: u64) -> bool {
    canvas.commit_text();
    canvas.history.change_count() != clean
}

/// While splitting, a hint where the palette was.
fn split_hint(ui: &egui::Ui) {
    let ctx = ui.ctx();
    let rect = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("split hint")));
    let text = "Drag a line to move it  ·  Click to add one  ·  Right-click a line to remove it  ·  Enter sends  ·  Esc cancels";
    let galley = painter.layout_no_wrap(text.to_string(), egui::FontId::proportional(12.5), Color32::WHITE);
    let size = galley.size() + vec2(28.0, 14.0);
    let pill = Rect::from_center_size(egui::pos2(rect.center().x, rect.bottom() - palette::MARGIN - size.y / 2.0), size);
    painter.rect_filled(pill, size.y / 2.0, Color32::from_black_alpha(190));
    painter.galley(pill.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

/// A toolbar button: icon and label.
fn labelled(glyph: char, label: &str) -> Button<'static> {
    Button::new((icon(glyph, 15.0), RichText::new(label.to_string()).size(14.0))).corner_radius(4).min_size(vec2(0.0, 32.0))
}

/// Mac `drawCropDraft`: the image dimmed outside the crop being dragged, a light edge, white
/// crop marks and the size below.
fn paint_crop_draft(painter: &Painter, view: &ViewTransform, crop: Rect, keep_inside: Rect) {
    let c = view.image_rect_to_screen(crop);
    for strip in outside(view.screen_rect(), c) {
        if strip.is_positive() {
            painter.rect_filled(strip, 0.0, Color32::from_black_alpha(115)); // 45%
        }
    }
    painter.rect_stroke(c.expand(0.5), 0.0, Stroke::new(1.0, Color32::from_white_alpha(191)), StrokeKind::Middle);
    paint_crop_marks(painter, c, Color32::WHITE, 2.0, 14.0, 4.0);
    paint_hud_label(painter, &size_label(crop), pos2(c.center().x, c.max.y + 30.0), keep_inside);
}

/// The ruler's reach from the pixel under `p` (image pixels): how far its color continues
/// left, right, up and down (Mac `PixelBuffer.span`, ±12 per channel), clipped to `region`.
/// Right and bottom are one past the last pixel. `None` outside the region.
fn ruler_span(base: &image::RgbaImage, region: Rect, p: Pos2) -> Option<Rect> {
    let inside = p.x >= region.min.x && p.y >= region.min.y && p.x < region.max.x && p.y < region.max.y;
    if !inside || p.x >= base.width() as f32 || p.y >= base.height() as f32 {
        return None;
    }
    let s = crate::annotations::pixels::span(base, p.x as u32, p.y as u32, 12);
    let reach = Rect::from_min_max(Pos2::new(s.left as f32, s.top as f32), Pos2::new(s.right as f32 + 1.0, s.bottom as f32 + 1.0));
    Some(reach.intersect(region))
}

/// A ruler distance: "37 px".
fn px_label(pixels: f32) -> String {
    format!("{} px", pixels as i64)
}

/// A measured or cropped size: "120 × 80 px".
fn size_label(r: Rect) -> String {
    format!("{} × {} px", r.width() as i64, r.height() as i64)
}

/// The four strips of `outer` around `inner` (top, bottom, left, right), for dimming.
fn outside(outer: Rect, inner: Rect) -> [Rect; 4] {
    let inner = inner.intersect(outer);
    [
        Rect::from_min_max(outer.min, Pos2::new(outer.max.x, inner.min.y)),
        Rect::from_min_max(Pos2::new(outer.min.x, inner.max.y), outer.max),
        Rect::from_min_max(Pos2::new(outer.min.x, inner.min.y), Pos2::new(inner.min.x, inner.max.y)),
        Rect::from_min_max(Pos2::new(inner.max.x, inner.min.y), Pos2::new(outer.max.x, inner.max.y)),
    ]
}

/// A press on the Drag button becomes a drag once it has moved 4 physical pixels.
fn drag_out_started(origin: Pos2, pos: Pos2, pixels_per_point: f32) -> bool {
    origin.distance(pos) * pixels_per_point >= 4.0
}

/// Saved files always end in .png (names have dots, so it's added rather than swapped in).
fn with_png_extension(path: PathBuf) -> PathBuf {
    let is_png = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if is_png { path } else { PathBuf::from(format!("{}.png", path.display())) }
}

/// The editor's HWND as a dialog parent, for rfd on a worker thread.
struct Parent(isize);

impl winit::raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<winit::raw_window_handle::WindowHandle<'_>, winit::raw_window_handle::HandleError> {
        use winit::raw_window_handle::{HandleError, RawWindowHandle, Win32WindowHandle, WindowHandle};
        let hwnd = std::num::NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        // SAFETY: nothing is borrowed: rfd copies the raw HWND out at once (`set_parent`), and
        // a window that has since closed only makes Windows show the dialog without an owner.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(hwnd))) })
    }
}

impl winit::raw_window_handle::HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<winit::raw_window_handle::DisplayHandle<'_>, winit::raw_window_handle::HandleError> {
        Ok(winit::raw_window_handle::DisplayHandle::windows())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: PixelRect = PixelRect { x: 0, y: 0, w: 1920, h: 1040 };

    #[test]
    fn small_captures_open_at_natural_size() {
        let (w, h) = client_size((800, 500), 1.0, WORK);
        assert_eq!(w, 840);
        assert_eq!(h, 500 + 40 + (RESERVED_BOTTOM + TOOLBAR_HEIGHT) as u32);
    }
    #[test]
    fn tiny_captures_get_the_minimum() {
        assert_eq!(client_size((50, 30), 1.0, WORK), (740, 440));
        assert_eq!(client_size((50, 30), 1.5, PixelRect { w: 3840, h: 2100, ..WORK }), (1110, 660));
    }
    #[test]
    fn huge_captures_are_limited_to_the_work_area() {
        assert_eq!(client_size((5000, 9000), 1.0, WORK), (1728, 884));
    }
    #[test]
    fn natural_size_scales_its_margins_with_the_monitor() {
        let (w, _) = client_size((2000, 500), 2.0, PixelRect { w: 3840, h: 2100, ..WORK });
        assert_eq!(w, 2080);
    }
    #[test]
    fn placement_centres_the_frame_on_the_work_area() {
        let r = placement((1000, 600), (8, 31, 8, 8), PixelRect { x: 100, y: 0, w: 1920, h: 1040 });
        assert_eq!(r, PixelRect { x: 100 + (1920 - 1016) / 2, y: (1040 - 639) / 2, w: 1000, h: 600 });
    }
    #[test]
    fn the_narrowest_editor_shows_every_button_and_the_whole_palette() {
        let palette_w = (palette::WIDTH + 2.0 * palette::MARGIN).ceil();
        assert_eq!(toolbar_width(300.0, 160.0), palette_w, "a short toolbar: the palette decides");
        assert_eq!(toolbar_width(700.0, 170.0), 700.0 + 16.0 + 170.0 + 24.0, "a long one: the buttons, gap, zoom and margins");
        assert!(toolbar_width(700.0, 170.0) > palette_w);
    }

    #[test]
    fn palette_fits_the_smallest_window() {
        assert!(palette::WIDTH + 2.0 * 4.0 <= MIN_SIZE.0, "{}", palette::WIDTH);
    }
    #[test]
    fn saved_files_end_in_png() {
        let p = |s: &str| with_png_extension(PathBuf::from(s));
        assert_eq!(p(r"C:\f\Screenshot 2026-11-30 at 21.05.09"), PathBuf::from(r"C:\f\Screenshot 2026-11-30 at 21.05.09.png"));
        assert_eq!(p(r"C:\f\a.PNG"), PathBuf::from(r"C:\f\a.PNG"));
    }
    #[test]
    fn placement_never_starts_above_the_work_area() {
        let r = placement((1000, 1100), (8, 31, 8, 8), WORK);
        assert_eq!(r.y, 0);
    }

    // Task 15.

    #[test]
    fn closing_while_typing_keeps_the_text_and_asks_first() {
        use crate::editor::canvas::tests::canvas;
        let mut c = canvas(1.);
        c.set_tool(Tool::Text);
        c.press(egui::pos2(20., 20.), 1, 1.);
        c.set_text("note");
        assert!(needs_confirmation(&mut c, 0), "typed text is markup");
        assert_eq!(c.state.annotations.len(), 1, "kept if the user cancels");
        assert_eq!(c.text_edit(), None);
        // Nothing typed and nothing changed since the last copy: no question.
        assert!(!needs_confirmation(&mut c, 1));
        let mut c = canvas(1.);
        assert!(!needs_confirmation(&mut c, 0));
    }

    /// 20 × 20 black with a white square covering x, y in 5..15.
    fn square() -> image::RgbaImage {
        image::RgbaImage::from_fn(20, 20, |x, y| {
            let white = (5..15).contains(&x) && (5..15).contains(&y);
            image::Rgba(if white { [255, 255, 255, 255] } else { [0, 0, 0, 255] })
        })
    }

    #[test]
    fn ruler_span_is_clipped_to_the_region() {
        use egui::pos2;
        let full = Rect::from_min_size(Pos2::ZERO, vec2(20., 20.));
        assert_eq!(ruler_span(&square(), full, pos2(8.5, 8.5)), Some(Rect::from_min_max(pos2(5., 5.), pos2(15., 15.))));
        let crop = Rect::from_min_max(pos2(7., 0.), pos2(20., 12.));
        assert_eq!(ruler_span(&square(), crop, pos2(8.5, 8.5)), Some(Rect::from_min_max(pos2(7., 5.), pos2(15., 12.))));
        assert_eq!(ruler_span(&square(), crop, pos2(3., 8.)), None);
        assert_eq!(ruler_span(&square(), full, pos2(20., 8.)), None);
    }
    #[test]
    fn ruler_and_crop_labels_are_in_pixels() {
        use egui::pos2;
        assert_eq!(px_label(37.0), "37 px");
        assert_eq!(size_label(Rect::from_min_max(pos2(10.4, 5.), pos2(130.9, 85.5))), "120 × 80 px");
    }
    #[test]
    fn crop_dimming_covers_everything_but_the_crop() {
        use egui::pos2;
        let outer = Rect::from_min_size(Pos2::ZERO, vec2(100., 100.));
        let inner = Rect::from_min_max(pos2(20., 30.), pos2(60., 70.));
        let strips = outside(outer, inner);
        assert_eq!(strips.iter().map(|r| r.area()).sum::<f32>(), 100. * 100. - 40. * 40.);
        assert!(strips.iter().all(|r| outer.contains_rect(*r) && !r.intersect(inner).is_positive()), "{strips:?}");
    }
    /// Task 14 M2: the button comes up in the same frame as the last move. The drag ends where
    /// it came up, not where the previous frame left it.
    #[test]
    fn a_quick_drag_ends_where_the_button_came_up() {
        use crate::annotations::model::Shape;
        use crate::editor::canvas::tests::canvas;
        use egui::pos2;
        let frame = |at: Pos2, down: bool, released: bool| PointerFrame { screen: at, image: at, down, released, shift: false };
        let ends_at = |c: &Canvas| match &c.state.annotations[..] {
            [a] => match a.shape {
                Shape::Box(r) => r.max,
                ref other => panic!("not a box: {other:?}"),
            },
            other => panic!("{} annotations", other.len()),
        };
        // A flick: pressed, then released 50 px away with no frame in between.
        let mut c = canvas(1.);
        c.set_tool(Tool::Box);
        c.press(pos2(10., 10.), 1, 1.);
        let mut last = Some(pos2(10., 10.));
        assert!(!continue_press(&mut c, &mut last, frame(pos2(60., 60.), false, true), 1.));
        assert_eq!(ends_at(&c), pos2(60., 60.));
        // A drag whose last frame moved on and released.
        let mut c = canvas(1.);
        c.set_tool(Tool::Box);
        c.press(pos2(10., 10.), 1, 1.);
        let mut last = Some(pos2(10., 10.));
        assert!(continue_press(&mut c, &mut last, frame(pos2(30., 30.), true, false), 1.));
        assert!(!continue_press(&mut c, &mut last, frame(pos2(45., 50.), false, true), 1.));
        assert_eq!(ends_at(&c), pos2(45., 50.));
    }
    #[test]
    fn a_click_still_adds_nothing() {
        use crate::editor::canvas::tests::canvas;
        use egui::pos2;
        let mut c = canvas(1.);
        c.set_tool(Tool::Box);
        c.press(pos2(10., 10.), 1, 1.);
        let mut last = Some(pos2(10., 10.));
        let up = PointerFrame { screen: pos2(10., 10.), image: pos2(10., 10.), down: false, released: true, shift: false };
        assert!(!continue_press(&mut c, &mut last, up, 1.));
        assert!(c.state.annotations.is_empty());
    }
    #[test]
    fn drag_out_starts_after_4_physical_pixels() {
        use egui::pos2;
        assert!(!drag_out_started(pos2(10., 10.), pos2(13., 10.), 1.0));
        assert!(drag_out_started(pos2(10., 10.), pos2(10., 14.), 1.0));
        assert!(!drag_out_started(pos2(10., 10.), pos2(12.5, 10.), 1.5));
        assert!(drag_out_started(pos2(10., 10.), pos2(12.7, 10.), 1.5));
    }
}
