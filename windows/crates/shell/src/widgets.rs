//! Pieces of Settings-style windows: grouped cards on a plain background, small grey
//! headings and notes, and switches and radio buttons in a tool's accent color.

use egui::{Align, Color32, Layout, RichText, Sense, Stroke, Ui, vec2};

pub fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).weak());
}

pub fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).weak());
}

/// A rounded group of rows.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let visuals = ui.visuals().clone();
    egui::Frame::new()
        .fill(visuals.faint_bg_color)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A label on the left and a switch on the right, `accent` when on. True when it was clicked.
pub fn switch_row(ui: &mut Ui, label: &str, on: &mut bool, accent: Color32) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.label(label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            clicked = switch(ui, on, accent);
        });
    });
    clicked
}

/// Just the switch. True when it was clicked.
pub fn switch(ui: &mut Ui, on: &mut bool, accent: Color32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::click());
    let clicked = response.clicked();
    if clicked {
        *on = !*on;
    }
    let off_fill = ui.visuals().widgets.inactive.bg_fill;
    let fill = if *on { accent } else { off_fill };
    ui.painter().rect_filled(rect, 10.0, fill);
    let x = if *on { rect.right() - 10.0 } else { rect.left() + 10.0 };
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 7.5, Color32::WHITE);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    clicked
}

/// A radio button with its label, `accent` when selected; the whole row is clickable. True
/// when clicked.
pub fn radio_row(ui: &mut Ui, label: &str, selected: bool, accent: Color32) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let center = egui::pos2(rect.left() + 10.0, rect.center().y);
    let outline = if selected { accent } else { ui.visuals().widgets.inactive.fg_stroke.color.gamma_multiply(0.6) };
    ui.painter().circle_stroke(center, 8.0, Stroke::new(1.5, outline));
    if selected {
        ui.painter().circle_filled(center, 4.5, accent);
    }
    let color = ui.visuals().text_color();
    ui.painter().text(
        egui::pos2(rect.left() + 28.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::TextStyle::Body.resolve(ui.style()),
        color,
    );
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}
