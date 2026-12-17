//! Cropmark's look: one accent color (Drawer's, magenta unless changed in Settings ›
//! Appearance), and printer's crop marks wherever something is being framed. Port of the Mac
//! `Brand.swift`.

use egui::{Color32, Pos2, Rect};

/// Process-ink magenta, #E0218A: Cropmark's own color (the default accent, and the harness's
/// test color).
pub const MAGENTA: Color32 = Color32::from_rgb(0xE0, 0x21, 0x8A);

/// The accent, for the one primary or selected thing in each place.
pub fn accent() -> Color32 {
    drawer_shell::theme::accent()
}

/// Printer's crop marks: short lines just outside each corner, continuing the edges.
pub fn crop_marks_segments(rect: Rect, length: f32, gap: f32) -> [(Pos2, Pos2); 8] {
    let mut out = [(Pos2::ZERO, Pos2::ZERO); 8];
    let mut i = 0;
    for (x, dx) in [(rect.min.x, -1.0f32), (rect.max.x, 1.0)] {
        for (y, dy) in [(rect.min.y, -1.0f32), (rect.max.y, 1.0)] {
            out[i] = (Pos2::new(x + dx * gap, y), Pos2::new(x + dx * (gap + length), y));
            out[i + 1] = (Pos2::new(x, y + dy * gap), Pos2::new(x, y + dy * (gap + length)));
            i += 2;
        }
    }
    out
}

/// Crop marks with a dark halo, so they read on light and dark backgrounds alike.
pub fn paint_crop_marks(p: &egui::Painter, rect: Rect, color: Color32, width: f32, length: f32, gap: f32) {
    let segments = crop_marks_segments(rect, length, gap);
    let halo = egui::Stroke::new(width + 2.0, Color32::from_black_alpha(115));
    let line = egui::Stroke::new(width, color);
    for stroke in [halo, line] {
        for (a, b) in segments {
            p.line_segment([a, b], stroke);
            p.circle_filled(a, stroke.width / 2.0, stroke.color);
            p.circle_filled(b, stroke.width / 2.0, stroke.color);
        }
    }
}

/// The same marks as a tiny-skia path, for software-drawn windows and the tray icon.
pub fn crop_marks_path(rect: tiny_skia::Rect, length: f32, gap: f32) -> Option<tiny_skia::Path> {
    let r = Rect::from_min_max(Pos2::new(rect.left(), rect.top()), Pos2::new(rect.right(), rect.bottom()));
    let mut pb = tiny_skia::PathBuilder::new();
    for (a, b) in crop_marks_segments(r, length, gap) {
        pb.move_to(a.x, a.y);
        pb.line_to(b.x, b.y);
    }
    pb.finish()
}

/// A dark capsule with white text, kept inside `keep_inside`. For overlays that redraw on
/// every mouse move (size labels, ruler distances).
pub fn paint_hud_label(p: &egui::Painter, text: &str, center: Pos2, keep_inside: Rect) {
    let galley = p.layout_no_wrap(text.to_string(), egui::FontId::proportional(12.0), Color32::WHITE);
    let size = galley.size() + egui::vec2(16.0, 6.0);
    let mut rect = Rect::from_center_size(center, size);
    let shift_x = (keep_inside.min.x - rect.min.x).max(0.0) + (keep_inside.max.x - rect.max.x).min(0.0);
    let shift_y = (keep_inside.min.y - rect.min.y).max(0.0) + (keep_inside.max.y - rect.max.y).min(0.0);
    rect = rect.translate(egui::vec2(shift_x, shift_y));
    p.rect_filled(rect, size.y / 2.0, Color32::from_black_alpha(190));
    p.galley(rect.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn crop_marks_continue_the_edges() {
        let s = crop_marks_segments(Rect::from_min_size(pos2(10., 10.), vec2(20., 20.)), 16.0, 5.0);
        assert!(s.contains(&(pos2(5., 10.), pos2(-11., 10.))), "{s:?}");
        assert!(s.contains(&(pos2(10., 5.), pos2(10., -11.))), "{s:?}");
        assert!(s.contains(&(pos2(30., 35.), pos2(30., 51.))), "{s:?}");
        assert!(s.contains(&(pos2(35., 30.), pos2(51., 30.))), "{s:?}");
    }
}
