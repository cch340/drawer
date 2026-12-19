//! The border drawn around a scrolling capture's area: a dashed edge exactly on the area's
//! boundary and accent-colored crop marks just outside its corners. Everything else is transparent,
//! so it sits in a click-through layered window. Port of the Mac `CaptureAreaView`.

use tiny_skia::{Color, LineCap, Paint, PathBuilder, Pixmap, Rect, Stroke, StrokeDash, Transform};

/// How far the border window extends past the area, in points.
pub const MARGIN: f32 = 28.0;

/// The border's margin in pixels at `scale`.
pub fn margin_px(scale: f32) -> u32 {
    (MARGIN * scale).round() as u32
}

/// The border for an area of `area` pixels: the area plus `margin_px` on each side.
pub fn render_border(area: (u32, u32), scale: f32) -> Pixmap {
    let m = margin_px(scale);
    let mut pm = Pixmap::new(area.0 + 2 * m, area.1 + 2 * m).expect("border size");
    let paint = |c: Color| {
        let mut p = Paint::default();
        p.set_color(c);
        p.anti_alias = true;
        p
    };
    let halo = paint(Color::from_rgba8(0, 0, 0, 115));
    let white = paint(Color::from_rgba8(255, 255, 255, 235));
    let a = crate::ui::brand::accent();
    let ink = paint(Color::from_rgba8(a.r(), a.g(), a.b(), 255));
    let Some(rect) = Rect::from_xywh(m as f32, m as f32, area.0 as f32, area.1 as f32) else { return pm };

    // The edge, centred on the area's boundary: a dark line under a dashed white one.
    let edge = PathBuilder::from_rect(rect);
    let line = (1.0 * scale).max(1.0);
    let solid = |width: f32| Stroke { width, ..Default::default() };
    pm.stroke_path(&edge, &halo, &solid(line + 2.0 * scale), Transform::identity(), None);
    let dashed = Stroke { width: line, dash: StrokeDash::new(vec![5.0 * scale, 4.0 * scale], 0.0), ..Default::default() };
    pm.stroke_path(&edge, &white, &dashed, Transform::identity(), None);

    // Crop marks outside the corners.
    if let Some(marks) = crate::ui::brand::crop_marks_path(rect, 16.0 * scale, 5.0 * scale) {
        let width = 2.5 * scale;
        let round = |w: f32| Stroke { width: w, line_cap: LineCap::Round, ..Default::default() };
        pm.stroke_path(&marks, &halo, &round(width + 2.0), Transform::identity(), None);
        pm.stroke_path(&marks, &ink, &round(width), Transform::identity(), None);
    }
    pm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn border_leaves_area_transparent_and_marks_corners() {
        let p = render_border((600, 400), 1.25);
        let m = 35;
        assert_eq!(p.pixel(m + 300, m + 200).unwrap().alpha(), 0);
        assert!(p.pixel(m - 12, m).unwrap().alpha() > 0);
        assert!(p.pixel(m, m - 12).unwrap().alpha() > 0);
    }

    #[test]
    fn border_is_the_area_plus_the_margin_on_each_side() {
        let p = render_border((600, 400), 1.25);
        assert_eq!((p.width(), p.height()), (670, 470));
    }
}
