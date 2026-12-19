//! Draws a screenshot and its annotations with tiny-skia, in image pixels. The editor shows
//! what this draws and export uses it too, so what you see is what you copy.
//! Port of the Mac `AnnotationRenderer`.

use super::model::{Annotation, Shape, step_numbers};
use super::text::{Fonts, Weight};
use crate::PixelRect;
use egui::{Color32, Pos2, Rect};
use image::RgbaImage;
use std::sync::OnceLock;
use tiny_skia::{
    BlendMode, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform,
};

/// Pixelation block size for blur, from the image width (Mac rule).
pub fn pixelate_block(width: u32) -> u32 {
    (width.min(2400) / 120).max(8)
}

pub struct Renderer {
    base: RgbaImage,
    /// The base as premultiplied RGBA, the layout tiny-skia draws into.
    base_pixels: Vec<u8>,
    /// A pixelated copy of the whole image, made the first time a blur is drawn.
    pixelated: OnceLock<Vec<u8>>,
}

impl Renderer {
    pub fn new(base: RgbaImage) -> Self {
        let base_pixels = premultiply(base.as_raw());
        Renderer { base, base_pixels, pixelated: OnceLock::new() }
    }

    pub fn size(&self) -> (u32, u32) {
        self.base.dimensions()
    }

    pub fn base(&self) -> &RgbaImage {
        &self.base
    }

    /// The base image plus every annotation, cut to `region`.
    pub fn render_region(&self, annotations: &[Annotation], region: PixelRect, fonts: &Fonts) -> RgbaImage {
        let (w, h) = (region.w.max(1), region.h.max(1));
        let mut pixmap = Pixmap::new(w, h).expect("region has a size");
        copy_rows(&self.base_pixels, self.base.width(), self.base.height(), pixmap.data_mut(), region);

        let transform = Transform::from_translate(-region.x as f32, -region.y as f32);
        let visible = region.to_rect();
        let numbers = step_numbers(annotations);
        for (a, number) in annotations.iter().zip(numbers) {
            let reach = a.bounds(fonts).expand(a.line_width * 3.0 + 2.0);
            if !reach.intersects(visible) {
                continue;
            }
            self.draw(&mut pixmap, a, number.unwrap_or(0), transform, region, fonts);
        }
        RgbaImage::from_raw(w, h, demultiply(pixmap.data())).expect("buffer matches size")
    }

    /// The final image at full resolution, cut to the crop (or the whole image).
    pub fn export(&self, annotations: &[Annotation], crop: Option<Rect>, fonts: &Fonts) -> RgbaImage {
        let full = PixelRect { x: 0, y: 0, w: self.base.width(), h: self.base.height() };
        let region = crop.map(PixelRect::from_rect_rounded).and_then(|r| r.intersect(&full)).unwrap_or(full);
        self.render_region(annotations, region, fonts)
    }

    fn draw(&self, pm: &mut Pixmap, a: &Annotation, step: u32, t: Transform, region: PixelRect, fonts: &Fonts) {
        let paint = paint(a.color, 1.0);
        let stroke = |width: f32| Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        match &a.shape {
            Shape::Arrow { from, to } => draw_arrow(pm, *from, *to, a.line_width, a.color, t),
            Shape::Line { from, to } => {
                if let Some(p) = line_path(&[*from, *to]) {
                    pm.stroke_path(&p, &paint, &stroke(a.line_width), t, None);
                }
            }
            Shape::Box(r) => {
                if let Some(p) = rounded_rect(*r, a.line_width) {
                    let s = Stroke { width: a.line_width, ..Stroke::default() };
                    pm.stroke_path(&p, &paint, &s, t, None);
                }
            }
            Shape::Oval(r) => {
                if let Some(p) = sk_rect(*r).and_then(PathBuilder::from_oval) {
                    let s = Stroke { width: a.line_width, ..Stroke::default() };
                    pm.stroke_path(&p, &paint, &s, t, None);
                }
            }
            Shape::Highlight(r) => {
                // Multiply keeps dark text dark while tinting the background, like a real marker.
                if let Some(rect) = sk_rect(*r) {
                    let mut p = self::paint(a.color, 0.45);
                    p.blend_mode = BlendMode::Multiply;
                    pm.fill_rect(rect, &p, t, None);
                }
            }
            Shape::Pen(points) => {
                if let Some(p) = line_path(points) {
                    pm.stroke_path(&p, &paint, &stroke(a.line_width), t, None);
                }
            }
            Shape::Text { text, at } => {
                if let Some(p) = fonts.outline(text, a.font_size, Weight::Semibold, *at) {
                    pm.fill_path(&p, &paint, FillRule::Winding, t, None);
                }
            }
            Shape::Step { at } => {
                let r = a.step_radius();
                if let Some(circle) = PathBuilder::from_circle(at.x, at.y, r) {
                    pm.fill_path(&circle, &paint, FillRule::Winding, t, None);
                    let outline = Stroke { width: (a.line_width * 0.5).max(1.0), ..Stroke::default() };
                    pm.stroke_path(&circle, &self::paint(Color32::WHITE, 1.0), &outline, t, None);
                }
                let label = step.to_string();
                let size = fonts.measure(&label, r * 1.15, Weight::Bold);
                let top_left = Pos2::new(at.x - size.x / 2.0, at.y - size.y / 2.0);
                if let Some(p) = fonts.outline(&label, r * 1.15, Weight::Bold, top_left) {
                    pm.fill_path(&p, &self::paint(Color32::WHITE, 1.0), FillRule::Winding, t, None);
                }
            }
            Shape::Blur(r) => self.draw_blur(pm, *r, region),
        }
    }

