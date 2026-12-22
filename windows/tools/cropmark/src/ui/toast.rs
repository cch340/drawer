//! Toasts: a short message on a card near the top of the monitor under the pointer, in Drawer's
//! light or dark theme.
//! It fades in over 0.15 s, stays for its duration (1.8 s by default), fades out over 0.3 s,
//! and never takes focus or clicks. A new toast replaces the current one.
//! Port of the Mac `Toast`.

use crate::annotations::text::{Fonts, Weight};
use crate::app::events::AppEvent;
use crate::capture::screen::MonitorInfo;
use crate::ui::layered::LayeredWindow;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use drawer_shell::Proxy;

#[derive(Clone, PartialEq, Debug)]
pub struct ToastContent {
    pub title: String,
    pub detail: Option<String>,
    /// A Segoe Fluent Icons glyph.
    pub glyph: char,
    pub duration: Duration,
}

impl ToastContent {
    pub fn new(title: impl Into<String>, glyph: char) -> Self {
        ToastContent { title: title.into(), detail: None, glyph, duration: Duration::from_millis(1800) }
    }
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn duration(mut self, duration: Duration) -> Self {
        self.duration = duration;
        self
    }
}

/// Glyphs for common toasts.
pub mod glyphs {
    pub const COPY: char = '\u{E8C8}';
    pub const SAVE: char = '\u{E74E}';
    pub const TIMER: char = '\u{E916}';
    pub const QUESTION: char = '\u{E897}';
    pub const WARNING: char = '\u{E7BA}';
    pub const SEARCH: char = '\u{E721}';
    pub const EYEDROPPER: char = '\u{EF3C}';
    pub const INFO: char = '\u{E946}';
    pub const TEXT: char = '\u{F683}';
}

/// The toast's pixels: a rounded card in Drawer's theme (light or dark, `dark_mode`), the
/// icon in a tinted circle (the accent, or the warning color for warnings), the title and an
/// optional detail line, plus a soft shadow margin all round.
pub fn render_toast(c: &ToastContent, scale: f32, fonts: &Fonts) -> Pixmap {
    render_toast_in(c, scale, fonts, crate::ui::theme::dark_mode(), crate::ui::brand::accent())
}

