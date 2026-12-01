//! Zoom and the image ↔ screen transform. 100% is one image pixel per physical screen pixel,
//! the size the capture had on screen. Port of the Mac `EditorCanvasView` geometry.

use egui::{Pos2, Rect, Vec2, pos2, vec2};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ZoomMode {
    /// Shrink to fit the window (very tall images fit the width and scroll).
    Fit,
    /// A fixed percentage.
    Percent(f32),
}

pub const ZOOM_STEPS: [f32; 16] = [10., 25., 33., 50., 67., 75., 100., 125., 150., 200., 300., 400., 600., 800., 1200., 1600.];
pub const MIN_PERCENT: f32 = 5.0;
pub const MAX_PERCENT: f32 = 1600.0;

/// Space around the image, in points (Mac `padding`).
pub const PADDING: f32 = 20.0;

/// The fit zoom (screen pixels per image pixel) for `region` (image pixels) in `available`
/// screen pixels. Mac `fit(to:)` in physical pixels: never enlarges; very tall images fit the
/// width and scroll, everything else fits entirely.
pub fn fit_zoom(region: Vec2, available: Vec2, padding: f32, reserved_bottom: f32) -> f32 {
    let aw = (available.x - padding * 2.0).max(50.0);
    let ah = (available.y - padding * 2.0 - reserved_bottom).max(50.0);
    let fit_width = (aw / region.x.max(1.0)).min(1.0);
    let fit_both = fit_width.min(ah / region.y.max(1.0));
    if region.y * fit_width > ah * 2.0 { fit_width } else { fit_both }
}

/// The next preset strictly beyond `current_percent` (Mac `zoomIn`/`zoomOut`), or ×/÷ 1.25 past
/// the ends, kept within 5–1600%.
pub fn next_zoom_step(current_percent: f32, up: bool) -> f32 {
    let next = if up {
        ZOOM_STEPS.iter().copied().find(|s| *s > current_percent + 0.5).unwrap_or(current_percent * 1.25)
    } else {
        ZOOM_STEPS.iter().rev().copied().find(|s| *s < current_percent - 0.5).unwrap_or(current_percent / 1.25)
    };
    next.clamp(MIN_PERCENT, MAX_PERCENT)
}

/// Where the shown region of the image is on screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ViewTransform {
    /// Physical screen pixels per image pixel.
    pub zoom_px: f32,
    /// The screen position (egui points) of the region's top-left corner.
    pub origin: Pos2,
    /// The part of the image shown (the crop, or the whole image), in image pixels.
    pub region: Rect,
    pub pixels_per_point: f32,
}

impl ViewTransform {
    /// Points per image pixel.
    pub fn points_per_pixel(&self) -> f32 {
        self.zoom_px / self.pixels_per_point
    }

    pub fn image_to_screen(&self, p: Pos2) -> Pos2 {
        self.origin + (p - self.region.min) * self.points_per_pixel()
    }

    pub fn image_rect_to_screen(&self, r: Rect) -> Rect {
        Rect::from_min_max(self.image_to_screen(r.min), self.image_to_screen(r.max))
    }

    /// The image point under `p`, kept inside the region (Mac `imagePoint`).
    pub fn screen_to_image(&self, p: Pos2) -> Pos2 {
        self.region.clamp(self.screen_to_image_unclamped(p))
    }

    pub fn screen_to_image_unclamped(&self, p: Pos2) -> Pos2 {
        self.region.min + (p - self.origin) / self.points_per_pixel()
    }

    /// The region on screen.
    pub fn screen_rect(&self) -> Rect {
        self.image_rect_to_screen(self.region)
    }
}

/// How the canvas lays out at a zoom (Mac `fit(to:)` and `imageRect`), in points.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    /// The scrollable content: at least the viewport, else the image plus padding.
    pub content: Vec2,
    /// The image's top-left within the content: centred while it fits, else at the padding.
    pub image: Vec2,
}

/// `region` in image pixels; `viewport` and `reserved_bottom` in points.
pub fn layout(region: Vec2, zoom_px: f32, pixels_per_point: f32, viewport: Vec2, reserved_bottom: f32) -> Layout {
    let shown = region * zoom_px / pixels_per_point;
    let content = vec2(
        viewport.x.max(shown.x + PADDING * 2.0),
        viewport.y.max(shown.y + PADDING * 2.0 + reserved_bottom),
    );
    let image = vec2((content.x - shown.x) / 2.0, (content.y - reserved_bottom - shown.y) / 2.0);
    Layout { content, image }
}

