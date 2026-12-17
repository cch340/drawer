//! Pins: a screenshot floating above other windows in a software-drawn layered window.
//! Drag to move, wheel to resize, double-click, Esc or the corner ✕ to close, right-click for
//! options. Port of the Mac `PinWindowController`.

use crate::PixelRect;
use crate::Screenshot;
use crate::app::events::AppEvent;
use crate::capture::screen::MonitorInfo;
use crate::ui::layered::{LayeredInput, LayeredWindow};
use image::RgbaImage;
use winit::event_loop::EventLoopProxy;

const VK_ESCAPE: u16 = 0x1B;

/// What the app should do after a pin handled an input.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PinAction {
    None,
    Close,
    Copy,
    /// Show the right-click menu at this client position.
    ShowMenu(i32, i32),
}

/// A choice from the pin's right-click menu.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuAction {
    Copy,
    /// Opacity in percent: 100, 75, 50 or 25.
    Opacity(u8),
    ActualSize,
    Close,
}

pub const OPACITIES: [u8; 4] = [100, 75, 50, 25];

/// The natural size (1:1), shrunk to fit 80% of the work area if it's larger.
pub fn initial_pin_size(image: (u32, u32), work: PixelRect) -> (u32, u32) {
    let (w, h) = (image.0.max(1) as f32, image.1.max(1) as f32);
    let fit = (0.8 * work.w as f32 / w).min(0.8 * work.h as f32 / h).min(1.0);
    (((w * fit).round() as u32).max(1), ((h * fit).round() as u32).max(1))
}

/// The size after `notches` of wheel, keeping the aspect ratio. At most 4x natural and never
/// bigger than `cap` (the virtual screen), so a pin never needs more than a screen of pixels;
/// at least 60 px wide (times `scale`).
pub fn resized(current: (f32, f32), natural: (f32, f32), notches: f32, scale: f32, cap: (f32, f32)) -> (f32, f32) {
    let factor = 1.0 + notches * 0.1;
    let min = 60.0 * scale;
    let max = (natural.0 * 4.0).min(cap.0).min(cap.1 * natural.0 / natural.1).max(min);
    let width = (current.0 * factor).clamp(min.min(max), max);
    (width, width * natural.1 / natural.0)
}

/// Radius of the close button's circle and its distance from the top-right corner.
fn close_geometry(width: f32, scale: f32) -> ((f32, f32), f32) {
    let r = 11.0 * scale;
    ((width - 8.0 * scale - r, 8.0 * scale + r), r)
}

/// The pin's pixels: the image scaled bilinearly with rounded corners, a faint border, the ✕
/// button while hovering, and the whole thing at `opacity` (0–255).
pub fn render_pin(image: &RgbaImage, size: (u32, u32), hover: bool, opacity: u8, scale: f32) -> tiny_skia::Pixmap {
    let mut out = render_base(image, size, scale);
    if hover {
        draw_close_button(&mut out, scale);
    }
    apply_opacity(&mut out, opacity);
    out
}

