//! The snippet search popup, for when an abbreviation is forgotten: a search box over every
//! snippet that's on, with what the chosen one types. Enter puts it into the app that was in
//! front (through the fill-in form when it has blanks); Esc, or clicking elsewhere, closes it.

use crate::events::TypeEvent;
use crate::host::{TypeCtx, Typemark, UiWindow};
use crate::library::Library;
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{keycap, selected_fill};
use egui::{FontId, Key, RichText, Sense, Stroke, Ui, vec2};
use winit::event::WindowEvent;

/// Client size in points.
pub const SIZE: (f32, f32) = (620.0, 440.0);
const ROW_H: f32 = 40.0;
/// The abbreviation column.
const KEY_W: f32 = 120.0;

#[derive(Default)]
pub struct SearchPopup {
    query: String,
    selected: usize,
    focus_box: bool,
    answered: bool,
    dark: bool,
    /// Scroll the selected row into view (after a key moved it).
    reveal: bool,
}

/// The snippets that can be picked for `query`, best first: those whose abbreviation starts
/// with it, then those whose abbreviation, text or group has it (any case). Snippets in
/// groups that are off, patterns, and empty ones aren't listed.
pub fn matches(library: &Library, query: &str) -> Vec<u64> {
    let q = query.trim().to_lowercase();
    let mut found: Vec<(u8, u64)> = library
        .all()
        .filter(|(g, s)| g.enabled && !s.pattern && !(s.abbreviation.is_empty() && s.text.trim().is_empty()))
        .filter_map(|(g, s)| {
            let a = s.abbreviation.to_lowercase();
            let rank = if q.is_empty() || a.starts_with(&q) {
                0
            } else if a.contains(&q) {
                1
            } else if s.text.to_lowercase().contains(&q) || g.name.to_lowercase().contains(&q) {
                2
            } else {
                return None;
            };
            Some((rank, s.id))
        })
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, id)| id).collect()
}

impl SearchPopup {
    pub fn new() -> SearchPopup {
        SearchPopup { focus_box: true, ..SearchPopup::default() }
    }

    fn answer(&mut self, events: &mut Vec<TypeEvent>, pick: Option<u64>, refocus: bool) {
        if !self.answered {
            self.answered = true;
            events.push(TypeEvent::Picked { id: pick, refocus });
        }
    }
}

impl UiWindow<Typemark> for SearchPopup {
    fn ui(&mut self, ui: &mut Ui, app: &mut TypeCtx) {
        let p = palette(ui);
        self.dark = ui.visuals().dark_mode;
        let found = matches(&app.shared.library, &self.query);
        let (up, down, enter, esc) = ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if down && self.selected + 1 < found.len() {
            self.selected += 1;
            self.reveal = true;
        }
        if up && self.selected > 0 {
            self.selected -= 1;
            self.reveal = true;
        }
        self.selected = self.selected.min(found.len().saturating_sub(1));
        let mut picked = None;
        let frame = egui::Frame::new().fill(p.popup).stroke(Stroke::new(1.0, p.popup_border)).inner_margin(egui::Margin::same(14));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            egui::Frame::new().fill(p.field).stroke(Stroke::new(1.0, p.control_border)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 7)).show(ui, |ui| {
                let before = self.query.clone();
                let response = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("Search snippets").frame(egui::Frame::NONE).font(FontId::proportional(16.0)).desired_width(f32::INFINITY));
                if std::mem::take(&mut self.focus_box) || !response.has_focus() {
                    response.request_focus();
                }
                if self.query != before {
                    self.selected = 0;
                }
            });
            let detail_h = 96.0;
            let list_h = (ui.available_height() - detail_h - 40.0).max(ROW_H * 2.0);
            egui::ScrollArea::vertical().max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if found.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| ui.label(RichText::new(if app.shared.library.all().next().is_none() { "No snippets yet" } else { "No snippet has that" }).color(p.text_secondary)));
                }
                for (i, id) in found.iter().enumerate() {
                    let Some(s) = app.shared.library.snippet(*id) else { continue };
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    if i == self.selected {
                        ui.painter().rect_filled(rect, 6.0, selected_fill(ui));
                        if std::mem::take(&mut self.reveal) {
                            ui.scroll_to_rect(rect, None);
                        }
                    } else if response.hovered() {
                        ui.painter().rect_filled(rect, 6.0, p.hover);
                    }
                    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
                    row.allocate_ui_with_layout(vec2(KEY_W, ROW_H), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(KEY_W);
                        if !s.abbreviation.is_empty() {
                            keycap(ui, &s.abbreviation, 22.0);
                        }
                    });
                    let first = s.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
                    row.add(egui::Label::new(RichText::new(first).color(p.text)).truncate());
                    if response.clicked() {
                        self.selected = i;
                    }
                    if response.double_clicked() {
                        picked = Some(*id);
                    }
                }
            });
            egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.card_border)).corner_radius(6).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_height(detail_h - 20.0);
                match found.get(self.selected).and_then(|id| app.shared.library.snippet(*id)) {
                    Some(s) => {
                        let text = app.shared.library.full_text(s);
                        let rendered = crate::render::render(&text, &drawer_win::files::LocalTime::now(), &app.shared.formats, &mut || Some("‹clipboard›".into()), &Default::default()).text;
                        let shown: String = rendered.lines().take(4).collect::<Vec<_>>().join("\n");
                        ui.label(RichText::new(shown).size(13.0).color(p.text_secondary));
                    }
                    None => {
                        ui.label(RichText::new("Type to search abbreviations and text").size(13.0).color(p.text_secondary));
                    }
                }
            });
            ui.horizontal(|ui| {
                ui.label(semibold("Enter", 12.0).color(accent()));
                ui.label(RichText::new("to put it in   ↑↓ to choose   Esc to close").size(12.0).color(p.text_secondary));
            });
        });
        if enter && let Some(id) = found.get(self.selected) {
            picked = Some(*id);
        }
        if let Some(id) = picked {
            self.answer(app.events, Some(id), true);
        } else if esc {
            self.answer(app.events, None, true);
        }
    }

    fn raw_event(&mut self, event: &WindowEvent, app: &mut TypeCtx) -> bool {
        if let WindowEvent::Focused(false) = event {
            self.answer(app.events, None, false);
        }
        false
    }

    fn close_requested(&mut self, app: &mut TypeCtx) -> bool {
        self.answer(app.events, None, true);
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
    fn abbreviations_that_start_with_it_come_first() {
        let mut lib = Library::starter();
        let off = lib.add_group("Off");
        let hidden = lib.add_snippet(off);
        lib.snippet_mut(hidden).unwrap().abbreviation = ";dateoff".into();
        lib.group_mut(off).unwrap().enabled = false;
        let abbreviations = |q: &str| matches(&lib, q).into_iter().map(|id| lib.snippet(id).unwrap().abbreviation.clone()).collect::<Vec<_>>();
        assert_eq!(abbreviations(";da"), [";date"], "groups that are off aren't listed");
        assert_eq!(abbreviations("ANKS")[0], ";thanks");
        assert_eq!(abbreviations("regards"), [";thanks", ";reply"], "the text is searched too");
        assert_eq!(abbreviations("").len(), 5);
        let kept = lib.add_snippet(lib.groups[0].id);
        assert!(!matches(&lib, "").contains(&kept), "nothing in it yet");
        lib.snippet_mut(kept).unwrap().text = "Claim form".into();
        assert_eq!(matches(&lib, "claim"), [kept], "found by its text when it has no abbreviation");
    }
}
