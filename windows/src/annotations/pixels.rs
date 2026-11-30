//! Pixel lookups on a screenshot: the color under the pointer, and how far the same color
//! continues in each direction (the editor's ruler). Port of the Mac `PixelBuffer`.

use image::RgbaImage;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// "#RRGGBB", uppercase.
    pub fn hex(&self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn is_close(&self, other: Rgb, tolerance: u8) -> bool {
        self.r.abs_diff(other.r) <= tolerance && self.g.abs_diff(other.g) <= tolerance && self.b.abs_diff(other.b) <= tolerance
    }
}

/// The color at (x, y), clamped to the image.
pub fn color_at(img: &RgbaImage, x: i64, y: i64) -> Rgb {
    let cx = x.clamp(0, img.width() as i64 - 1) as u32;
    let cy = y.clamp(0, img.height() as i64 - 1) as u32;
    let p = img.get_pixel(cx, cy).0;
    Rgb { r: p[0], g: p[1], b: p[2] }
}

/// Inclusive pixel bounds of the run of similar color through a point.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub left: u32,
    pub right: u32,
    pub top: u32,
    pub bottom: u32,
}

/// How far the color at (x, y) continues left, right, up and down, within `tolerance` per channel.
pub fn span(img: &RgbaImage, x: u32, y: u32, tolerance: u8) -> Span {
    let (w, h) = (img.width(), img.height());
    let (x, y) = (x.min(w - 1), y.min(h - 1));
    let base = color_at(img, x as i64, y as i64);
    let same = |px: u32, py: u32| color_at(img, px as i64, py as i64).is_close(base, tolerance);
    let (mut left, mut right, mut top, mut bottom) = (x, x, y, y);
    while left > 0 && same(left - 1, y) {
        left -= 1;
    }
    while right < w - 1 && same(right + 1, y) {
        right += 1;
    }
    while top > 0 && same(x, top - 1) {
        top -= 1;
    }
    while bottom < h - 1 && same(x, bottom + 1) {
        bottom += 1;
    }
    Span { left, right, top, bottom }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    /// 20 × 20 black with a white square covering x, y in 5..15.
    fn test_square() -> RgbaImage {
        RgbaImage::from_fn(20, 20, |x, y| {
            if (5..15).contains(&x) && (5..15).contains(&y) { Rgba([255, 255, 255, 255]) } else { Rgba([0, 0, 0, 255]) }
        })
    }

    /// Like `test_square`, but the white alternates between 250 and 255.
    fn noisy_square() -> RgbaImage {
        RgbaImage::from_fn(20, 20, |x, y| {
            if (5..15).contains(&x) && (5..15).contains(&y) {
                let v = if (x + y) % 2 == 0 { 250 } else { 255 };
                Rgba([v, v, v, 255])
            } else {
                Rgba([0, 0, 0, 255])
            }
        })
    }

    #[test]
    fn hex_is_uppercase_with_hash() {
        assert_eq!(Rgb { r: 0xE0, g: 0x21, b: 0x8A }.hex(), "#E0218A");
    }

    #[test]
    fn color_at_clamps() {
        let img = test_square();
        assert_eq!(color_at(&img, -3, 0), color_at(&img, 0, 0));
        assert_eq!(color_at(&img, 999, 999), color_at(&img, 19, 19));
        assert_eq!(color_at(&img, 8, 8), Rgb { r: 255, g: 255, b: 255 });
    }

    #[test]
    fn span_finds_same_color_run() {
        let s = span(&test_square(), 8, 8, 12);
        assert_eq!((s.left, s.right, s.top, s.bottom), (5, 14, 5, 14));
    }

    #[test]
    fn span_tolerates_small_differences() {
        let s = span(&noisy_square(), 8, 8, 12);
        assert_eq!((s.left, s.right), (5, 14));
    }
}