/// The image scaled to `size` with rounded corners and the border: the costly part of a pin.
pub fn render_base(image: &RgbaImage, size: (u32, u32), scale: f32) -> tiny_skia::Pixmap {
    use tiny_skia::{FillRule, FilterQuality, Paint, Pattern, Pixmap, Rect, SpreadMode, Stroke, Transform};
    let (w, h) = (size.0.max(1), size.1.max(1));
    let mut out = Pixmap::new(w, h).expect("pin has a size");
    // Scale first (a triangle filter averages when shrinking), then draw as a pattern so the
    // corners get anti-aliased edges.
    let scaled = if image.dimensions() == (w, h) {
        std::borrow::Cow::Borrowed(image)
    } else {
        std::borrow::Cow::Owned(image::imageops::resize(image, w, h, image::imageops::FilterType::Triangle))
    };
    let mut src = Pixmap::new(w, h).expect("pin has a size");
    for (d, s) in src.data_mut().chunks_exact_mut(4).zip(scaled.pixels()) {
        let a = s.0[3] as u32;
        let mul = |c: u8| ((c as u32 * a + 127) / 255) as u8;
        d.copy_from_slice(&[mul(s.0[0]), mul(s.0[1]), mul(s.0[2]), s.0[3]]);
    }
    let radius = 8.0 * scale;
    let full = Rect::from_xywh(0.0, 0.0, w as f32, h as f32).expect("valid rect");
    if let Some(path) = crate::ui::toast::capsule_path(full, radius) {
        let paint = Paint {
            anti_alias: true,
            shader: Pattern::new(src.as_ref(), SpreadMode::Pad, FilterQuality::Nearest, 1.0, Transform::identity()),
            ..Paint::default()
        };
        out.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    // A 1 px border, 25% black, drawn inside the edge.
    if w > 2
        && h > 2
        && let Some(inner) = Rect::from_xywh(0.5, 0.5, w as f32 - 1.0, h as f32 - 1.0)
        && let Some(path) = crate::ui::toast::capsule_path(inner, (radius - 0.5).max(0.0))
    {
        let mut paint = Paint::default();
        paint.set_color_rgba8(0, 0, 0, 64);
        paint.anti_alias = true;
        out.stroke_path(&path, &paint, &Stroke { width: 1.0, ..Stroke::default() }, Transform::identity(), None);
    }
    out
}

fn draw_close_button(out: &mut tiny_skia::Pixmap, scale: f32) {
    use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Stroke, Transform};
    {
        let ((cx, cy), r) = close_geometry(out.width() as f32, scale);
        let mut disc = Paint::default();
        disc.set_color_rgba8(0, 0, 0, 140);
        disc.anti_alias = true;
        if let Some(circle) = PathBuilder::from_circle(cx, cy, r) {
            out.fill_path(&circle, &disc, FillRule::Winding, Transform::identity(), None);
        }
        let d = 4.0 * scale;
        let mut cross = PathBuilder::new();
        cross.move_to(cx - d, cy - d);
        cross.line_to(cx + d, cy + d);
        cross.move_to(cx + d, cy - d);
        cross.line_to(cx - d, cy + d);
        if let Some(path) = cross.finish() {
            let mut white = Paint::default();
            white.set_color_rgba8(255, 255, 255, 255);
            white.anti_alias = true;
            let stroke = Stroke { width: 2.0 * scale, line_cap: LineCap::Round, ..Stroke::default() };
            out.stroke_path(&path, &white, &stroke, Transform::identity(), None);
        }
    }
}

fn apply_opacity(out: &mut tiny_skia::Pixmap, opacity: u8) {
    if opacity < 255 {
        for b in out.data_mut() {
            *b = ((*b as u32 * opacity as u32 + 127) / 255) as u8;
        }
    }
}

/// The last `render_base`, kept while the size stays the same (hover and opacity changes
/// do not need the image resampled again).
#[derive(Default)]
pub struct BaseCache {
    cached: Option<((u32, u32), tiny_skia::Pixmap)>,
    /// How many times the base was rendered (for tests).
    pub renders: u32,
}

impl BaseCache {
    pub fn get(&mut self, image: &RgbaImage, size: (u32, u32), scale: f32) -> &tiny_skia::Pixmap {
        if self.cached.as_ref().is_none_or(|(s, _)| *s != size) {
            self.cached = Some((size, render_base(image, size, scale)));
            self.renders += 1;
        }
        &self.cached.as_ref().expect("just filled").1
    }
}

/// The virtual screen size in physical pixels.
fn virtual_screen() -> (f32, f32) {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
    (w.max(1) as f32, h.max(1) as f32)
}

/// The menu item id for a pin's action, such as `pin:3:opacity:75`.
pub fn menu_id(pin: u32, action: MenuAction) -> String {
    match action {
        MenuAction::Copy => format!("pin:{pin}:copy"),
        MenuAction::Opacity(p) => format!("pin:{pin}:opacity:{p}"),
        MenuAction::ActualSize => format!("pin:{pin}:actual"),
        MenuAction::Close => format!("pin:{pin}:close"),
    }
}

