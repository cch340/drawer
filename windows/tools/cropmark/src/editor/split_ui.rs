//! Split into rows, in the editor: the cuts Cropmark found, drawn across the screenshot, to
//! move (drag), add (click between them) or remove (right-click, or drag off the image), then
//! "Send to Clipmark". Each row's text is read on a worker thread, and the rows arrive at the
//! app as `AppEvent::RowsReady`. See `crate::split` for how the cuts are found.

use super::view::ViewTransform;
use crate::split::{self, MIN_ROW, RowBatch};
use drawer_shell::style::palette;
use drawer_shell::theme::accent;
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, Stroke, pos2, vec2};
use image::RgbaImage;

/// How near (screen points) the pointer must be to a line to take it.
const GRAB: f32 = 6.0;

pub struct SplitMode {
    /// The finished screenshot (annotations drawn): what the row images are cut from.
    pub image: RgbaImage,
    /// The same area without annotations: where rows and text are read.
    pub plain: RgbaImage,
    /// Where to cut, in the image's rows (top to bottom).
    pub cuts: Vec<u32>,
    /// The table's vertical gridlines: where its columns split.
    pub columns: Vec<u32>,
    /// Put the first row (the column titles) on top of every row.
    pub header: bool,
    /// What Clipmark calls the collection.
    pub name: String,
    drag: Option<usize>,
    hover: Option<usize>,
}

impl SplitMode {
    pub fn new(image: RgbaImage, plain: RgbaImage, name: String) -> SplitMode {
        let cuts = split::find_cuts(&plain);
        let columns = split::vertical_lines(&plain);
        SplitMode { image, plain, cuts, columns, header: false, name, drag: None, hover: None }
    }

    fn height(&self) -> u32 {
        self.image.height()
    }

    /// The rows sent: every strip, or all but the first when it's the repeated header.
    pub fn row_count(&self) -> usize {
        let n = split::rows(&self.cuts, self.height()).len();
        if self.header { n.saturating_sub(1) } else { n }
    }

    /// The image's row (pixels, from the top of the shown area) under a screen point.
    fn image_y(view: &ViewTransform, region: Rect, p: Pos2) -> f32 {
        view.screen_to_image_unclamped(p).y - region.min.y
    }

    fn screen_y(view: &ViewTransform, region: Rect, y: u32) -> f32 {
        view.image_to_screen(pos2(region.min.x, region.min.y + y as f32)).y
    }

