//! Text for annotations, step numbers and software-drawn windows (toasts), as filled
//! outlines. Latin text uses Segoe UI; any character Segoe UI lacks (Chinese included)
//! falls back to Microsoft YaHei, chosen per character.
//!
//! Sizes are em sizes in pixels. A line box's top-left is the given origin, and the
//! baseline sits one Latin ascent below it, like `NSString.draw(at:)` in a flipped context.

use ab_glyph::{Font, FontArc, FontVec, GlyphId, OutlineCurve};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Weight {
    Regular,
    Semibold,
    Bold,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FontChoice {
    Latin,
    Cjk,
}

pub struct Fonts {
    regular: FontArc,
    semibold: FontArc,
    bold: FontArc,
    cjk_regular: Option<FontArc>,
    cjk_bold: Option<FontArc>,
    icons: Option<FontArc>,
}

impl Fonts {
    /// The fonts, loaded once from `%WINDIR%\Fonts`.
    pub fn shared() -> &'static Fonts {
        static FONTS: OnceLock<Fonts> = OnceLock::new();
        FONTS.get_or_init(Fonts::load)
    }

    fn load() -> Fonts {
        let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())).join("Fonts");
        let read = |name: &str| std::fs::read(dir.join(name)).ok();
        let required = |name: &str| {
            let bytes = read(name).unwrap_or_else(|| panic!("Cropmark needs the font {name} from {}", dir.display()));
            FontArc::try_from_vec(bytes).unwrap_or_else(|_| panic!("Couldn't read the font {name}"))
        };
        let optional = |name: &str| read(name).and_then(|b| FontVec::try_from_vec_and_index(b, 0).ok()).map(FontArc::new);
        Fonts {
            regular: required("segoeui.ttf"),
            semibold: required("seguisb.ttf"),
            bold: required("segoeuib.ttf"),
            cjk_regular: optional("msyh.ttc"),
            cjk_bold: optional("msyhbd.ttc"),
            icons: optional("SegoeIcons.ttf"),
        }
    }

    fn latin(&self, weight: Weight) -> &FontArc {
        match weight {
            Weight::Regular => &self.regular,
            Weight::Semibold => &self.semibold,
            Weight::Bold => &self.bold,
        }
    }

    fn cjk(&self, weight: Weight) -> Option<&FontArc> {
        match weight {
            Weight::Regular => self.cjk_regular.as_ref(),
            Weight::Semibold | Weight::Bold => self.cjk_bold.as_ref(),
        }
    }

    /// Which font draws `c`: Segoe UI when it has the glyph, else Microsoft YaHei when that does.
    pub fn font_for(&self, c: char, weight: Weight) -> FontChoice {
        if self.latin(weight).glyph_id(c).0 != 0 {
            return FontChoice::Latin;
        }
        match self.cjk(weight) {
            Some(f) if f.glyph_id(c).0 != 0 => FontChoice::Cjk,
            _ => FontChoice::Latin,
        }
    }

    fn font(&self, choice: FontChoice, weight: Weight) -> &FontArc {
        match choice {
            FontChoice::Cjk => self.cjk(weight).unwrap_or(self.latin(weight)),
            FontChoice::Latin => self.latin(weight),
        }
    }

    /// Pixels per font unit, so that one em is `size` pixels.
    fn px_per_unit(font: &FontArc, size: f32) -> f32 {
        size / font.units_per_em().unwrap_or(2048.0)
    }

    fn ascent(&self, size: f32, weight: Weight) -> f32 {
        let f = self.latin(weight);
        f.ascent_unscaled() * Self::px_per_unit(f, size)
    }

    pub fn line_height(&self, size: f32, weight: Weight) -> f32 {
        let f = self.latin(weight);
        (f.ascent_unscaled() - f.descent_unscaled() + f.line_gap_unscaled()) * Self::px_per_unit(f, size)
    }

    /// Lays out one line: each glyph's font, id and pen x (pixels from the line start).
    fn layout(&self, text: &str, size: f32, weight: Weight) -> (Vec<(FontChoice, GlyphId, f32)>, f32) {
        let mut glyphs = Vec::new();
        let mut x = 0.0;
        let mut previous: Option<(FontChoice, GlyphId)> = None;
        for c in text.chars() {
            let choice = self.font_for(c, weight);
            let font = self.font(choice, weight);
            let scale = Self::px_per_unit(font, size);
            let id = font.glyph_id(c);
            if let Some((pc, pid)) = previous
                && pc == choice
            {
                x += font.kern_unscaled(pid, id) * scale;
            }
            glyphs.push((choice, id, x));
            x += font.h_advance_unscaled(id) * scale;
            previous = Some((choice, id));
        }
        (glyphs, x)
    }

    /// Width of the line (with kerning) and its line height.
    pub fn measure(&self, text: &str, size: f32, weight: Weight) -> egui::Vec2 {
        let (_, width) = self.layout(text, size, weight);
        egui::vec2(width, self.line_height(size, weight))
    }

    /// The filled outline of `text` with its line box's top-left at `top_left`.
    /// `None` when nothing would be drawn (empty or blank text).
    pub fn outline(&self, text: &str, size: f32, weight: Weight, top_left: egui::Pos2) -> Option<tiny_skia::Path> {
        let baseline = top_left.y + self.ascent(size, weight);
        let (glyphs, _) = self.layout(text, size, weight);
        let mut pb = tiny_skia::PathBuilder::new();
        for (choice, id, x) in glyphs {
            let font = self.font(choice, weight);
            let scale = Self::px_per_unit(font, size);
            if let Some(outline) = font.outline(id) {
                let ox = top_left.x + x;
                append_curves(&mut pb, &outline.curves, |p| (ox + p.x * scale, baseline - p.y * scale));
            }
        }
        pb.finish()
    }

    /// The outline of a Segoe Fluent Icons glyph, `size` pixels per em, centred on `center`.
    pub fn icon_outline(&self, glyph: char, size: f32, center: egui::Pos2) -> Option<tiny_skia::Path> {
        let font = self.icons.as_ref()?;
        let id = font.glyph_id(glyph);
        if id.0 == 0 {
            return None; // the font's "missing glyph" box
        }
        let outline = font.outline(id)?;
        let scale = Self::px_per_unit(font, size);
        let b = outline.bounds;
        let (cx, cy) = ((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
        let mut pb = tiny_skia::PathBuilder::new();
        append_curves(&mut pb, &outline.curves, |p| (center.x + (p.x - cx) * scale, center.y - (p.y - cy) * scale));
        pb.finish()
    }
}

/// Adds glyph curves (font units, y up) to a path, mapping each point with `map`.
/// A new contour starts wherever a curve doesn't continue from the previous one.
fn append_curves(pb: &mut tiny_skia::PathBuilder, curves: &[OutlineCurve], map: impl Fn(ab_glyph::Point) -> (f32, f32)) {
    let mut last: Option<ab_glyph::Point> = None;
    let start = |pb: &mut tiny_skia::PathBuilder, p: ab_glyph::Point, last: &Option<ab_glyph::Point>| {
        if last.map(|l| (l.x - p.x).abs() > 1e-3 || (l.y - p.y).abs() > 1e-3).unwrap_or(true) {
            if last.is_some() {
                pb.close();
            }
            let (x, y) = map(p);
            pb.move_to(x, y);
        }
    };
    for curve in curves {
        match *curve {
            OutlineCurve::Line(a, b) => {
                start(pb, a, &last);
                let (x, y) = map(b);
                pb.line_to(x, y);
                last = Some(b);
            }
            OutlineCurve::Quad(a, c, b) => {
                start(pb, a, &last);
                let (cx, cy) = map(c);
                let (x, y) = map(b);
                pb.quad_to(cx, cy, x, y);
                last = Some(b);
            }
            OutlineCurve::Cubic(a, c1, c2, b) => {
                start(pb, a, &last);
                let (c1x, c1y) = map(c1);
                let (c2x, c2y) = map(c2);
                let (x, y) = map(b);
                pb.cubic_to(c1x, c1y, c2x, c2y, x, y);
                last = Some(b);
            }
        }
    }
    if last.is_some() {
        pb.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn latin_and_cjk_pick_the_right_font() {
        let f = Fonts::shared();
        assert_eq!(f.font_for('A', Weight::Semibold), FontChoice::Latin);
        assert_eq!(f.font_for('你', Weight::Semibold), FontChoice::Cjk);
    }

    #[test]
    fn line_height_matches_segoe_metrics() {
        let h = Fonts::shared().line_height(20.0, Weight::Semibold);
        assert!((25.0..=28.0).contains(&h), "{h}");
    }

    #[test]
    fn measure_grows_with_text() {
        let f = Fonts::shared();
        assert!(f.measure("Hello world", 20.0, Weight::Semibold).x > f.measure("Hello", 20.0, Weight::Semibold).x);
    }

    #[test]
    fn chinese_outline_is_two_full_width_glyphs() {
        let p = Fonts::shared().outline("你好", 40.0, Weight::Semibold, pos2(0., 0.)).unwrap();
        let b = p.bounds();
        assert!(b.width() > 60.0 && b.width() < 90.0, "{:?}", b);
    }

    #[test]
    fn outline_sits_below_top_left() {
        let p = Fonts::shared().outline("H", 20.0, Weight::Semibold, pos2(10., 10.)).unwrap();
        assert!(p.bounds().top() >= 10.0 && p.bounds().bottom() <= 10.0 + 28.0, "{:?}", p.bounds());
    }

    #[test]
    fn blank_text_has_no_outline() {
        assert!(Fonts::shared().outline("  ", 20.0, Weight::Semibold, pos2(0., 0.)).is_none());
    }

    #[test]
    fn missing_icon_is_none() {
        assert!(Fonts::shared().icon_outline('\u{10FFFD}', 20.0, pos2(0., 0.)).is_none());
    }

    #[test]
    fn icon_is_centred() {
        let p = Fonts::shared().icon_outline('\u{E8C8}', 20.0, pos2(50., 50.)).unwrap();
        let b = p.bounds();
        assert!(((b.left() + b.right()) / 2.0 - 50.0).abs() < 1.0 && ((b.top() + b.bottom()) / 2.0 - 50.0).abs() < 1.0, "{:?}", b);
    }
}