/// The inverse of `menu_id`; `None` for ids that aren't a pin's (the tray's, for instance).
pub fn parse_menu_id(id: &str) -> Option<(u32, MenuAction)> {
    let mut parts = id.split(':');
    if parts.next()? != "pin" {
        return None;
    }
    let pin = parts.next()?.parse().ok()?;
    let action = match parts.next()? {
        "copy" => MenuAction::Copy,
        "actual" => MenuAction::ActualSize,
        "close" => MenuAction::Close,
        "opacity" => MenuAction::Opacity(parts.next()?.parse().ok()?),
        _ => return None,
    };
    parts.next().is_none().then_some((pin, action))
}

/// What a pin did with one input.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Reaction {
    pub action: PinAction,
    pub begin_move: bool,
    pub redraw: bool,
    /// Start the short timer that draws after a burst of wheel notches.
    pub start_timer: bool,
}

/// A pin's state without its window.
pub struct PinModel {
    natural: (f32, f32),
    size: (f32, f32),
    opacity: u8,
    hover: bool,
    scale: f32,
    cap: (f32, f32),
    /// A resize is waiting for the timer to draw it.
    pending: bool,
}

impl PinModel {
    pub fn new(image: (u32, u32), work: PixelRect, scale: f32, cap: (f32, f32)) -> PinModel {
        let (w, h) = initial_pin_size(image, work);
        PinModel {
            natural: (image.0.max(1) as f32, image.1.max(1) as f32),
            size: (w as f32, h as f32),
            opacity: 100,
            hover: false,
            scale,
            cap,
            pending: false,
        }
    }

    pub fn size(&self) -> (u32, u32) {
        (self.size.0.round().max(1.0) as u32, self.size.1.round().max(1.0) as u32)
    }

    pub fn opacity_percent(&self) -> u8 {
        self.opacity
    }

    /// The opacity as a 0–255 byte.
    pub fn opacity_byte(&self) -> u8 {
        ((self.opacity as u32 * 255 + 50) / 100) as u8
    }

    pub fn hover(&self) -> bool {
        self.hover
    }

    fn on_close_button(&self, x: i32, y: i32) -> bool {
        let ((cx, cy), r) = close_geometry(self.size.0, self.scale);
        let (dx, dy) = (x as f32 - cx, y as f32 - cy);
        dx * dx + dy * dy <= r * r
    }

    fn set_hover(&mut self, hover: bool) -> bool {
        let changed = self.hover != hover;
        self.hover = hover;
        changed
    }

    pub fn input(&mut self, input: LayeredInput) -> Reaction {
        let mut r = Reaction { action: PinAction::None, begin_move: false, redraw: false, start_timer: false };
        match input {
            LayeredInput::Down { x, y } => {
                if self.on_close_button(x, y) {
                    r.action = PinAction::Close;
                } else {
                    r.begin_move = true;
                }
            }
            LayeredInput::DoubleClick { .. } => r.action = PinAction::Close,
            LayeredInput::Key { vk } if vk == VK_ESCAPE => r.action = PinAction::Close,
            LayeredInput::Wheel { notches, .. } if notches != 0.0 => {
                self.size = resized(self.size, self.natural, notches, self.scale, self.cap);
                // Draw once per burst of notches, from the timer.
                r.start_timer = !self.pending;
                self.pending = true;
            }
            LayeredInput::Timer => r.redraw = std::mem::take(&mut self.pending),
            LayeredInput::Move { .. } => r.redraw = self.set_hover(true),
            LayeredInput::Leave => r.redraw = self.set_hover(false),
            LayeredInput::RightClick { x, y } => r.action = PinAction::ShowMenu(x, y),
            _ => {}
        }
        // Any draw shows the current size and (in `Pin`) stops the wheel timer.
        self.pending &= !r.redraw;
        r
    }

    /// A choice from the right-click menu.
    pub fn menu(&mut self, action: MenuAction) -> Reaction {
        let mut r = Reaction { action: PinAction::None, begin_move: false, redraw: false, start_timer: false };
        match action {
            MenuAction::Copy => r.action = PinAction::Copy,
            MenuAction::Close => r.action = PinAction::Close,
            MenuAction::Opacity(p) => {
                self.opacity = p.clamp(1, 100);
                r.redraw = true;
            }
            MenuAction::ActualSize => {
                let fit = (self.cap.0 / self.natural.0).min(self.cap.1 / self.natural.1).min(1.0);
                self.size = (self.natural.0 * fit, self.natural.1 * fit);
                r.redraw = true;
            }
        }
        self.pending &= !r.redraw;
        r
    }
}