    /// Copies the pixelated image into the blur rect (whole pixels).
    fn draw_blur(&self, pm: &mut Pixmap, r: Rect, region: PixelRect) {
        let Some(area) = PixelRect::from_rect_rounded(r).intersect(&region) else { return };
        let (w, h) = self.size();
        let pixelated = self.pixelated.get_or_init(|| pixelate(&self.base_pixels, w, h, pixelate_block(w)));
        let target_w = region.w as usize;
        let data = pm.data_mut();
        for y in area.y..area.bottom() {
            let src = (y as usize * w as usize + area.x as usize) * 4;
            let dst = ((y - region.y) as usize * target_w + (area.x - region.x) as usize) * 4;
            let len = area.w as usize * 4;
            data[dst..dst + len].copy_from_slice(&pixelated[src..src + len]);
        }
    }
}

fn paint(color: Color32, alpha: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(color.r(), color.g(), color.b(), (color.a() as f32 * alpha).round() as u8);
    p.anti_alias = true;
    p
}

fn sk_rect(r: Rect) -> Option<tiny_skia::Rect> {
    tiny_skia::Rect::from_ltrb(r.min.x, r.min.y, r.max.x, r.max.y)
}

fn line_path(points: &[Pos2]) -> Option<Path> {
    let (first, rest) = points.split_first()?;
    if rest.is_empty() {
        return None;
    }
    let mut pb = PathBuilder::new();
    pb.move_to(first.x, first.y);
    for p in rest {
        pb.line_to(p.x, p.y);
    }
    pb.finish()
}

/// A rectangle with corners of `radius`, like `NSBezierPath(roundedRect:)`.
fn rounded_rect(r: Rect, radius: f32) -> Option<Path> {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0).max(0.0);
    let k = radius * 0.552_284_8; // control-point distance for a quarter circle
    let (l, t, rt, b) = (r.min.x, r.min.y, r.max.x, r.max.y);
    let mut pb = PathBuilder::new();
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

/// The Mac arrow: the shaft stops inside the head so its round cap doesn't poke out of the tip.
fn draw_arrow(pm: &mut Pixmap, a: Pos2, b: Pos2, w: f32, color: Color32, t: Transform) {
    let d = b - a;
    let length = d.length();
    if length <= 0.0 {
        return;
    }
    let u = d / length;
    let head_length = length.min((w * 4.5).max(12.0));
    let head_half_width = head_length * 0.55;
    let base = b - u * head_length;
    let left = Pos2::new(base.x - u.y * head_half_width, base.y + u.x * head_half_width);
    let right = Pos2::new(base.x + u.y * head_half_width, base.y - u.x * head_half_width);
    let shaft_end = b - u * (head_length * 0.6);

    let p = paint(color, 1.0);
    if let Some(shaft) = line_path(&[a, shaft_end]) {
        let s = Stroke { width: w, line_cap: LineCap::Round, ..Stroke::default() };
        pm.stroke_path(&shaft, &p, &s, t, None);
    }
    let mut pb = PathBuilder::new();
    pb.move_to(b.x, b.y);
    pb.line_to(left.x, left.y);
    pb.line_to(right.x, right.y);
    pb.close();
    if let Some(head) = pb.finish() {
        pm.fill_path(&head, &p, FillRule::Winding, t, None);
        let s = Stroke { width: w * 0.5, line_join: LineJoin::Round, ..Stroke::default() };
        pm.stroke_path(&head, &p, &s, t, None);
    }
}