    /// The pointer over the screenshot: hover, drag, add and remove cuts.
    pub fn pointer(&mut self, ctx: &egui::Context, response: &Response, view: &ViewTransform, region: Rect) {
        let (pos, pressed, down, released, secondary) = ctx.input(|i| {
            (i.pointer.hover_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.pointer.secondary_clicked())
        });
        let Some(pos) = pos else {
            self.hover = None;
            return;
        };
        let h = self.height();
        let near = self
            .cuts
            .iter()
            .enumerate()
            .map(|(i, c)| (i, (Self::screen_y(view, region, *c) - pos.y).abs()))
            .filter(|(_, d)| *d <= GRAB)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        self.hover = if response.hovered() || self.drag.is_some() { near } else { None };
        let y = Self::image_y(view, region, pos);
        if let Some(i) = self.drag {
            if down {
                self.cuts[i] = y.round().clamp(0.0, h as f32) as u32;
            }
            if released || !down {
                self.drag = None;
                // Dragged off the image, or onto the edge: removed.
                if y < MIN_ROW as f32 || y > (h - MIN_ROW.min(h)) as f32 {
                    self.cuts.remove(i);
                }
                self.cuts.sort_unstable();
                self.cuts.dedup();
            }
        } else if pressed && response.hovered() {
            match near {
                Some(i) => self.drag = Some(i),
                None if y > MIN_ROW as f32 && y < (h.saturating_sub(MIN_ROW)) as f32 => {
                    self.cuts.push(y.round() as u32);
                    self.cuts.sort_unstable();
                    self.cuts.dedup();
                }
                None => {}
            }
        }
        if secondary
            && response.hovered()
            && let Some(i) = near
        {
            self.cuts.remove(i);
            self.hover = None;
        }
        if self.hover.is_some() || self.drag.is_some() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
        } else if response.hovered() {
            ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        }
    }

    /// The cut lines across the screenshot, a number beside each row, and a shade over the
    /// header when it's repeated.
    pub fn paint(&self, ui: &egui::Ui, view: &ViewTransform, region: Rect) {
        let painter = ui.painter();
        let a = accent();
        let screen = view.screen_rect();
        let rows = split::rows(&self.cuts, self.height());
        // Row numbers in a pill at the left edge of each row.
        for (i, (top, bottom)) in rows.iter().enumerate() {
            let (t, b) = (Self::screen_y(view, region, *top), Self::screen_y(view, region, *bottom));
            if b - t < 14.0 {
                continue;
            }
            let label = match (self.header, i) {
                (true, 0) => "Header".to_string(),
                (true, n) => n.to_string(),
                (false, n) => (n + 1).to_string(),
            };
            if self.header && i == 0 {
                painter.rect_filled(Rect::from_min_max(pos2(screen.left(), t), pos2(screen.right(), b)), 0.0, Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), 28));
            }
            let galley = painter.layout_no_wrap(label, FontId::proportional(11.0), Color32::WHITE);
            let pill = Rect::from_min_size(pos2(screen.left() + 4.0, (t + b) / 2.0 - 9.0), vec2(galley.size().x + 12.0, 18.0));
            painter.rect_filled(pill, 9.0, Color32::from_black_alpha(170));
            painter.galley(pill.center() - galley.size() / 2.0, galley, Color32::WHITE);
        }
        for (i, cut) in self.cuts.iter().enumerate() {
            let y = Self::screen_y(view, region, *cut);
            let active = self.hover == Some(i) || self.drag == Some(i);
            let width = if active { 3.0 } else { 2.0 };
            painter.line_segment([pos2(screen.left(), y), pos2(screen.right(), y)], Stroke::new(width + 2.0, Color32::from_white_alpha(150)));
            painter.line_segment([pos2(screen.left(), y), pos2(screen.right(), y)], Stroke::new(width, a));
            // A grip just right of the image, to show it can be dragged.
            let grip = Rect::from_center_size(pos2(screen.right() + 12.0, y), vec2(18.0, 14.0));
            painter.rect_filled(grip, 4.0, a);
            painter.text(grip.center(), Align2::CENTER_CENTER, "↕", FontId::proportional(10.0), Color32::WHITE);
        }
    }

    /// The bar over the canvas while splitting: how many rows, the header switch, the name,
    /// Cancel and Send. Returns what was chosen.
    pub fn bar(&mut self, ui: &mut egui::Ui) -> SplitChoice {
        use drawer_shell::widgets::{accent_button, button, switch};
        let p = palette(ui);
        let mut choice = SplitChoice::None;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(drawer_shell::theme::semibold("Split into rows", 14.0).color(p.text));
            let n = self.row_count();
            ui.label(egui::RichText::new(if n == 1 { "1 row".to_string() } else { format!("{n} rows") }).size(13.0).color(p.text_secondary));
            ui.add_space(8.0);
            switch(ui, &mut self.header, accent());
            ui.label(egui::RichText::new("Repeat header").size(13.0).color(p.text)).on_hover_text("Put the first row (the column titles) on top of every row");
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Name").size(13.0).color(p.text_secondary));
            ui.add(egui::TextEdit::singleline(&mut self.name).desired_width(180.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if accent_button(ui, None, "Send to Clipmark").on_hover_text("Each row becomes a clip in Clipmark (Enter)").clicked() {
                    choice = SplitChoice::Send;
                }
                if button(ui, None, "Cancel").on_hover_text("Esc").clicked() {
                    choice = SplitChoice::Cancel;
                }
            });
        });
        choice
    }

    /// What the worker needs to make the rows (everything but the editor's state).
    pub fn job(&self) -> SplitJob {
        SplitJob {
            image: self.image.clone(),
            plain: self.plain.clone(),
            cuts: self.cuts.clone(),
            columns: self.columns.clone(),
            header: self.header,
            name: if self.name.trim().is_empty() { "Rows".to_string() } else { self.name.trim().to_string() },
        }
    }
}

/// What the split bar asked for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SplitChoice {
    None,
    Send,
    Cancel,
}

/// The rows to make, on a worker thread.
pub struct SplitJob {
    image: RgbaImage,
    plain: RgbaImage,
    cuts: Vec<u32>,
    columns: Vec<u32>,
    header: bool,
    name: String,
}