pub struct Pin {
    pub id: u32,
    window: LayeredWindow,
    image: RgbaImage,
    scale: f32,
    model: PinModel,
    base: BaseCache,
}

impl Pin {
    /// A pin centred on the monitor's work area, drawn but not yet shown (see `show`).
    pub fn new(id: u32, shot: Screenshot, monitor: &MonitorInfo, proxy: EventLoopProxy<AppEvent>) -> Pin {
        let model = PinModel::new(shot.image.dimensions(), monitor.work, monitor.scale, virtual_screen());
        let (w, h) = model.size();
        let rect = PixelRect {
            x: monitor.work.x + (monitor.work.w as i32 - w as i32) / 2,
            y: monitor.work.y + (monitor.work.h as i32 - h as i32) / 2,
            w,
            h,
        };
        // Not click-through: a click gives it focus, so Esc reaches it.
        let window = LayeredWindow::new(id, rect, false, proxy);
        let mut pin = Pin { id, window, image: shot.image, scale: monitor.scale, model, base: BaseCache::default() };
        pin.draw();
        pin
    }

    pub fn show(&self, activate: bool) {
        self.window.show(activate);
    }

    pub fn hwnd(&self) -> windows::Win32::Foundation::HWND {
        self.window.hwnd()
    }

    pub fn rect(&self) -> PixelRect {
        self.window.rect()
    }

    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn opacity_percent(&self) -> u8 {
        self.model.opacity_percent()
    }

    /// Draws at the window's current top-left corner, so resizing keeps it in place.
    fn draw(&mut self) {
        let base = self.base.get(&self.image, self.model.size(), self.scale);
        let at = self.window.rect();
        // Opacity is the window constant alpha, so it never costs a re-render.
        let opacity = self.model.opacity_byte();
        if self.model.hover() {
            let mut with_button = base.clone();
            draw_close_button(&mut with_button, self.scale);
            self.window.update(&with_button, (at.x, at.y), opacity);
        } else {
            self.window.update(base, (at.x, at.y), opacity);
        }
    }

    fn react(&mut self, r: Reaction) -> PinAction {
        if r.begin_move {
            self.window.begin_move();
        }
        if r.start_timer {
            self.window.set_timer(16);
        }
        if r.redraw {
            self.window.kill_timer();
            self.draw();
        }
        r.action
    }

    pub fn input(&mut self, i: LayeredInput) -> PinAction {
        let r = self.model.input(i);
        self.react(r)
    }

    /// Applies a right-click menu choice.
    pub fn menu_action(&mut self, action: MenuAction) -> PinAction {
        let r = self.model.menu(action);
        self.react(r)
    }