/// Copies the part of a `width × height` premultiplied image that `region` covers into
/// `target` (a region-sized buffer). Parts of the region outside the image stay transparent.
fn copy_rows(source: &[u8], width: u32, height: u32, target: &mut [u8], region: PixelRect) {
    let full = PixelRect { x: 0, y: 0, w: width, h: height };
    let Some(area) = region.intersect(&full) else { return };
    for y in area.y..area.bottom() {
        let src = (y as usize * width as usize + area.x as usize) * 4;
        let dst = ((y - region.y) as usize * region.w as usize + (area.x - region.x) as usize) * 4;
        let len = area.w as usize * 4;
        target[dst..dst + len].copy_from_slice(&source[src..src + len]);
    }
}

/// Averages each `block × block` square (aligned to the image's top-left corner).
fn pixelate(source: &[u8], width: u32, height: u32, block: u32) -> Vec<u8> {
    let mut out = vec![0u8; source.len()];
    let (w, h) = (width as usize, height as usize);
    let block = block as usize;
    for by in (0..h).step_by(block) {
        for bx in (0..w).step_by(block) {
            let (x1, y1) = ((bx + block).min(w), (by + block).min(h));
            let mut sum = [0u64; 4];
            for y in by..y1 {
                for x in bx..x1 {
                    let i = (y * w + x) * 4;
                    for c in 0..4 {
                        sum[c] += source[i + c] as u64;
                    }
                }
            }
            let n = ((x1 - bx) * (y1 - by)) as u64;
            let avg = sum.map(|s| ((s + n / 2) / n) as u8);
            for y in by..y1 {
                for x in bx..x1 {
                    let i = (y * w + x) * 4;
                    out[i..i + 4].copy_from_slice(&avg);
                }
            }
        }
    }
    out
}

fn premultiply(rgba: &[u8]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for p in out.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * a + 127) / 255) as u8;
            }
        }
    }
    out
}