/// The scroll offset that puts `image_point` at `at` (an offset within the viewport) after a
/// zoom, kept within the scrollable range (Mac `setZoom(percent:anchor:)`).
pub fn anchored_scroll(layout: &Layout, region: Rect, zoom_px: f32, pixels_per_point: f32, image_point: Pos2, at: Vec2, viewport: Vec2) -> Vec2 {
    let in_content = layout.image + (image_point - region.min) * zoom_px / pixels_per_point;
    let max = (layout.content - viewport).max(Vec2::ZERO);
    (in_content - at).clamp(Vec2::ZERO, max)
}

/// Rounds a point to the physical pixel grid, so 100% shows pixels exactly.
pub fn snap(p: Pos2, pixels_per_point: f32) -> Pos2 {
    pos2((p.x * pixels_per_point).round() / pixels_per_point, (p.y * pixels_per_point).round() / pixels_per_point)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_images_are_never_enlarged() {
        assert_eq!(fit_zoom(vec2(300., 200.), vec2(1200., 900.), 20., 80.), 1.0);
    }
    #[test]
    fn wide_images_fit_both() {
        let z = fit_zoom(vec2(4000., 1000.), vec2(1240., 940.), 20., 80.);
        assert!((z - 0.3).abs() < 1e-4);
    }
    #[test]
    fn tall_images_fit_width_and_scroll() {
        let z = fit_zoom(vec2(1000., 20000.), vec2(1240., 940.), 20., 80.);
        assert_eq!(z, 1.0);
    }
    #[test]
    fn zoom_steps() {
        assert_eq!(next_zoom_step(100., true), 125.);
        assert_eq!(next_zoom_step(100., false), 75.);
        assert_eq!(next_zoom_step(110., true), 125.);
        assert_eq!(next_zoom_step(1600., true), 1600.);
    }
    #[test]
    fn transforms_roundtrip_at_125_percent() {
        let v = ViewTransform {
            zoom_px: 0.5,
            origin: pos2(20., 30.),
            region: Rect::from_min_size(pos2(100., 50.), vec2(800., 600.)),
            pixels_per_point: 1.25,
        };
        let p = pos2(345., 222.);
        let s = v.image_to_screen(p);
        assert!((v.screen_to_image(s) - p).length() < 1e-3);
        assert!((s.x - (20. + (345. - 100.) * 0.5 / 1.25)).abs() < 1e-3);
    }

    // Beyond the brief's list.

    #[test]
    fn zoom_out_below_the_steps_divides_and_clamps() {
        assert_eq!(next_zoom_step(10., false), 8.);
        assert_eq!(next_zoom_step(6., false), 5.);
    }
    #[test]
    fn screen_to_image_clamps_to_the_region() {
        let v = ViewTransform { zoom_px: 1.0, origin: pos2(0., 0.), region: Rect::from_min_size(pos2(10., 10.), vec2(100., 100.)), pixels_per_point: 1.0 };
        assert_eq!(v.screen_to_image(pos2(-50., 500.)), pos2(10., 110.));
        assert_eq!(v.screen_to_image_unclamped(pos2(-50., 500.)), pos2(-40., 510.));
    }
    #[test]
    fn layout_centres_a_small_image_above_the_palette() {
        let l = layout(vec2(200., 100.), 1.0, 1.0, vec2(800., 600.), 76.);
        assert_eq!(l.content, vec2(800., 600.));
        assert_eq!(l.image, vec2(300., (600. - 76. - 100.) / 2.));
    }
    #[test]
    fn layout_pads_a_large_image() {
        let l = layout(vec2(2000., 3000.), 1.0, 2.0, vec2(800., 600.), 76.);
        assert_eq!(l.content, vec2(1040., 1500. + 40. + 76.));
        assert_eq!(l.image, vec2(20., 20.));
    }
    #[test]
    fn zoom_keeps_the_anchor_in_place() {
        let region = Rect::from_min_size(Pos2::ZERO, vec2(2000., 2000.));
        let l = layout(region.size(), 2.0, 1.0, vec2(800., 600.), 0.);
        let s = anchored_scroll(&l, region, 2.0, 1.0, pos2(500., 400.), vec2(100., 50.), vec2(800., 600.));
        // At 200% the point is 20 + 1000 across the content; it should sit 100 into the viewport.
        assert_eq!(s, vec2(920., 770.));
        let near_start = anchored_scroll(&l, region, 2.0, 1.0, pos2(1., 1.), vec2(400., 300.), vec2(800., 600.));
        assert_eq!(near_start, Vec2::ZERO);
    }
}
