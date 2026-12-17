//! Drawer's icons, drawn in code: a chest of two drawers. The app icon has a magenta handle on
//! the top drawer (Cropmark) and a cyan one on the bottom drawer (Clipmark); the tray icon is
//! the same outline in black or white to suit the taskbar.

use tiny_skia::{Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect, Shader, Stroke, Transform};

/// Drawer's own accent, for its Settings pages: indigo, between Cropmark's magenta and
/// Clipmark's cyan.
pub const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x4F, 0x5B, 0xD5);

/// The tray icon's RGBA pixels (straight alpha) at `size` × `size`.
pub fn tray_rgba(size: u32, light_taskbar: bool) -> Vec<u8> {
    let mut pm = Pixmap::new(size, size).expect("icon size");
    let s = size as f32 / 18.0; // an 18-unit design, like the tools' icons
    let v = if light_taskbar { 0 } else { 255 };
    let mut paint = Paint::default();
    paint.set_color_rgba8(v, v, v, 255);
    paint.anti_alias = true;
    let thin = Stroke { width: (1.4 * s).max(1.0), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    let thick = Stroke { width: (1.8 * s).max(1.0), ..thin.clone() };
    if let Some(chest) = rounded_rect(2.5 * s, 2.5 * s, 13.0 * s, 13.0 * s, 1.6 * s) {
        pm.stroke_path(&chest, &paint, &thin, Transform::identity(), None);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(2.5 * s, 9.0 * s);
    pb.line_to(15.5 * s, 9.0 * s);
    if let Some(divider) = pb.finish() {
        pm.stroke_path(&divider, &paint, &thin, Transform::identity(), None);
    }
    let mut pb = PathBuilder::new();
    for y in [5.75, 12.25] {
        pb.move_to(7.25 * s, y * s);
        pb.line_to(10.75 * s, y * s);
    }
    if let Some(handles) = pb.finish() {
        pm.stroke_path(&handles, &paint, &thick, Transform::identity(), None);
    }
    straight(pm, Some(v))
}

/// The app icon (Explorer, title bars, About) at `size` × `size`, straight-alpha RGBA.
pub fn app_rgba(size: u32) -> Vec<u8> {
    let mut pm = Pixmap::new(size, size).expect("icon size");
    let s = size as f32 / 256.0;
    // The tile: a dark rounded square with a soft top-to-bottom gradient.
    if let Some(tile) = rounded_rect(16.0 * s, 16.0 * s, 224.0 * s, 224.0 * s, 48.0 * s) {
        let mut paint = Paint { anti_alias: true, ..Paint::default() };
        paint.shader = LinearGradient::new(
            Point::from_xy(0.0, 16.0 * s),
            Point::from_xy(0.0, 240.0 * s),
            vec![GradientStop::new(0.0, Color::from_rgba8(0x3A, 0x3F, 0x4B, 255)), GradientStop::new(1.0, Color::from_rgba8(0x1B, 0x1D, 0x23, 255))],
            tiny_skia::SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap_or(Shader::SolidColor(Color::from_rgba8(0x2A, 0x2D, 0x35, 255)));
        pm.fill_path(&tile, &paint, FillRule::Winding, Transform::identity(), None);
    }
    // The chest: two light drawer fronts, the top one pulled out a little.
    let fronts = [(56.0, 62.0, 144.0, 62.0, 0.0), (56.0, 134.0, 144.0, 62.0, 0.0)];
    let mut front = Paint { anti_alias: true, ..Paint::default() };
    front.set_color_rgba8(0xF4, 0xF5, 0xF7, 255);
    let mut shade = Paint { anti_alias: true, ..Paint::default() };
    shade.set_color_rgba8(0x00, 0x00, 0x00, 70);
    for (i, (x, y, w, h, _)) in fronts.into_iter().enumerate() {
        let lift = if i == 0 { -10.0 } else { 0.0 };
        // A shadow under the pulled-out drawer.
        if i == 0
            && let Some(shadow) = rounded_rect((x - 4.0) * s, (y + h - 6.0) * s, (w + 8.0) * s, 14.0 * s, 7.0 * s)
        {
            pm.fill_path(&shadow, &shade, FillRule::Winding, Transform::identity(), None);
        }
        let (fx, fw) = if i == 0 { (x - 8.0, w + 16.0) } else { (x, w) };
        if let Some(r) = rounded_rect(fx * s, (y + lift) * s, fw * s, h * s, 12.0 * s) {
            pm.fill_path(&r, &front, FillRule::Winding, Transform::identity(), None);
        }
        let mut handle = Paint { anti_alias: true, ..Paint::default() };
        let (r, g, b) = if i == 0 { (0xE0, 0x21, 0x8A) } else { (0x00, 0x98, 0xDA) };
        handle.set_color_rgba8(r, g, b, 255);
        if let Some(bar) = rounded_rect((x + w / 2.0 - 26.0) * s, (y + lift + h / 2.0 - 7.0) * s, 52.0 * s, 14.0 * s, 7.0 * s) {
            pm.fill_path(&bar, &handle, FillRule::Winding, Transform::identity(), None);
        }
    }
    straight(pm, None)
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    // A circle's quarter as a cubic: control points at 0.5523 of the radius.
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    Rect::from_xywh(x, y, w, h)?;
    pb.finish()
}

/// tiny-skia's premultiplied pixels as straight RGBA. `gray` paints every inked pixel that
/// value (one-color icons keep full color at soft edges).
fn straight(pm: Pixmap, gray: Option<u8>) -> Vec<u8> {
    let mut rgba = pm.data().to_vec();
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = p[3];
        if a == 0 {
            continue;
        }
        match gray {
            Some(v) => {
                p[0] = v;
                p[1] = v;
                p[2] = v;
            }
            None => {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
                }
            }
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_is_drawn_in_the_taskbar_color() {
        let light = tray_rgba(32, true);
        assert_eq!(light.len(), 32 * 32 * 4);
        assert!(light.chunks(4).any(|c| c == [0, 0, 0, 255]));
        assert!(!light.chunks(4).any(|c| c[0] > 200 && c[3] > 200));
        assert!(tray_rgba(32, false).chunks(4).any(|c| c == [255, 255, 255, 255]));
    }

    #[test]
    fn app_icon_has_both_handles() {
        let icon = app_rgba(256);
        let has = |rgb: [u8; 3]| icon.chunks(4).any(|c| c[3] == 255 && c[..3] == rgb);
        assert!(has([0xE0, 0x21, 0x8A]), "magenta handle");
        assert!(has([0x00, 0x98, 0xDA]), "cyan handle");
        assert_eq!(&icon[..4], &[0, 0, 0, 0], "transparent corner");
    }
}
