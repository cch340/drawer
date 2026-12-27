//! The finished recording, in the corner of the screen: play it, copy it, drag it into an app,
//! find it in its folder, or delete it.

use crate::bar::{clock_text, glyph};
use crate::events::{Finished, RecEvent};
use crate::host::{RecCtx, Screenmark, UiWindow};
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{icon, semibold};
use drawer_shell::widgets::{self, accent_button, icon_button};
use egui::{Align, Color32, Key, Layout, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};

pub const SIZE: (f32, f32) = (340.0, 314.0);
const COPY: char = '\u{E8C8}';
const CUT: char = '\u{E8C6}';

pub fn is_gif(path: &std::path::Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif"))
}

fn title(f: &Finished) -> &'static str {
    if f.was.is_some() {
        return "Video compressed";
    }
    match (f.rescued, f.edited, is_gif(&f.path)) {
        (true, ..) => "Recording recovered",
        (_, _, true) => "GIF saved",
        (_, true, _) => "Video saved",
        _ => "Recording saved",
    }
}

pub struct Panel {
    pub finished: Finished,
    texture: Option<egui::TextureHandle>,
}

impl Panel {
    pub fn new(finished: Finished) -> Panel {
        Panel { finished, texture: None }
    }
}

/// "3.4 MB".
pub fn size_text(bytes: u64) -> String {
    match bytes {
        0..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

/// "78% smaller".
pub fn shrunk_text(was: u64, bytes: u64) -> String {
    format!("{:.0}% smaller", (1.0 - bytes as f64 / was.max(1) as f64).max(0.0) * 100.0)
}

impl UiWindow<Screenmark> for Panel {
    fn ui(&mut self, ui: &mut Ui, app: &mut RecCtx) {
        let p = palette(ui);
        let frame = egui::Frame::new().fill(p.popup).stroke(Stroke::new(1.0, p.popup_border)).inner_margin(egui::Margin::same(12));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
            ui.horizontal(|ui| {
                ui.label(semibold(title(&self.finished), 14.0).color(p.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, glyph::CLOSE, "Close (the recording is kept)", true).clicked() {
                        app.events.push(RecEvent::ClosePanel);
                    }
                });
            });
            self.preview(ui, app);
            let f = &self.finished;
            let name = f.path.file_name().unwrap_or_default().to_string_lossy();
            ui.add(egui::Label::new(RichText::new(name).size(12.0).color(p.text)).truncate()).on_hover_text(f.path.display().to_string());
            let mut about = format!("{} × {}  ·  {}", f.size.0, f.size.1, size_text(f.bytes));
            if let Some(was) = f.was {
                about += &format!(", was {}  ·  {}", size_text(was), shrunk_text(was, f.bytes));
            }
            ui.label(RichText::new(about).size(12.0).color(p.text_secondary));
            ui.horizontal(|ui| {
                if accent_button(ui, Some(COPY), "Copy").on_hover_text("Copy the file, to paste into a chat, an email or a folder").clicked() {
                    app.events.push(RecEvent::Copy);
                }
                if !is_gif(&self.finished.path) && widgets::button(ui, Some(CUT), "Edit").on_hover_text("Cut the ends, zoom, add a background, or make a GIF").clicked() {
                    app.events.push(RecEvent::Edit);
                }
                if widgets::button(ui, Some(widgets::glyph::FOLDER), "Folder").on_hover_text("Show it in its folder").clicked() {
                    app.events.push(RecEvent::ShowInFolder);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, widgets::glyph::DELETE, "Move to the Recycle Bin", true).clicked() {
                        app.events.push(RecEvent::Delete);
                    }
                });
            });
        });
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            app.events.push(RecEvent::ClosePanel);
        }
    }

    fn clear_color(&self) -> [f32; 4] {
        egui::Rgba::from(palette_for(drawer_shell::theme::dark_mode()).popup).to_array()
    }

    fn gpu_reset(&mut self) {
        self.texture = None;
    }
}

impl Panel {
    /// The first frame: a click plays it, a drag takes the file out.
    fn preview(&mut self, ui: &mut Ui, app: &mut RecCtx) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 160.0), Sense::click_and_drag());
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 6.0, Color32::from_rgb(18, 18, 20));
        if let Some(picture) = &self.finished.picture {
            let ctx = ui.ctx().clone();
            let texture = self.texture.get_or_insert_with(|| {
                let size = [picture.width() as usize, picture.height() as usize];
                ctx.load_texture("recording", egui::ColorImage::from_rgba_unmultiplied(size, picture.as_raw()), egui::TextureOptions::LINEAR)
            });
            let (w, h) = (picture.width() as f32, picture.height() as f32);
            let scale = (rect.width() / w).min(rect.height() / h);
            let shown = Rect::from_center_size(rect.center(), vec2(w, h) * scale);
            painter.image(texture.id(), shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let dark = Color32::from_black_alpha(if response.hovered() { 200 } else { 140 });
        painter.circle_filled(rect.center(), 22.0, dark);
        let play = painter.layout_no_wrap(glyph::PLAY.to_string(), icon(glyph::PLAY, 18.0).fallback_text_style(egui::TextStyle::Button).font_id(ui), Color32::WHITE);
        painter.galley(rect.center() - play.size() / 2.0, play, Color32::WHITE);
        let time = painter.layout_no_wrap(clock_text(self.finished.seconds), egui::FontId::proportional(12.0), Color32::WHITE);
        let tag = Rect::from_min_size(rect.max - time.size() - vec2(18.0, 12.0), time.size() + vec2(12.0, 6.0));
        painter.rect_filled(tag, 4.0, Color32::from_black_alpha(170));
        painter.galley(tag.min + vec2(6.0, 3.0), time, Color32::WHITE);
        if response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if response.drag_started() {
            app.events.push(RecEvent::DragOut);
        } else if response.clicked() {
            app.events.push(RecEvent::Play);
        }
        response.on_hover_text("Click to play it, or drag it into an app");
    }
}

/// `icon`'s font, for text laid out by hand.
trait FontOf {
    fn font_id(self, ui: &Ui) -> egui::FontId;
}

impl FontOf for RichText {
    fn font_id(self, ui: &Ui) -> egui::FontId {
        let mut job = egui::text::LayoutJob::default();
        self.append_to(&mut job, ui.style(), egui::FontSelection::Default, Align::Center);
        job.sections.first().map_or(egui::FontId::proportional(18.0), |s| s.format.font_id.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!([1, 812_000, 3_440_000, 2_500_000_000].map(size_text), ["1 KB", "812 KB", "3.4 MB", "2.50 GB"]);
        assert_eq!(shrunk_text(25_900_000, 5_600_000), "78% smaller");
    }
}