/// [`render_toast`] for a given theme and accent.
pub fn render_toast_in(c: &ToastContent, scale: f32, fonts: &Fonts, dark: bool, accent: egui::Color32) -> Pixmap {
    use tiny_skia::{FillRule, Paint, Stroke, Transform};
    let pal = drawer_shell::style::palette_for(dark);
    let s = scale;
    let (pad_h, pad_v, circle, gap, margin) = (14.0 * s, 12.0 * s, 30.0 * s, 12.0 * s, (16.0 * s).ceil());
    let (title_size, detail_size) = (14.0 * s, 12.0 * s);
    let title = fonts.measure(&c.title, title_size, Weight::Semibold);
    let detail = c.detail.as_deref().map(|d| fonts.measure(d, detail_size, Weight::Regular));
    let text_w = title.x.max(detail.map_or(0.0, |d| d.x));
    let text_h = title.y + detail.map_or(0.0, |d| d.y + 2.0 * s);
    let card_h = text_h.max(circle) + pad_v * 2.0;
    let card_w = (pad_h + circle + gap + text_w + pad_h * 1.4).max(200.0 * s);
    let (w, h) = ((card_w + margin * 2.0).ceil() as u32, (card_h + margin * 2.0).ceil() as u32);
    let mut pm = Pixmap::new(w, h).expect("toast has a size");
    let card = tiny_skia::Rect::from_xywh(margin, margin, card_w, card_h).expect("valid rect");
    let radius = 12.0 * s;
    let paint = |c: egui::Color32, a: u8| {
        let mut p = Paint::default();
        p.set_color_rgba8(c.r(), c.g(), c.b(), a);
        p.anti_alias = true;
        p
    };

    // Soft shadow: a few widening, faint cards below.
    for i in 1..=6 {
        let grow = i as f32 * margin / 8.0;
        let r = tiny_skia::Rect::from_xywh(card.x() - grow, card.y() - grow + 4.0 * s, card.width() + grow * 2.0, card.height() + grow * 2.0);
        if let Some(path) = r.and_then(|r| capsule_path(r, radius + grow)) {
            pm.fill_path(&path, &paint(egui::Color32::BLACK, if dark { 18 } else { 8 }), FillRule::Winding, Transform::identity(), None);
        }
    }
    if let Some(path) = capsule_path(card, radius) {
        pm.fill_path(&path, &paint(pal.popup, 250), FillRule::Winding, Transform::identity(), None);
        pm.stroke_path(&path, &paint(pal.popup_border, 255), &Stroke { width: 1.0, ..Stroke::default() }, Transform::identity(), None);
    }

    // The icon in a tinted circle.
    let center_y = margin + card_h / 2.0;
    let circle_center = egui::pos2(margin + pad_h + circle / 2.0, center_y);
    let tint = if c.glyph == glyphs::WARNING { pal.warning } else { accent };
    if let Some(path) = tiny_skia::PathBuilder::from_circle(circle_center.x, circle_center.y, circle / 2.0) {
        pm.fill_path(&path, &paint(tint, if dark { 64 } else { 36 }), FillRule::Winding, Transform::identity(), None);
    }
    let glyph_color = if dark && c.glyph != glyphs::WARNING { egui::Color32::WHITE } else { tint };
    if let Some(path) = fonts.icon_outline(c.glyph, 16.0 * s, circle_center) {
        pm.fill_path(&path, &paint(glyph_color, 255), FillRule::Winding, Transform::identity(), None);
    }
    let text_x = margin + pad_h + circle + gap;
    let text_top = center_y - text_h / 2.0;
    if let Some(path) = fonts.outline(&c.title, title_size, Weight::Semibold, egui::pos2(text_x, text_top)) {
        pm.fill_path(&path, &paint(pal.text, 255), FillRule::Winding, Transform::identity(), None);
    }
    if let Some(d) = &c.detail
        && let Some(path) = fonts.outline(d, detail_size, Weight::Regular, egui::pos2(text_x, text_top + title.y + 2.0 * s))
    {
        pm.fill_path(&path, &paint(pal.text_secondary, 255), FillRule::Winding, Transform::identity(), None);
    }
    pm
}
/// A rounded rectangle whose corner radius is at most half its height.
pub(crate) fn capsule_path(r: tiny_skia::Rect, radius: f32) -> Option<tiny_skia::Path> {
    let radius = radius.min(r.height() / 2.0).min(r.width() / 2.0);
    let k = radius * 0.552_284_8;
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(l + radius, t);
    pb.line_to(rt - radius, t);
    pb.cubic_to(rt - radius + k, t, rt, t + radius - k, rt, t + radius);
    pb.line_to(rt, b - radius);
    pb.cubic_to(rt, b - radius + k, rt - radius + k, b, rt - radius, b);
    pb.line_to(l + radius, b);
    pb.cubic_to(l + radius - k, b, l, b - radius + k, l, b - radius);
    pb.line_to(l, t + radius);
    pb.cubic_to(l, t + radius - k, l + radius - k, t, l + radius, t);
    pb.close();
    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_corners_are_transparent_and_middle_opaque() {
        let p = render_toast(&ToastContent::new("Copied screenshot", glyphs::COPY), 1.25, Fonts::shared());
        assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0);
        assert!(p.pixel(p.width() / 2, p.height() / 2).unwrap().alpha() > 200);
    }

    #[test]
    fn detail_makes_toast_taller() {
        let a = render_toast(&ToastContent::new("No text found", glyphs::SEARCH), 1.0, Fonts::shared());
        let b = render_toast(&ToastContent::new("No text found", glyphs::SEARCH).detail("Try selecting a larger area"), 1.0, Fonts::shared());
        assert!(b.height() > a.height());
    }

    #[test]
    fn longer_title_makes_toast_wider() {
        let a = render_toast(&ToastContent::new("Copied", glyphs::COPY), 1.0, Fonts::shared());
        let b = render_toast(&ToastContent::new("Copied screenshot to the clipboard", glyphs::COPY), 1.0, Fonts::shared());
        assert!(b.width() > a.width());
    }

    #[test]
    fn opacity_follows_fade_timeline() {
        let d = Duration::from_millis(1800);
        assert_eq!(fade_alpha(Duration::ZERO, d), Some(0.0));
        assert_eq!(fade_alpha(Duration::from_millis(150), d), Some(1.0));
        assert_eq!(fade_alpha(Duration::from_millis(1000), d), Some(1.0));
        assert!((fade_alpha(Duration::from_millis(2100), d).unwrap() - 0.5).abs() < 1e-3);
        assert_eq!(fade_alpha(Duration::from_millis(2300), d), None);
    }
}

