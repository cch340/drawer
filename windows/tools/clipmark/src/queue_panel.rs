//! The panel shown while pasting in order: which collection, which row is on the clipboard,
//! and how to stop. It floats at the bottom of the screen without taking the focus, so the
//! app being pasted into keeps it.

use crate::events::ClipEvent;
use crate::host::{ClipCtx, Clipmark, UiWindow};
use drawer_shell::style::{accent_soft, palette, palette_for};
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{button, icon_font};
use egui::{Align, Layout, RichText, Vec2};

/// The panel's size in points.
pub const SIZE: (f32, f32) = (540.0, 64.0);

/// What the panel says about `row` of `total`.
pub fn status_line(row: usize, total: usize) -> String {
    format!("Row {row} of {total} is on the clipboard · Ctrl+V pastes it · Esc stops")
}

#[derive(Default)]
pub struct QueuePanel {
    dark: bool,
}

impl UiWindow<Clipmark> for QueuePanel {
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut ClipCtx<'_>) {
        let p = palette(ui);
        self.dark = ui.visuals().dark_mode;
        let Some(q) = app.shared.queue.clone() else { return };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.popup)).show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add_space(14.0);
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, 8.0, accent_soft(accent(), self.dark));
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, '\u{E8C8}', icon_font(18.0), accent());
                ui.add_space(6.0);
                ui.allocate_ui_with_layout(Vec2::new(390.0, 40.0), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(1.0);
                    ui.label(semibold(format!("Pasting in order · {}", q.collection), 14.0).color(p.text));
                    ui.add(egui::Label::new(RichText::new(status_line(q.row, q.total)).size(12.0).color(p.text_secondary)).truncate());
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(12.0);
                    if button(ui, None, "Stop").clicked() {
                        app.events.push(ClipEvent::StopQueue);
                    }
                });
            });
        });
    }

    fn close_requested(&mut self, app: &mut ClipCtx<'_>) -> bool {
        app.events.push(ClipEvent::StopQueue);
        false
    }

    fn clear_color(&self) -> [f32; 4] {
        let c = palette_for(self.dark).popup;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_status_says_what_ctrl_v_does() {
        assert_eq!(status_line(4, 100), "Row 4 of 100 is on the clipboard · Ctrl+V pastes it · Esc stops");
    }
}
