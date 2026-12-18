//! The small panel shown during a scrolling capture: status, Cancel and Done.
//! Port of the Mac `ScrollPanel`.

use crate::PixelRect;
use crate::app::events::AppEvent;
use crate::app::host::{AppCtx, Cropmark, UiWindow};
use crate::ui::brand::accent;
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
    /// Full Page Capture: Cropmark scrolls, so the wording is about waiting, not scrolling.
    pub auto: bool,
}

impl ScrollStatus {
    pub fn title(&self) -> &'static str {
        if self.problem.is_some() {
            "Can't capture"
        } else if self.auto && self.pixels == 0 {
            "Going to the top"
        } else if self.auto {
            "Capturing the page"
        } else if self.lost_track {
            "Lost track"
        } else {
            "Scroll down slowly"
        }
    }

    pub fn detail(&self) -> String {
        if let Some(problem) = &self.problem {
            problem.clone()
        } else if self.auto && self.pixels == 0 {
            "Hands off the mouse for a moment".into()
        } else if self.auto {
            format!("{} px · hands off the mouse", with_thousands(self.pixels))
        } else if self.lost_track {
            "Scroll back a little, then go slower".into()
        } else {
            format!("{} px captured", with_thousands(self.pixels))
        }
    }

    pub fn failing(&self) -> bool {
        (self.lost_track && !self.auto) || self.problem.is_some()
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
    /// The last frame's theme, for the color behind the first frame.
    dark: bool,
}

impl ScrollPanel {
    pub fn new() -> ScrollPanel {
        Self::with_status(ScrollStatus::default())
    }

    pub fn with_status(status: ScrollStatus) -> ScrollPanel {
        ScrollPanel { status, sent: false, dark: crate::ui::theme::dark_mode() }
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
        let p = drawer_shell::style::palette(ui);
        self.dark = ui.visuals().dark_mode;
        // Windows 11 rounds the panel's corners and draws its edge (a Panel window).
        let frame = egui::Frame::new().fill(p.popup);
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(14.0);
                let failing = self.status.failing();
                let (tint, tile) = if failing {
                    (p.warning, Color32::from_rgba_unmultiplied(0xFF, 0x95, 0x00, 46))
                } else {
                    (accent(), drawer_shell::style::accent_soft(accent(), self.dark))
                };
                let glyph = if failing { '\u{E7BA}' } else { '\u{E74B}' };
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 8.0, tile);
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, glyph, drawer_shell::widgets::icon_font(18.0), tint);
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(Vec2::new(214.0, 40.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(1.0);
                    ui.label(drawer_shell::theme::semibold(self.status.title(), 14.0).color(p.text));
                    let detail = RichText::new(self.status.detail()).size(12.0).color(p.text_secondary);
                    ui.add(egui::Label::new(detail).truncate());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);
                    if drawer_shell::widgets::accent_button(ui, None, "  Done  ").clicked() {
                        self.finish(true, app);
                    }
                    if drawer_shell::widgets::button(ui, None, "Cancel").clicked() {
                        self.finish(false, app);
                    }
                });
            });
        });
    }
    fn close_requested(&mut self, app: &mut AppCtx) -> bool {
        self.finish(false, app);
        false
    }

    fn clear_color(&self) -> [f32; 4] {
        let c = drawer_shell::style::palette_for(self.dark).popup;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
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
        let auto = ScrollStatus { auto: true, lost_track: true, ..Default::default() };
        assert_eq!((auto.title(), auto.detail().as_str(), auto.failing()), ("Going to the top", "Hands off the mouse for a moment", false));
        let auto = ScrollStatus { pixels: 4200, ..auto };
        assert_eq!((auto.title(), auto.detail().as_str()), ("Capturing the page", "4,200 px · hands off the mouse"));
        assert_eq!(with_thousands(0), "0");
        assert_eq!(with_thousands(999), "999");
        assert_eq!(with_thousands(1000), "1,000");
        assert_eq!(with_thousands(1234567), "1,234,567");
    }
}