impl SplitJob {
    pub fn rows(&self) -> usize {
        let n = split::rows(&self.cuts, self.image.height()).len();
        if self.header { n.saturating_sub(1) } else { n }
    }

    /// Cuts the rows and reads each one's text (OCR: slow, so off the UI thread). `read` reads
    /// a row's words (the real OCR, or a stand-in for tests).
    pub fn run(self, read: impl Fn(&RgbaImage) -> Vec<split::Word>) -> RowBatch {
        let strips = split::rows(&self.cuts, self.image.height());
        let header = self.header.then(|| strips.first().copied()).flatten();
        let w = self.image.width();
        let gap = (w as f32 * 0.02).max(16.0);
        let rows = strips
            .iter()
            .skip(usize::from(header.is_some()))
            .map(|&(top, bottom)| {
                let picture = split::row_image(&self.image, (top, bottom), header);
                let plain = image::imageops::crop_imm(&self.plain, 0, top, w, bottom - top).to_image();
                let text = split::row_text(&read(&plain), &self.columns, gap);
                (picture, text)
            })
            .collect();
        RowBatch { name: self.name, rows }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn table() -> RgbaImage {
        let mut img = RgbaImage::from_pixel(300, 121, Rgba([255, 255, 255, 255]));
        for r in 0..=4 {
            for x in 0..300 {
                img.put_pixel(x, r * 30, Rgba([190, 190, 190, 255]));
            }
        }
        img
    }

    #[test]
    fn a_job_makes_one_clip_per_row_with_the_header_on_top() {
        let img = table();
        let mut mode = SplitMode::new(img.clone(), img, "Invoices".into());
        assert_eq!(mode.cuts, vec![30, 60, 90]);
        assert_eq!(mode.row_count(), 4);
        mode.header = true;
        assert_eq!(mode.row_count(), 3, "the header isn't a row of its own");
        let batch = mode.job().run(|_| vec![split::Word { left: 10.0, right: 40.0, text: "x".into() }]);
        assert_eq!(batch.name, "Invoices");
        assert_eq!(batch.rows.len(), 3);
        // Header (30 px) + row (30 px).
        assert_eq!(batch.rows[0].0.height(), 60);
        assert_eq!(batch.rows[0].1, "x");
    }

    /// A real table: three rows of text in two columns, with gridlines, read by the real OCR.
    #[test]
    fn rows_are_read_into_tab_separated_columns() {
        use crate::annotations::model::{Annotation, Shape};
        use crate::annotations::render::Renderer;
        use crate::annotations::text::Fonts;
        let (w, row_h) = (720u32, 70u32);
        let mut img = RgbaImage::from_pixel(w, row_h * 3 + 1, Rgba([255, 255, 255, 255]));
        for r in 0..=3 {
            for x in 0..w {
                img.put_pixel(x, r * row_h, Rgba([200, 200, 200, 255]));
            }
        }
        for y in 0..img.height() {
            img.put_pixel(360, y, Rgba([200, 200, 200, 255]));
        }
        let cells = [("Acme", "1200"), ("Bolt", "3400"), ("Core", "5600")];
        let mut notes = Vec::new();
        for (r, (a, b)) in cells.iter().enumerate() {
            let y = r as f32 * row_h as f32 + 14.0;
            for (x, text) in [(30.0, a), (400.0, b)] {
                notes.push(Annotation { shape: Shape::Text { text: text.to_string(), at: egui::pos2(x, y) }, color: egui::Color32::BLACK, line_width: 3.0, font_size: 34.0 });
            }
        }
        let img = Renderer::new(img).export(&notes, None, Fonts::shared());
        let mode = SplitMode::new(img.clone(), img, "Prices".into());
        assert_eq!(mode.cuts, vec![row_h, row_h * 2]);
        assert_eq!(mode.columns, vec![360]);
        let batch = mode.job().run(crate::capture::ocr::recognize_words);
        let texts: Vec<&str> = batch.rows.iter().map(|(_, t)| t.as_str()).collect();
        assert_eq!(texts, ["Acme\t1200", "Bolt\t3400", "Core\t5600"]);
    }
    #[test]
    fn an_empty_name_becomes_rows() {
        let img = table();
        let mode = SplitMode::new(img.clone(), img, "  ".into());
        assert_eq!(mode.job().name, "Rows");
    }
}
