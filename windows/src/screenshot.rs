//! Types shared by capture, the editor, pins and export.

use image::RgbaImage;

/// A rectangle in whole physical pixels.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl PixelRect {
    pub fn from_corners(a: (i32, i32), b: (i32, i32)) -> PixelRect {
        PixelRect {
            x: a.0.min(b.0),
            y: a.1.min(b.1),
            w: a.0.abs_diff(b.0),
            h: a.1.abs_diff(b.1),
        }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w as i32
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.h as i32
    }

    pub fn is_empty(&self) -> bool {
        self.w == 0 || self.h == 0
    }

    /// The overlap of two rects, or `None` if they don't overlap.
    pub fn intersect(&self, other: &PixelRect) -> Option<PixelRect> {
        let x0 = self.x.max(other.x);
        let y0 = self.y.max(other.y);
        let x1 = self.right().min(other.right());
        let y1 = self.bottom().min(other.bottom());
        (x1 > x0 && y1 > y0).then(|| PixelRect { x: x0, y: y0, w: (x1 - x0) as u32, h: (y1 - y0) as u32 })
    }

    pub fn translate(&self, dx: i32, dy: i32) -> PixelRect {
        PixelRect { x: self.x + dx, y: self.y + dy, ..*self }
    }

    /// Whether pixel (x, y) is inside (right and bottom edges excluded).
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn to_rect(&self) -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(self.x as f32, self.y as f32), egui::vec2(self.w as f32, self.h as f32))
    }

    /// The smallest whole-pixel rect containing `r` (like Core Graphics' `integral`).
    pub fn from_rect_rounded(r: egui::Rect) -> PixelRect {
        let x0 = r.min.x.floor() as i32;
        let y0 = r.min.y.floor() as i32;
        let x1 = r.max.x.ceil() as i32;
        let y1 = r.max.y.ceil() as i32;
        PixelRect::from_corners((x0, y0), (x1, y1))
    }
}

/// A captured image and the scale (DPI / 96) of the monitor it came from.
#[derive(Clone, Debug)]
pub struct Screenshot {
    pub image: RgbaImage,
    pub scale: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_rect_rounded_goes_outward() {
        let r = PixelRect::from_rect_rounded(egui::Rect::from_min_max(egui::pos2(1.4, 2.6), egui::pos2(10.2, 11.0)));
        assert_eq!((r.x, r.y, r.w, r.h), (1, 2, 10, 9));
    }

    #[test]
    fn intersect_clips() {
        let a = PixelRect { x: 0, y: 0, w: 100, h: 100 };
        assert_eq!(a.intersect(&PixelRect { x: 90, y: -10, w: 50, h: 50 }), Some(PixelRect { x: 90, y: 0, w: 10, h: 40 }));
        assert_eq!(a.intersect(&PixelRect { x: 200, y: 0, w: 5, h: 5 }), None);
    }

    #[test]
    fn corners_in_any_order() {
        assert_eq!(PixelRect::from_corners((10, 20), (4, 2)), PixelRect { x: 4, y: 2, w: 6, h: 18 });
    }

    #[test]
    fn contains_is_half_open() {
        let r = PixelRect { x: 0, y: 0, w: 10, h: 10 };
        assert!(r.contains(0, 0) && r.contains(9, 9) && !r.contains(10, 5));
    }
}