fn demultiply(premultiplied: &[u8]) -> Vec<u8> {
    let mut out = premultiplied.to_vec();
    for p in out.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::model::{PALETTE, Shape};
    use egui::{Color32, Pos2, pos2, vec2};
    use image::Rgba;

    fn f() -> &'static Fonts {
        Fonts::shared()
    }
    fn solid(w: u32, h: u32, v: u8) -> RgbaImage {
        RgbaImage::from_pixel(w, h, Rgba([v, v, v, 255]))
    }
    fn white(w: u32, h: u32) -> RgbaImage {
        solid(w, h, 255)
    }
    fn black(w: u32, h: u32) -> RgbaImage {
        solid(w, h, 0)
    }
    fn checker(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| if (x + y) % 2 == 0 { Rgba([0, 0, 0, 255]) } else { Rgba([255, 255, 255, 255]) })
    }
    fn gradient(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| Rgba([(x * 255 / w) as u8, (y * 255 / h) as u8, 128, 255]))
    }
    fn rgb(r: u8, g: u8, b: u8) -> Color32 {
        Color32::from_rgb(r, g, b)
    }
    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }
    fn px(img: &RgbaImage, x: u32, y: u32) -> (u8, u8, u8) {
        let p = img.get_pixel(x, y).0;
        (p[0], p[1], p[2])
    }
    fn assert_close(actual: (u8, u8, u8), expected: (u8, u8, u8), tolerance: u8) {
        let ok = actual.0.abs_diff(expected.0) <= tolerance
            && actual.1.abs_diff(expected.1) <= tolerance
            && actual.2.abs_diff(expected.2) <= tolerance;
        assert!(ok, "{actual:?} is not within {tolerance} of {expected:?}");
    }
    fn ann(shape: Shape, color: Color32, line_width: f32, font_size: f32) -> Annotation {
        Annotation { shape, color, line_width, font_size }
    }
    fn render_one(base: RgbaImage, a: Annotation) -> RgbaImage {
        Renderer::new(base).export(&[a], None, f())
    }
    fn highlight(r: Rect, color: Color32) -> Annotation {
        ann(Shape::Highlight(r), color, 3.0, 20.0)
    }
    fn blur(r: Rect) -> Annotation {
        ann(Shape::Blur(r), PALETTE[0].1, 3.0, 20.0)
    }
    fn arrow_red(a: (f32, f32), b: (f32, f32), w: f32) -> Annotation {
        ann(Shape::Arrow { from: pos2(a.0, a.1), to: pos2(b.0, b.1) }, PALETTE[0].1, w, 20.0)
    }
    fn step_at(at: (f32, f32), font_size: f32, color: Color32) -> Annotation {
        ann(Shape::Step { at: pos2(at.0, at.1) }, color, 3.0, font_size)
    }
    fn sample_annotations() -> Vec<Annotation> {
        let p = |x: f32, y: f32| -> Pos2 { pos2(x, y) };
        vec![
            highlight(rect(10., 10., 200., 30.), PALETTE[2].1),
            arrow_red((20., 180.), (150., 60.), 3.0),
            ann(Shape::Box(rect(160., 50., 80., 60.)), PALETTE[4].1, 3.0, 20.0),
            ann(Shape::Oval(rect(60., 90., 90., 50.)), PALETTE[3].1, 5.0, 20.0),
            ann(Shape::Pen(vec![p(100., 150.), p(130., 130.), p(170., 160.)]), PALETTE[5].1, 3.0, 20.0),
            step_at((250., 150.), 20.0, PALETTE[0].1),
            ann(Shape::Text { text: "Hi 你好".into(), at: p(180., 120.) }, PALETTE[1].1, 3.0, 20.0),
            blur(rect(40., 40., 60., 40.)),
        ]
    }

    #[test]
    fn block_size_follows_mac_rule() {
        assert_eq!(pixelate_block(800), 8);
        assert_eq!(pixelate_block(2560), 20);
    }

    #[test]
    fn highlight_multiplies() {
        let out = render_one(white(100, 100), highlight(rect(0., 0., 100., 100.), rgb(0xFF, 0xCC, 0x00)));
        assert_close(px(&out, 50, 50), (255, 232, 140), 2);
        let out = render_one(black(100, 100), highlight(rect(0., 0., 100., 100.), rgb(0xFF, 0xCC, 0x00)));
        assert_close(px(&out, 50, 50), (0, 0, 0), 1);
    }

    #[test]
    fn blur_pixelates_only_inside() {
        let out = render_one(checker(200, 200), blur(rect(0., 0., 40., 40.)));
        assert_eq!(px(&out, 1, 1), px(&out, 6, 6));
        assert_eq!(px(&out, 100, 100), px(&checker(200, 200), 100, 100));
    }

    #[test]
    fn arrow_tip_reaches_target() {
        let out = render_one(white(200, 100), arrow_red((10., 50.), (190., 50.), 5.0));
        assert_close(px(&out, 187, 50), (255, 59, 48), 30);
        assert_eq!(px(&out, 196, 50), (255, 255, 255));
    }

    #[test]
    fn step_circle_is_filled_with_color() {
        let out = render_one(white(100, 100), step_at((50., 50.), 20.0, rgb(0, 122, 255)));
        assert_close(px(&out, 38, 50), (0, 122, 255), 30);
    }

    #[test]
    fn export_cuts_to_crop() {
        let r = Renderer::new(gradient(100, 100));
        let out = r.export(&[], Some(rect(10., 10., 20., 20.)), f());
        assert_eq!(out.dimensions(), (20, 20));
        assert_eq!(out.get_pixel(0, 0), gradient(100, 100).get_pixel(10, 10));
    }

    #[test]
    fn region_render_matches_export() {
        let r = Renderer::new(gradient(300, 200));
        let anns = sample_annotations();
        let a = r.render_region(&anns, PixelRect { x: 50, y: 40, w: 120, h: 90 }, f());
        let b = r.export(&anns, Some(rect(50., 40., 120., 90.)), f());
        assert_eq!(a, b);
    }

    #[test]
    fn text_is_drawn_in_its_color() {
        let a = ann(Shape::Text { text: "███".into(), at: pos2(10., 10.) }, PALETTE[4].1, 3.0, 40.0);
        let out = render_one(white(200, 100), a);
        let blue = (0..200).flat_map(|x| (0..100).map(move |y| (x, y))).filter(|&(x, y)| px(&out, x, y) == (0, 122, 255)).count();
        assert!(blue > 100, "{blue}");
    }
}
