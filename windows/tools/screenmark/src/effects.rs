//! What Screenmark adds to the screen while it records: a ring where the mouse clicks, and the
//! shortcuts pressed. They're real windows on the screen, so they're in the recording as they
//! look, and the person recording sees them too.

use crate::text::Font;
use drawer_shell::PixelRect;
use drawer_shell::layered::LayeredWindow;
use drawer_win::shortcut::Shortcut;
use egui::Color32;
use std::time::{Duration, Instant};
use tiny_skia::{FillRule, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// How long a ring takes to open and fade once the button is up.
const RING: Duration = Duration::from_millis(450);
/// How long a shortcut stays, and its fade at the end.
const KEYS: Duration = Duration::from_millis(1600);
const FADE: Duration = Duration::from_millis(250);
const FRAME: Duration = Duration::from_millis(15);

struct Ring {
    window: LayeredWindow,
    at: (i32, i32),
    down: Instant,
    up: Option<Instant>,
}

struct Badge {
    window: LayeredWindow,
    keys: String,
    times: u32,
    since: Instant,
    pixmap: Pixmap,
}

pub struct Effects {
    area: PixelRect,
    scale: f32,
    rings: Vec<Ring>,
    badge: Option<Badge>,
}

/// A window that's in the recording and lets clicks through.
fn shown(rect: PixelRect) -> LayeredWindow {
    let window = LayeredWindow::new(rect, true, |_| {});
    drawer_win::exclude::set_excluded(window.hwnd(), false);
    window
}

impl Effects {
    pub fn new(area: PixelRect, scale: f32) -> Effects {
        Effects { area, scale, rings: Vec::new(), badge: None }
    }

    pub fn click(&mut self, x: i32, y: i32) {
        if !self.area.contains(x, y) {
            return;
        }
        self.release();
        let side = ring_side(self.scale);
        let at = (x - side as i32 / 2, y - side as i32 / 2);
        let window = shown(PixelRect { x: at.0, y: at.1, w: side, h: side });
        self.rings.push(Ring { window, at, down: Instant::now(), up: None });
        self.tick();
        if let Some(ring) = self.rings.last() {
            ring.window.show(false);
        }
    }

    pub fn release(&mut self) {
        for ring in &mut self.rings {
            ring.up.get_or_insert_with(Instant::now);
        }
    }

    pub fn keys(&mut self, shortcut: Shortcut) {
        let keys = shortcut.display();
        let times = self.badge.as_ref().filter(|b| b.keys == keys).map_or(1, |b| b.times + 1);
        let Some(pixmap) = badge_picture(&keys, times, self.scale) else { return };
        let (w, h) = (pixmap.width(), pixmap.height());
        let x = self.area.x + (self.area.w as i32 - w as i32) / 2;
        let y = self.area.bottom() - h as i32 - ((32.0 * self.scale) as i32).min(self.area.h as i32 / 10);
        let window = self.badge.take().map_or_else(|| shown(PixelRect { x, y, w, h }), |b| b.window);
        window.update(&pixmap, (x, y), 255);
        window.show(false);
        self.badge = Some(Badge { window, keys, times, since: Instant::now(), pixmap });
    }

    /// Draws what moves; when to do it again, if anything does.
    pub fn tick(&mut self) -> Option<Instant> {
        let now = Instant::now();
        self.rings.retain(|r| r.up.is_none_or(|up| now - up < RING));
        for ring in &self.rings {
            let fade = ring.up.map_or(0.0, |up| (now - up).as_secs_f32() / RING.as_secs_f32());
            let open = (now - ring.down).as_secs_f32() / 0.12;
            if let Some(pixmap) = ring_picture(open.min(1.0), fade, self.scale, drawer_shell::theme::accent()) {
                ring.window.update(&pixmap, ring.at, 255);
            }
        }
        let mut next = (!self.rings.is_empty()).then(|| now + FRAME);
        if let Some(badge) = &self.badge {
            let age = now - badge.since;
            if age >= KEYS {
                self.badge = None;
            } else {
                let fade_at = KEYS - FADE;
                if age > fade_at {
                    let left = 1.0 - (age - fade_at).as_secs_f32() / FADE.as_secs_f32();
                    let r = badge.window.rect();
                    badge.window.update(&badge.pixmap, (r.x, r.y), (left * 255.0) as u8);
                }
                let then = if age > fade_at { now + FRAME } else { badge.since + fade_at + Duration::from_millis(1) };
                next = Some(next.map_or(then, |n| n.min(then)));
            }
        }
        next
    }
}

pub fn ring_side(scale: f32) -> u32 {
    (72.0 * scale).ceil() as u32
}

/// A ring `open` (0–1) of the way to its held size, `fade` (0–1) of the way to gone.
pub fn ring_picture(open: f32, fade: f32, scale: f32, color: Color32) -> Option<Pixmap> {
    let side = ring_side(scale);
    let mut pixmap = Pixmap::new(side, side)?;
    let middle = side as f32 / 2.0;
    let ease = 1.0 - (1.0 - fade) * (1.0 - fade);
    let radius = (10.0 + 8.0 * open + 14.0 * ease) * scale;
    let alpha = 1.0 - fade;
    let circle = PathBuilder::from_circle(middle, middle, radius)?;
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(color.r(), color.g(), color.b(), (70.0 * alpha) as u8);
    pixmap.fill_path(&circle, &paint, FillRule::Winding, Transform::identity(), None);
    paint.set_color_rgba8(color.r(), color.g(), color.b(), (255.0 * alpha) as u8);
    pixmap.stroke_path(&circle, &paint, &Stroke { width: 3.0 * scale, ..Default::default() }, Transform::identity(), None);
    Some(pixmap)
}

pub fn rounded(r: Rect, radius: f32) -> Option<tiny_skia::Path> {
    // A quarter circle as a cubic curve.
    let k = radius * 0.447_715;
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut p = PathBuilder::new();
    p.move_to(l + radius, t);
    p.line_to(rt - radius, t);
    p.cubic_to(rt - k, t, rt, t + k, rt, t + radius);
    p.line_to(rt, b - radius);
    p.cubic_to(rt, b - k, rt - k, b, rt - radius, b);
    p.line_to(l + radius, b);
    p.cubic_to(l + k, b, l, b - k, l, b - radius);
    p.line_to(l, t + radius);
    p.cubic_to(l, t + k, l + k, t, l + radius, t);
    p.close();
    p.finish()
}

/// The keys of a shortcut on a dark plate, with "×2" when it's pressed again.
pub fn badge_picture(keys: &str, times: u32, scale: f32) -> Option<Pixmap> {
    let font = Font::semibold();
    let parts = drawer_shell::widgets::shortcut_parts(keys);
    let (size, key_h, gap, pad) = (18.0 * scale, 34.0 * scale, 6.0 * scale, 10.0 * scale);
    let widths: Vec<f32> = parts.iter().map(|p| (font.width(p, size) + 18.0 * scale).max(key_h)).collect();
    let again = (times > 1).then(|| format!("×{times}"));
    let again_w = again.as_ref().map_or(0.0, |a| font.width(a, size) + 2.0 * gap);
    let w = widths.iter().sum::<f32>() + gap * (parts.len() as f32 - 1.0) + again_w + 2.0 * pad;
    let h = key_h + 2.0 * pad;
    let mut pixmap = Pixmap::new(w.ceil() as u32, h.ceil() as u32)?;
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    let mut fill = |pixmap: &mut Pixmap, r: Rect, radius: f32, [cr, cg, cb, ca]: [u8; 4]| {
        paint.set_color_rgba8(cr, cg, cb, ca);
        if let Some(path) = rounded(r, radius) {
            pixmap.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    };
    fill(&mut pixmap, Rect::from_xywh(0.0, 0.0, w, h)?, 14.0 * scale, [24, 24, 27, 225]);
    let mut x = pad;
    for (part, width) in parts.iter().zip(&widths) {
        fill(&mut pixmap, Rect::from_xywh(x, pad, *width, key_h)?, 6.0 * scale, [66, 66, 72, 255]);
        font.draw_centered(&mut pixmap, part, size, (x + width / 2.0, h / 2.0), [255; 4]);
        x += width + gap;
    }
    if let Some(again) = again {
        font.draw_centered(&mut pixmap, &again, size, (x + (again_w - gap) / 2.0, h / 2.0), [255, 255, 255, 220]);
    }
    Some(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_opens_then_fades() {
        let reach = |p: &Pixmap| {
            let w = p.width() as usize;
            let middle = w / 2 * w;
            (0..w / 2).find(|x| p.pixels()[middle + x].alpha() > 0).map_or(0, |x| w / 2 - x)
        };
        let at = |open, fade| ring_picture(open, fade, 1.0, Color32::RED).unwrap();
        assert!(reach(&at(0.0, 0.0)) < reach(&at(1.0, 0.0)) && reach(&at(1.0, 0.0)) < reach(&at(1.0, 0.5)));
        assert!(at(1.0, 1.0).pixels().iter().all(|p| p.alpha() < 3), "gone");
        assert!(reach(&at(1.0, 0.9)) < ring_side(1.0) as usize / 2, "never cut off by its window");
    }

    #[test]
    fn a_badge_grows_with_its_keys() {
        let w = |keys, times| badge_picture(keys, times, 1.0).unwrap().width();
        assert!(w("Ctrl+C", 1) < w("Ctrl+Shift+C", 1) && w("Ctrl+C", 1) < w("Ctrl+C", 2));
    }
}