    /// Shows the right-click menu at a client position. Returns when the menu closes; the
    /// choice arrives later as a menu event (`menu_id`).
    pub fn show_menu(&self, x: i32, y: i32) {
        use tray_icon::menu::{CheckMenuItem, ContextMenu, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
        let id = |a| MenuId::new(menu_id(self.id, a));
        let menu = Menu::new();
        let opacity = Submenu::new("Opacity", true);
        for p in OPACITIES {
            let checked = self.model.opacity_percent() == p;
            let _ = opacity.append(&CheckMenuItem::with_id(id(MenuAction::Opacity(p)), format!("{p}%"), true, checked, None));
        }
        let _ = menu.append(&MenuItem::with_id(id(MenuAction::Copy), "Copy", true, None));
        let _ = menu.append(&opacity);
        let _ = menu.append(&MenuItem::with_id(id(MenuAction::ActualSize), "Actual Size", true, None));
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&MenuItem::with_id(id(MenuAction::Close), "Close", true, None));
        let position = tray_icon::dpi::PhysicalPosition::new(x as f64, y as f64);
        // SAFETY: the window handle is this pin's own, alive for the call.
        unsafe {
            menu.show_context_menu_for_hwnd(self.window.hwnd().0 as isize, Some(position.into()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn solid(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([200, 50, 50, 255]))
    }
    const WORK: PixelRect = PixelRect { x: 0, y: 0, w: 2560, h: 1400 };

    #[test]
    fn pin_opens_at_capture_size_or_80_percent() {
        assert_eq!(initial_pin_size((800, 600), WORK), (800, 600));
        assert_eq!(initial_pin_size((4000, 1000), WORK), (2048, 512));
    }

    #[test]
    fn wheel_resizes_within_limits() {
        assert_eq!(resized((400., 300.), (400., 300.), 1.0, 1.0, BIG), (440., 330.));
        assert_eq!(resized((70., 52.5), (400., 300.), -5.0, 1.0, BIG).0, 60.);
        assert_eq!(resized((1590., 1192.5), (400., 300.), 5.0, 1.0, BIG).0, 1600.);
    }

    const BIG: (f32, f32) = (100_000., 100_000.);

    #[test]
    fn size_is_capped_at_the_virtual_screen() {
        // Width cap.
        assert_eq!(resized((900., 675.), (400., 300.), 5.0, 1.0, (1000., 5000.)).0, 1000.);
        // Height cap: 500 tall allows 666.67 wide at 4:3.
        let (w, h) = resized((600., 450.), (400., 300.), 5.0, 1.0, (5000., 500.));
        assert!((h - 500.).abs() < 0.01 && (w - 666.67).abs() < 0.01);
        // The 60 px minimum still wins over a tiny cap.
        assert_eq!(resized((100., 75.), (400., 300.), -9.0, 1.0, (50., 50.)).0, 60.);
    }

    #[test]
    fn actual_size_respects_the_cap() {
        let mut m = PinModel::new((4000, 3000), WORK, 1.0, (2000., 2000.));
        m.menu(MenuAction::ActualSize);
        assert_eq!(m.size(), (2000, 1500));
    }

    #[test]
    fn wheel_burst_draws_once() {
        let mut m = model();
        let mut redraws = 0;
        let mut timers = 0;
        for _ in 0..5 {
            let r = m.input(LayeredInput::Wheel { notches: 1.0, x: 0, y: 0 });
            redraws += r.redraw as u32;
            timers += r.start_timer as u32;
        }
        assert_eq!((redraws, timers), (0, 1));
        assert!(m.input(LayeredInput::Timer).redraw);
        assert!(!m.input(LayeredInput::Timer).redraw);
        assert_eq!(m.size(), (644, 483)); // 400 * 1.1^5 = 644.2
    }

    #[test]
    fn any_redraw_settles_a_pending_wheel_resize() {
        let mut m = model();
        assert!(m.input(LayeredInput::Wheel { notches: 1.0, x: 0, y: 0 }).start_timer);
        // A hover redraw before the timer fires draws the new size and kills the timer.
        assert!(m.input(LayeredInput::Move { x: 1, y: 1 }).redraw);
        // So the next notch must start the timer again, and a stray timer tick draws nothing.
        assert!(m.input(LayeredInput::Wheel { notches: 1.0, x: 0, y: 0 }).start_timer);
        assert!(m.input(LayeredInput::Timer).redraw);
        // The same for a menu redraw.
        m.input(LayeredInput::Wheel { notches: 1.0, x: 0, y: 0 });
        assert!(m.menu(MenuAction::Opacity(50)).redraw);
        assert!(m.input(LayeredInput::Wheel { notches: 1.0, x: 0, y: 0 }).start_timer);
    }

    #[test]
    fn base_is_rendered_once_per_size() {
        let img = solid(200, 100);
        let mut cache = BaseCache::default();
        cache.get(&img, (100, 50), 1.0);
        cache.get(&img, (100, 50), 1.0); // hover or opacity changes ask again
        assert_eq!(cache.renders, 1);
        cache.get(&img, (120, 60), 1.0);
        assert_eq!(cache.renders, 2);
    }

    #[test]
    fn pin_has_rounded_transparent_corners() {
        let p = render_pin(&solid(200, 100), (200, 100), false, 255, 1.0);
        assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0);
        assert_eq!(p.pixel(100, 50).unwrap().alpha(), 255);
    }

    #[test]
    fn opacity_applies() {
        let p = render_pin(&solid(200, 100), (200, 100), false, 128, 1.0);
        assert!((p.pixel(100, 50).unwrap().alpha() as i32 - 128).abs() <= 1);
    }

    #[test]
    fn hover_draws_close_button_top_right() {
        let plain = render_pin(&solid(200, 100), (200, 100), false, 255, 1.0);
        let hover = render_pin(&solid(200, 100), (200, 100), true, 255, 1.0);
        // Centre of the circle: 8 + 11 in from the top-right.
        assert_ne!(plain.pixel(181, 19).unwrap(), hover.pixel(181, 19).unwrap());
        assert_eq!(plain.pixel(20, 50).unwrap(), hover.pixel(20, 50).unwrap());
    }

    #[test]
    fn menu_ids_round_trip_and_ignore_tray_ids() {
        for a in [MenuAction::Copy, MenuAction::Opacity(75), MenuAction::ActualSize, MenuAction::Close] {
            assert_eq!(parse_menu_id(&menu_id(7, a)), Some((7, a)));
        }
        assert_eq!(parse_menu_id("1024"), None);
        assert_eq!(parse_menu_id("pin:x:copy"), None);
        assert_eq!(parse_menu_id("pin:3:opacity:abc"), None);
    }

    fn model() -> PinModel {
        PinModel::new((400, 300), WORK, 1.0, BIG)
    }

    #[test]
    fn double_click_and_escape_close() {
        assert_eq!(model().input(LayeredInput::DoubleClick { x: 5, y: 5 }).action, PinAction::Close);
        assert_eq!(model().input(LayeredInput::Key { vk: 0x1B }).action, PinAction::Close);
        assert_eq!(model().input(LayeredInput::Key { vk: 0x41 }).action, PinAction::None);
    }

    #[test]
    fn press_on_close_button_closes_elsewhere_drags() {
        let mut m = model();
        let on_x = m.input(LayeredInput::Down { x: 400 - 19, y: 19 });
        assert_eq!((on_x.action, on_x.begin_move), (PinAction::Close, false));
        let elsewhere = m.input(LayeredInput::Down { x: 100, y: 100 });
        assert_eq!((elsewhere.action, elsewhere.begin_move), (PinAction::None, true));
    }

    #[test]
    fn wheel_resizes_and_asks_for_redraw() {
        let mut m = model();
        let r = m.input(LayeredInput::Wheel { notches: 1.0, x: 10, y: 10 });
        assert!(r.start_timer && !r.redraw);
        assert!(m.input(LayeredInput::Timer).redraw);
        assert_eq!(m.size(), (440, 330));
    }

    #[test]
    fn hover_follows_move_and_leave() {
        let mut m = model();
        assert!(m.input(LayeredInput::Move { x: 10, y: 10 }).redraw);
        assert!(!m.input(LayeredInput::Move { x: 11, y: 10 }).redraw);
        assert!(m.input(LayeredInput::Leave).redraw);
        assert!(!m.input(LayeredInput::Leave).redraw);
    }

    #[test]
    fn right_click_asks_for_menu() {
        assert_eq!(model().input(LayeredInput::RightClick { x: 30, y: 40 }).action, PinAction::ShowMenu(30, 40));
    }

    #[test]
    fn menu_choices_route_to_actions() {
        let mut m = model();
        m.input(LayeredInput::Wheel { notches: 3.0, x: 0, y: 0 });
        assert_ne!(m.size(), (400, 300));
        assert!(m.menu(MenuAction::ActualSize).redraw);
        assert_eq!(m.size(), (400, 300));
        assert!(m.menu(MenuAction::Opacity(50)).redraw);
        assert_eq!(m.opacity_percent(), 50);
        assert_eq!(m.menu(MenuAction::Copy).action, PinAction::Copy);
        assert_eq!(m.menu(MenuAction::Close).action, PinAction::Close);
    }
}
