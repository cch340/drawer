//! Drawer's Windows 11 widgets, used by every tool: Settings-style cards and rows, a sidebar
//! item, switches and radio buttons, buttons, filter chips and keycaps. Colors come from
//! `style::palette` (light or dark) and the accent from `theme::accent`.

use crate::style::{accent_soft, palette};
use crate::theme::{accent, icon, semibold};
use egui::{Align, Align2, Color32, CornerRadius, FontId, Layout, Response, RichText, Sense, Stroke, StrokeKind, Ui, vec2};

/// A page's title (28 pt semibold).
pub fn page_title(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(semibold(text, 28.0).color(palette(ui).text));
    ui.add_space(8.0);
}

/// A group's heading above its cards (14 pt semibold).
pub fn section(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(semibold(text, 14.0).color(palette(ui).text));
    ui.add_space(2.0);
}

/// Older name for [`section`]-style small grey labels.
pub fn heading(ui: &mut Ui, text: &str) {
    section(ui, text);
}

/// A note under a card (12 pt, secondary).
pub fn note(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(palette(ui).text_secondary));
}

/// A rounded card: a group of rows, or one setting.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui);
    egui::Frame::new()
        .fill(p.card)
        .stroke(Stroke::new(1.0, p.card_border))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(16, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A line between rows in a card, edge to edge.
pub fn divider(ui: &mut Ui) {
    let color = palette(ui).divider;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect.expand2(vec2(16.0, 0.0)), 0.0, color);
}

/// One setting: an optional icon, a title and an optional description on the left, `control`
/// on the right. 48 points tall, 64 with a description.
pub fn setting_row<R>(ui: &mut Ui, glyph: Option<char>, title: &str, description: Option<&str>, control: impl FnOnce(&mut Ui) -> R) -> R {
    row(ui, glyph, title, description, 200.0, control)
}

/// A [`setting_row`] with nothing to click: the words take the whole width.
pub fn info_row(ui: &mut Ui, glyph: char, title: &str, description: &str) {
    row(ui, Some(glyph), title, Some(description), 0.0, |_| {});
}

/// `reserved`: the width kept for the control.
fn row<R>(ui: &mut Ui, glyph: Option<char>, title: &str, description: Option<&str>, reserved: f32, control: impl FnOnce(&mut Ui) -> R) -> R {
    let p = palette(ui);
    let height = if description.is_some() { 60.0 } else { 44.0 };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_height(height);
        if let Some(g) = glyph {
            ui.label(icon(g, 18.0).color(p.text));
            ui.add_space(8.0);
        }
        let text_width = (ui.available_width() - reserved).max(120.0);
        ui.allocate_ui_with_layout(vec2(text_width, height), Layout::top_down(Align::Min).with_main_justify(false), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(if description.is_some() { 10.0 } else { 12.0 });
            ui.label(RichText::new(title).size(14.0).color(p.text));
            if let Some(d) = description {
                ui.add(egui::Label::new(RichText::new(d).size(12.0).color(p.text_secondary)).wrap());
                // Under a second line.
                ui.add_space(10.0);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control).inner
    })
    .inner
}

/// A label on the left and a switch on the right. True when it was clicked.
pub fn switch_row(ui: &mut Ui, label: &str, on: &mut bool, accent: Color32) -> bool {
    setting_row(ui, None, label, None, |ui| switch(ui, on, accent))
}

/// A Windows 11 switch: the accent with a white knob when on, an outline when off. The knob
/// slides. True when it was clicked.
pub fn switch(ui: &mut Ui, on: &mut bool, accent: Color32) -> bool {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(40.0, 20.0), Sense::click());
    let clicked = response.clicked();
    if clicked {
        *on = !*on;
    }
    let t = ui.ctx().animate_bool_with_time(response.id, *on, 0.12);
    let painter = ui.painter();
    if *on {
        painter.rect_filled(rect, 10.0, accent);
    } else {
        let fill = if response.hovered() { p.control_hover } else { Color32::TRANSPARENT };
        painter.rect(rect.shrink(0.5), 10.0, fill, Stroke::new(1.0, p.text_secondary), StrokeKind::Inside);
    }
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    let knob = if *on { Color32::WHITE } else { p.text_secondary };
    let r = if response.hovered() { 7.0 } else { 6.0 };
    painter.circle_filled(egui::pos2(x, rect.center().y), r, knob);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    clicked
}