/// Opacity `t` after the toast appeared, or `None` once it has faded out.
pub fn fade_alpha(t: Duration, duration: Duration) -> Option<f32> {
    const FADE_IN: f32 = 0.15;
    const FADE_OUT: f32 = 0.3;
    let (t, hold) = (t.as_secs_f32(), duration.as_secs_f32());
    if t < FADE_IN {
        Some(t / FADE_IN)
    } else if t < FADE_IN + hold {
        Some(1.0)
    } else if t < FADE_IN + hold + FADE_OUT {
        Some(1.0 - (t - FADE_IN - hold) / FADE_OUT)
    } else {
        None
    }
}

struct ActiveToast {
    window: LayeredWindow,
    pixmap: Pixmap,
    at: (i32, i32),
    shown: Instant,
    duration: Duration,
}

/// The one toast on screen, if any.
#[derive(Default)]
pub struct Toasts {
    current: Option<ActiveToast>,
}

impl Toasts {
    /// Layered-window id used by toasts (pins use small numbers).
    pub const ID: u32 = 1_000_000;

    pub fn show(&mut self, c: ToastContent, monitor: &MonitorInfo, proxy: &Proxy<AppEvent>) {
        let pixmap = render_toast(&c, monitor.scale, Fonts::shared());
        let margin = (16.0 * monitor.scale).ceil() as i32;
        let x = monitor.work.x + (monitor.work.w as i32 - pixmap.width() as i32) / 2;
        let y = monitor.work.y + (36.0 * monitor.scale) as i32 - margin;
        let rect = crate::PixelRect { x, y, w: pixmap.width(), h: pixmap.height() };
        // Replacing the current toast destroys its window.
        let window = crate::ui::layered::open(Self::ID, rect, true, proxy.clone());
        window.update(&pixmap, (x, y), 0);
        window.show(false);
        window.set_timer(16);
        self.current = Some(ActiveToast { window, pixmap, at: (x, y), shown: Instant::now(), duration: c.duration });
    }

    pub fn on_timer(&mut self, now: Instant) {
        let Some(t) = &self.current else { return };
        match fade_alpha(now.saturating_duration_since(t.shown), t.duration) {
            Some(alpha) => {
                t.window.update(&t.pixmap, t.at, (alpha * 255.0).round() as u8);
                // While holding still, wake only when the fade-out starts.
                let elapsed = now.saturating_duration_since(t.shown).as_secs_f32();
                let hold_end = 0.15 + t.duration.as_secs_f32();
                if alpha >= 1.0 && elapsed < hold_end - 0.05 {
                    t.window.set_timer(((hold_end - elapsed) * 1000.0) as u32);
                } else {
                    t.window.set_timer(16);
                }
            }
            None => self.current = None,
        }
    }

    pub fn owns(&self, id: u32) -> bool {
        id == Self::ID
    }

    pub fn is_showing(&self) -> bool {
        self.current.is_some()
    }

    /// The showing toast's window, for the harness.
    pub fn hwnd(&self) -> Option<windows::Win32::Foundation::HWND> {
        self.current.as_ref().map(|t| t.window.hwnd())
    }

    pub fn rect(&self) -> Option<crate::PixelRect> {
        self.current.as_ref().map(|t| crate::PixelRect { x: t.at.0, y: t.at.1, w: t.pixmap.width(), h: t.pixmap.height() })
    }
}
