//! Words in the pictures Screenmark draws itself (the countdown, shortcuts), in Windows' font.

use ab_glyph::{Font as _, FontVec, PxScale, ScaleFont, point};
use std::sync::OnceLock;
use tiny_skia::{Pixmap, PremultipliedColorU8};

pub struct Font(Option<FontVec>);

impl Font {
    /// Segoe UI Semibold; nothing is drawn if Windows has none of its fonts.
    pub fn semibold() -> &'static Font {
        static FONT: OnceLock<Font> = OnceLock::new();
        FONT.get_or_init(|| {
            let fonts = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts");
            Font(["seguisb.ttf", "segoeui.ttf", "arial.ttf"].iter().find_map(|f| FontVec::try_from_vec(std::fs::read(fonts.join(f)).ok()?).ok()))
        })
    }

    pub fn width(&self, text: &str, px: f32) -> f32 {
        let Some(font) = &self.0 else { return 0.0 };
        let font = font.as_scaled(PxScale::from(px));
        text.chars().map(|c| font.h_advance(font.glyph_id(c))).sum()
    }

    /// Draws `text` with the middle of its capitals at `center`. `color`: RGBA, not premultiplied.
    pub fn draw_centered(&self, to: &mut Pixmap, text: &str, px: f32, center: (f32, f32), color: [u8; 4]) {
        let Some(font) = &self.0 else { return };
        let scale = PxScale::from(px);
        let capital = font.outline_glyph(font.glyph_id('H').with_scale(scale)).map_or(px * 0.5, |g| g.px_bounds().height());
        let baseline = center.1 + capital / 2.0;
        let mut x = center.0 - self.width(text, px) / 2.0;
        let (w, h) = (to.width() as i32, to.height() as i32);
        for c in text.chars() {
            let id = font.glyph_id(c);
            if let Some(outline) = font.outline_glyph(id.with_scale_and_position(scale, point(x, baseline))) {
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    let (px, py) = (bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32);
                    if (0..w).contains(&px) && (0..h).contains(&py) {
                        let pixel = &mut to.pixels_mut()[(py * w + px) as usize];
                        *pixel = over(*pixel, color, coverage.clamp(0.0, 1.0));
                    }
                });
            }
            x += font.as_scaled(scale).h_advance(id);
        }
    }
}

fn over(under: PremultipliedColorU8, color: [u8; 4], coverage: f32) -> PremultipliedColorU8 {
    let a = color[3] as f32 / 255.0 * coverage;
    let mix = |top: f32, below: u8| (top * a + below as f32 * (1.0 - a)).round() as u8;
    let alpha = mix(255.0, under.alpha());
    let channel = |top: u8, below: u8| mix(top as f32, below).min(alpha);
    PremultipliedColorU8::from_rgba(channel(color[0], under.red()), channel(color[1], under.green()), channel(color[2], under.blue()), alpha)
        .expect("no channel is above alpha")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_centered() {
        let mut p = Pixmap::new(200, 100).unwrap();
        Font::semibold().draw_centered(&mut p, "H", 60.0, (100.0, 50.0), [255, 0, 0, 255]);
        let lit: Vec<(i32, i32)> = (0..20_000).filter(|i| p.pixels()[*i as usize].alpha() > 128).map(|i| (i % 200, i / 200)).collect();
        let mid = |f: fn(&(i32, i32)) -> i32| (lit.iter().map(f).min().unwrap() + lit.iter().map(f).max().unwrap()) as f32 / 2.0;
        assert!((mid(|p| p.0) - 100.0).abs() < 3.0 && (mid(|p| p.1) - 50.0).abs() < 2.0);
        assert!(Font::semibold().width("HH", 60.0) > 60.0);
    }
}
