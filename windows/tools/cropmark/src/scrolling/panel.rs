//! The small panel shown during a scrolling capture: status, Cancel and Done.
//! Port of the Mac `ScrollPanel`.

use crate::PixelRect;
use crate::app::events::AppEvent;
use crate::app::host::{AppCtx, Cropmark, UiWindow};
use crate::ui::brand::accent;
use crate::ui::theme::icon;
use egui::{Align, Color32, Layout, RichText, Vec2};

/// The panel's size in points.
pub const SIZE: (f32, f32) = (456.0, 64.0);

/// Where the panel goes: below the border if it fits in `work`, else above, else inside the
/// area at its bottom; always centred on the area and kept inside `work`.
pub fn panel_position(area: PixelRect, panel: (u32, u32), work: PixelRect, gap: u32, scale: f32) -> (i32, i32) {
    let margin = super::border::margin_px(scale) as i32;
    let (pw, ph, gap) = (panel.0 as i32, panel.1 as i32, gap as i32);
    let below = area.bottom() + margin + gap;
    let above = area.y - margin - gap - ph;
    let y = if below + ph <= work.bottom() {
        below
    } else if above >= work.y {
        above
    } else {
        area.bottom() - ph - gap
    };
    let x = area.x + (area.w as i32 - pw) / 2;
    (x.min(work.right() - pw).max(work.x), y.min(work.bottom() - ph).max(work.y))
}

/// Live progress, as the panel shows it.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct ScrollStatus {
    pub pixels: u32,
    pub lost_track: bool,
    pub problem: Option<String>,
}

impl ScrollStatus {
    pub fn title(&self) -> &'static str {
        if self.problem.is_some() {
            "Can't capture"
        } else if self.lost_track {
            "Lost track"
        } else {
            "Scroll down slowly"
        }
    }

    pub fn detail(&self) -> String {
        if let Some(problem) = &self.problem {
            problem.clone()
        } else if self.lost_track {
            "Scroll back a little, then go slower".into()
        } else {
            format!("{} px captured", with_thousands(self.pixels))
        }
    }

    pub fn failing(&self) -> bool {
        self.lost_track || self.problem.is_some()
    }
}

/// 12345 becomes "12,345".
pub fn with_thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub struct ScrollPanel {
    status: ScrollStatus,
    sent: bool,
}

impl ScrollPanel {
    pub fn new() -> ScrollPanel {
        ScrollPanel { status: ScrollStatus::default(), sent: false }
    }

    pub fn set_status(&mut self, status: ScrollStatus) {
        self.status = status;
    }

    pub fn status(&self) -> &ScrollStatus {
        &self.status
    }

    fn finish(&mut self, keep: bool, app: &mut AppCtx) {
        if !self.sent {
            self.sent = true;
            app.events.push(AppEvent::ScrollFinish { keep });
        }
    }
}

impl Default for ScrollPanel {
    fn default() -> Self {
        Self::new()
    }
}

impl UiWindow<Cropmark> for ScrollPanel {
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut AppCtx) {
        let ctx = ui.ctx().clone();
        let (enter, escape) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if enter {
            self.finish(true, app);
        } else if escape {
            self.finish(false, app);
        }
        let dark = ui.visuals().dark_mode;
        let fill = if dark { Color32::from_rgb(0x2B, 0x2B, 0x2E) } else { Color32::from_rgb(0xF6, 0xF6, 0xF8) };
        let frame = egui::Frame::new().fill(fill).stroke(egui::Stroke::new(1.0, Color32::from_gray(if dark { 80 } else { 200 })));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(12.0);
                let accent = if self.status.failing() { Color32::from_rgb(0xFF, 0x95, 0x00) } else { accent() };
                let glyph = if self.status.failing() { '\u{E7BA}' } else { '\u{E74B}' };
                ui.label(icon(glyph, 22.0).color(accent));
                ui.add_space(4.0);
                ui.allocate_ui_with_layout(Vec2::new(220.0, 40.0), Layout::top_down(Align::Min), |ui| {
                    ui.add_space(2.0);
                    ui.label(RichText::new(self.status.title()).size(14.0).strong());
                    let detail = RichText::new(self.status.detail()).size(12.0).color(ui.visuals().weak_text_color());
                    ui.add(egui::Label::new(detail).truncate());
                });
                ui.add_space(6.0);
                if ui.add(egui::Button::new("Cancel").min_size(Vec2::new(72.0, 32.0))).clicked() {
                    self.finish(false, app);
                }
                let done = egui::Button::new(RichText::new("Done").color(Color32::WHITE).strong())
                    .fill(crate::ui::brand::accent())
                    .min_size(Vec2::new(72.0, 32.0));
                if ui.add(done).clicked() {
                    self.finish(true, app);
                }
            });
        });
    }

    fn close_requested(&mut self, app: &mut AppCtx) -> bool {
        self.finish(false, app);
        false
    }

    fn clear_color(&self) -> [f32; 4] {
        [0.17, 0.17, 0.18, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_goes_below_then_above_then_inside() {
        let work = PixelRect { x: 0, y: 0, w: 2560, h: 1400 };
        assert_eq!(panel_position(PixelRect { x: 500, y: 200, w: 600, h: 400 }, (300, 80), work, 12, 1.25).1, 200 + 400 + 35 + 12);
        assert_eq!(panel_position(PixelRect { x: 500, y: 1000, w: 600, h: 380 }, (300, 80), work, 12, 1.25).1, 1000 - 35 - 12 - 80);
        assert_eq!(panel_position(PixelRect { x: 0, y: 0, w: 2560, h: 1400 }, (300, 80), work, 12, 1.25).1, 1400 - 80 - 12);
    }

    #[test]
    fn panel_is_centred_on_the_area_and_clamped_to_the_work_area() {
        let work = PixelRect { x: 0, y: 0, w: 2560, h: 1400 };
        assert_eq!(panel_position(PixelRect { x: 500, y: 200, w: 600, h: 400 }, (300, 80), work, 12, 1.25).0, 650);
        assert_eq!(panel_position(PixelRect { x: 0, y: 200, w: 100, h: 400 }, (300, 80), work, 12, 1.25).0, 0);
        assert_eq!(panel_position(PixelRect { x: 2500, y: 200, w: 60, h: 400 }, (300, 80), work, 12, 1.25).0, 2260);
    }

    #[test]
    fn status_wording_matches_the_mac_panel() {
        let mut s = ScrollStatus { pixels: 12345, ..Default::default() };
        assert_eq!((s.title(), s.detail().as_str()), ("Scroll down slowly", "12,345 px captured"));
        s.lost_track = true;
        assert_eq!((s.title(), s.detail().as_str()), ("Lost track", "Scroll back a little, then go slower"));
        s.problem = Some("Capture failed: x".into());
        assert_eq!((s.title(), s.detail().as_str()), ("Can't capture", "Capture failed: x"));
        assert_eq!(with_thousands(0), "0");
        assert_eq!(with_thousands(999), "999");
        assert_eq!(with_thousands(1000), "1,000");
        assert_eq!(with_thousands(1234567), "1,234,567");
    }
}