/// A radio button's circle at `center`.
pub fn radio_mark(ui: &Ui, center: egui::Pos2, selected: bool, accent: Color32) {
    let p = palette(ui);
    if selected {
        ui.painter().circle_filled(center, 9.0, accent);
        ui.painter().circle_filled(center, 4.0, Color32::WHITE);
    } else {
        ui.painter().circle_stroke(center, 8.5, Stroke::new(1.0, p.text_secondary));
    }
}

/// A radio button with its label; the whole row is clickable. True when clicked.
pub fn radio_row(ui: &mut Ui, label: &str, selected: bool, accent: Color32) -> bool {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    radio_mark(ui, egui::pos2(rect.left() + 10.0, rect.center().y), selected, accent);
    ui.painter().text(egui::pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(14.0), p.text);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.clicked()
}

/// A radio mark followed by `label`, as a small inline control (theme cards).
pub fn radio_label(ui: &mut Ui, label: &str, selected: bool, accent: Color32) -> Response {
    let p = palette(ui);
    let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(14.0), p.text);
    let (rect, response) = ui.allocate_exact_size(vec2(26.0 + galley.size().x, 24.0), Sense::click());
    radio_mark(ui, egui::pos2(rect.left() + 9.0, rect.center().y), selected, accent);
    ui.painter().galley(egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
    response
}

/// The one primary action in a place: white text on the accent.
pub fn accent_button(ui: &mut Ui, glyph: Option<char>, label: &str) -> Response {
    let a = accent();
    let text = RichText::new(label).size(14.0).color(Color32::WHITE);
    let button = match glyph {
        Some(g) => egui::Button::new((icon(g, 15.0).color(Color32::WHITE), text)),
        None => egui::Button::new(text),
    };
    ui.add(button.fill(a).stroke(Stroke::NONE).corner_radius(4).min_size(vec2(0.0, 32.0)))
}

/// A plain button (an outline on the card color), with an optional icon.
pub fn button(ui: &mut Ui, glyph: Option<char>, label: &str) -> Response {
    let p = palette(ui);
    let text = RichText::new(label).size(14.0).color(p.text);
    let button = match glyph {
        Some(g) => egui::Button::new((icon(g, 15.0).color(p.text), text)),
        None => egui::Button::new(text),
    };
    ui.add(button.corner_radius(4).min_size(vec2(0.0, 32.0)))
}

/// A square button with just an icon (Undo, Redo), quiet until hovered.
pub fn icon_button(ui: &mut Ui, glyph: char, tooltip: &str, enabled: bool) -> Response {
    let p = palette(ui);
    let color = if enabled { p.text } else { p.text_disabled };
    let button = egui::Button::new(icon(glyph, 16.0).color(color)).frame_when_inactive(false).corner_radius(4).min_size(vec2(36.0, 32.0));
    ui.add_enabled(enabled, button).on_hover_text(tooltip)
}

