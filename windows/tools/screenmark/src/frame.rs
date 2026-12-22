//! What shows on the screen around the area: crop marks and a thin line just outside it, and
//! the countdown over it. Drawn in windows that let clicks through and aren't recorded.

use crate::text::Font;
use drawer_shell::PixelRect;
use drawer_shell::layered::LayeredWindow;
use drawer_shell::marks::crop_marks_path;
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, Transform};

/// How far outside the area the marks reach, in points.
const REACH: f32 = 24.0;

/// The four strips around `area`, each `reach` thick: a window over the whole area would make
/// Windows draw the screen the slow way for as long as the recording lasts.
fn strips(area: PixelRect, reach: i32) -> [PixelRect; 4] {
    let r = reach as u32;
    let wide = area.w + 2 * r;
    [
        PixelRect { x: area.x - reach, y: area.y - reach, w: wide, h: r },
        PixelRect { x: area.x - reach, y: area.bottom(), w: wide, h: r },
        PixelRect { x: area.x - reach, y: area.y, w: r, h: area.h },
        PixelRect { x: area.right(), y: area.y, w: r, h: area.h },
    ]
}

/// The part of the marks that falls in `strip`.
fn draw(area: PixelRect, strip: PixelRect, scale: f32, color: egui::Color32) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(strip.w, strip.h)?;
    // The line's inner edge is the area's edge: nothing is drawn over what's recorded.
    let line = tiny_skia::Rect::from_xywh((area.x - strip.x) as f32, (area.y - strip.y) as f32, area.w as f32, area.h as f32)?;
    let thin = (1.0 * scale).round().max(1.0);
    let outline = PathBuilder::from_rect(line.outset(thin / 2.0, thin / 2.0)?);
    let marks = crop_marks_path(line, 14.0 * scale, 6.0 * scale)?;
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    for (path, width, rgba) in [
        (&outline, thin, [255, 255, 255, 150]),
        (&marks, 4.0 * scale, [0, 0, 0, 115]),
        (&marks, 2.0 * scale, [color.r(), color.g(), color.b(), 255]),
    ] {
        paint.set_color_rgba8(rgba[0], rgba[1], rgba[2], rgba[3]);
        let stroke = Stroke { width, line_cap: LineCap::Round, ..Default::default() };
        pixmap.stroke_path(path, &paint, &stroke, Transform::identity(), None);
    }
    Some(pixmap)
}

pub struct Frame {
    area: PixelRect,
    scale: f32,
    /// Kept while it's shown.
    _strips: Vec<LayeredWindow>,
    countdown: Option<LayeredWindow>,
}

impl Frame {
    /// The marks around `area`. None around a whole screen: they'd be on the next one.
    pub fn show(area: PixelRect, scale: f32, full_screen: bool) -> Frame {
        let reach = (REACH * scale).ceil() as i32;
        let mut shown = Vec::new();
        for strip in strips(area, reach).into_iter().filter(|_| !full_screen) {
            if let Some(pixmap) = draw(area, strip, scale, drawer_shell::theme::accent()) {
                let window = LayeredWindow::new(strip, true, |_| {});
                window.update(&pixmap, (strip.x, strip.y), 255);
                window.show(false);
                shown.push(window);
            }
        }
        Frame { area, scale, _strips: shown, countdown: None }
    }

    /// The seconds to go, over the middle of the area; `None` takes them away.
    pub fn count(&mut self, seconds: Option<u32>) {
        let Some(seconds) = seconds else {
            self.countdown = None;
            return;
        };
        let side = (120.0 * self.scale).round().max(1.0) as u32;
        let at = (self.area.x + (self.area.w as i32 - side as i32) / 2, self.area.y + (self.area.h as i32 - side as i32) / 2);
        let Some(pixmap) = countdown(seconds, side) else { return };
        let window = self.countdown.get_or_insert_with(|| LayeredWindow::new(PixelRect { x: at.0, y: at.1, w: side, h: side }, true, |_| {}));
        window.update(&pixmap, at, 255);
        window.show(false);
    }
}

fn countdown(seconds: u32, side: u32) -> Option<Pixmap> {
    let mut pixmap = Pixmap::new(side, side)?;
    let s = side as f32;
    let mut paint = Paint { anti_alias: true, ..Default::default() };
    paint.set_color_rgba8(20, 20, 22, 215);
    let circle = PathBuilder::from_circle(s / 2.0, s / 2.0, s / 2.0 - 1.0)?;
    pixmap.fill_path(&circle, &paint, FillRule::Winding, Transform::identity(), None);
    Font::semibold().draw_centered(&mut pixmap, &seconds.to_string(), s * 0.5, (s / 2.0, s / 2.0), [255; 4]);
    Some(pixmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strips_surround_the_area_without_touching_it() {
        let area = PixelRect { x: 100, y: 50, w: 640, h: 360 };
        let around = strips(area, 24);
        assert!(around.iter().all(|s| s.intersect(&area).is_none()), "{around:?}");
        assert_eq!(around.iter().map(|s| s.w * s.h).sum::<u32>(), 688 * 408 - 640 * 360, "no gaps, no overlaps");
    }

    #[test]
    fn every_strip_has_some_of_the_marks() {
        let area = PixelRect { x: 100, y: 50, w: 200, h: 100 };
        for strip in strips(area, 24) {
            let p = draw(area, strip, 1.0, egui::Color32::RED).unwrap();
            assert!(p.pixels().iter().any(|p| p.alpha() > 100), "{strip:?}");
        }
    }

    #[test]
    fn the_countdown_is_white_on_dark() {
        let p = countdown(3, 120).unwrap();
        assert!(p.pixels().iter().filter(|p| p.red() > 240).count() > 100);
        assert_eq!(p.pixel(0, 0).unwrap().alpha(), 0);
    }
}