/// A filter chip: the accent when chosen, an outline otherwise. Returns its response.
pub fn chip(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let p = palette(ui);
    let a = accent();
    let galley = ui.painter().layout_no_wrap(label.to_string(), FontId::proportional(13.0), p.text);
    let size = vec2(galley.size().x + 24.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let (fill, stroke, text) = if selected {
        (a, Stroke::NONE, Color32::WHITE)
    } else {
        let fill = if response.hovered() { p.control_hover } else { p.control };
        (fill, Stroke::new(1.0, p.control_border), p.text)
    };
    ui.painter().rect(rect, CornerRadius::same(14), fill, stroke, StrokeKind::Inside);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, FontId::proportional(13.0), text);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// One keycap ("Ctrl"), `size` points high.
pub fn keycap(ui: &mut Ui, text: &str, height: f32) -> Response {
    let p = palette(ui);
    let font = FontId::proportional(if height < 22.0 { 11.0 } else { 12.0 });
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, p.text);
    let width = (galley.size().x + if height < 22.0 { 10.0 } else { 16.0 }).max(height + 4.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().rect(rect, 4.0, p.keycap, Stroke::new(1.0, p.keycap_border), StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, p.text);
    response
}

/// A shortcut as keycaps: "Ctrl+Shift+2" → Ctrl, Shift, 2.
pub fn keycaps(ui: &mut Ui, shortcut: &str, height: f32) {
    ui.spacing_mut().item_spacing.x = 4.0;
    for part in shortcut_parts(shortcut) {
        keycap(ui, &part, height);
    }
}

/// The keys of a shortcut's display text, for keycaps. A "+" key itself stays one key.
pub fn shortcut_parts(shortcut: &str) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    for piece in shortcut.split('+') {
        if piece.is_empty() {
            // "Ctrl++" splits into "Ctrl", "", "": the key was "+".
            if parts.last().is_none_or(|l| l != "+") {
                parts.push("+".into());
            }
        } else {
            parts.push(piece.to_string());
        }
    }
    parts
}

/// A sidebar item: an icon and a label; the chosen one is shaded with a short accent bar on
/// its left. Returns its response.
pub fn nav_item(ui: &mut Ui, glyph: char, label: &str, selected: bool) -> Response {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    let fill = if selected {
        p.selected
    } else if response.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    if selected {
        let bar = egui::Rect::from_center_size(egui::pos2(rect.left() + 1.5, rect.center().y), vec2(3.0, 16.0));
        ui.painter().rect_filled(bar, 1.5, accent());
    }
    ui.painter().text(egui::pos2(rect.left() + 20.0, rect.center().y), Align2::CENTER_CENTER, glyph.to_string(), icon_font(16.0), p.text);
    let family = if selected { egui::FontFamily::Name(crate::theme::SEMIBOLD_FAMILY.into()) } else { egui::FontFamily::Proportional };
    let font = FontId::new(14.0, family);
    ui.painter().text(egui::pos2(rect.left() + 40.0, rect.center().y), Align2::LEFT_CENTER, label, font, p.text);
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

/// A shortcut's keys as keycaps, clickable to record new ones: `None` reads "None"; while
/// `recording`, a dashed accent box says to press keys; `warn` outlines the keys in the warning
/// color. Returns the response of the whole thing.
pub fn shortcut_keys(ui: &mut Ui, display: Option<&str>, recording: bool, warn: bool) -> Response {
    let p = palette(ui);
    let a = accent();
    let font = FontId::proportional(12.0);
    let parts = if recording { Vec::new() } else { display.map(shortcut_parts).unwrap_or_default() };
    let label = if recording {
        "Press new keys…".to_string()
    } else if parts.is_empty() {
        "None".to_string()
    } else {
        String::new()
    };
    let galleys: Vec<_> = parts.iter().map(|k| ui.painter().layout_no_wrap(k.clone(), font.clone(), p.text)).collect();
    let caps_width: f32 = galleys.iter().map(|g| (g.size().x + 16.0).max(28.0)).sum::<f32>() + 4.0 * galleys.len().saturating_sub(1) as f32;
    let label_galley = ui.painter().layout_no_wrap(label.clone(), FontId::proportional(13.0), if recording { p.text } else { p.text_secondary });
    let width = if label.is_empty() { caps_width + 12.0 } else { label_galley.size().x + 24.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(width.max(72.0), 32.0), Sense::click());
    let painter = ui.painter();
    if recording {
        painter.rect_filled(rect, 4.0, accent_soft(a, ui.visuals().dark_mode));
        let dash = egui::Shape::dashed_line(&[rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom(), rect.left_top()], Stroke::new(1.0, a), 4.0, 3.0);
        painter.extend(dash);
    } else if response.hovered() {
        painter.rect_filled(rect, 4.0, p.hover);
    }
    if warn {
        painter.rect_stroke(rect, 4.0, Stroke::new(1.0, p.warning), StrokeKind::Inside);
    }
    if label.is_empty() {
        let mut x = rect.right() - 6.0 - caps_width;
        for g in galleys {
            let w = (g.size().x + 16.0).max(28.0);
            let cap = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - 12.0), vec2(w, 24.0));
            painter.rect(cap, 4.0, p.keycap, Stroke::new(1.0, p.keycap_border), StrokeKind::Inside);
            painter.galley(cap.center() - g.size() / 2.0, g, p.text);
            x += w + 4.0;
        }
    } else {
        painter.galley(rect.center() - label_galley.size() / 2.0, label_galley, p.text);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.on_hover_text("Click, then press the new keys")
}

/// The Segoe Fluent Icons font at `size`.
pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name(crate::theme::ICON_FAMILY.into()))
}

/// A soft accent fill for selected rows.
pub fn selected_fill(ui: &Ui) -> Color32 {
    accent_soft(accent(), ui.visuals().dark_mode)
}

/// Segoe Fluent Icons code points the tools share.
pub mod glyph {
    pub const SETTINGS: char = '\u{E713}';
    pub const COLOR: char = '\u{E790}';
    pub const CROP: char = '\u{E7A8}';
    pub const CLIPBOARD: char = '\u{E77F}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const INFO: char = '\u{E946}';
    pub const POWER: char = '\u{E7E8}';
    pub const VIEW: char = '\u{E7B3}';
    pub const HIDE: char = '\u{ED1A}';
    pub const HISTORY: char = '\u{E81C}';
    pub const DELETE: char = '\u{E74D}';
    pub const BLOCKED: char = '\u{F140}';
    pub const SOUND: char = '\u{E767}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const EDIT: char = '\u{E70F}';
    pub const COPY: char = '\u{E8C8}';
    pub const SEARCH: char = '\u{E721}';
    pub const PIN: char = '\u{E718}';
    pub const WARNING: char = '\u{E7BA}';
    pub const CHECK: char = '\u{E73E}';
    pub const ADD: char = '\u{E710}';
    pub const FONT: char = '\u{E8D2}';
    pub const SHIELD: char = '\u{EA18}';
    pub const VIDEO: char = '\u{E714}';
    pub const MICROPHONE: char = '\u{E720}';
    pub const POINTER: char = '\u{E8B0}';
    pub const TIMER: char = '\u{E916}';
    pub const CAMERA: char = '\u{E960}';
    pub const SYNC: char = '\u{E895}';
    pub const CLOUD: char = '\u{E753}';
    pub const HOME: char = '\u{E80F}';
    pub const SLIDERS: char = '\u{E9E9}';
    pub const LAPTOP: char = '\u{E7F8}';
    pub const BACK: char = '\u{E72B}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const FULL_SCREEN: char = '\u{E740}';
    pub const SHRINK: char = '\u{E73F}';
    pub const TEXT_SCAN: char = '\u{E8C1}';
    pub const SCROLL: char = '\u{EC8F}';
    pub const PAGE: char = '\u{E7C3}';
    pub const REPEAT: char = '\u{E8EE}';
    /// A text cursor in a field.
    pub const RENAME: char = '\u{E8AC}';
    pub const MONITOR: char = '\u{E7F4}';
    pub const STOP: char = '\u{E71A}';
    pub const PAUSE: char = '\u{E769}';
    pub const PLAY: char = '\u{E768}';
    pub const APP: char = '\u{ECAA}';
    pub const CALCULATOR: char = '\u{E8EF}';
    pub const GLOBE: char = '\u{E774}';
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_split_into_keys() {
        assert_eq!(shortcut_parts("Ctrl+Shift+2"), ["Ctrl", "Shift", "2"]);
        assert_eq!(shortcut_parts("Win+V"), ["Win", "V"]);
        assert_eq!(shortcut_parts("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(shortcut_parts("Print Screen"), ["Print Screen"]);
    }
}
