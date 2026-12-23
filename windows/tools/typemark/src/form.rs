//! The fill-in form: a small panel that asks for a snippet's blanks (`{ask:…}`) before it
//! expands. One text box or drop-down per blank, in the order they appear, and what the text
//! will read as. Enter (or Insert) fills them in, Esc (or Cancel) leaves the abbreviation as
//! it was typed. Clicking another window cancels too, without going back to it.
//! The Snippets window's Copy asks with the same form, and Enter copies.

use crate::events::TypeEvent;
use crate::host::{TypeCtx, Typemark, UiWindow};
use crate::render::{Field, fields, render};
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{accent_button, button, keycap};
use drawer_win::files::LocalTime;
use egui::{FontId, Key, RichText, Stroke, Ui};
use std::collections::HashMap;
use winit::event::WindowEvent;

/// Width in points; the height follows the fields.
pub const WIDTH: f32 = 440.0;
const LABEL_W: f32 = 110.0;
/// Lines of the preview shown at most.
const PREVIEW_LINES: usize = 6;

pub struct FillForm {
    abbreviation: String,
    template: String,
    fields: Vec<Field>,
    values: Vec<String>,
    /// Put the focus in the first field (on the first frame).
    focus_first: bool,
    /// The form has given its answer, so losing the focus is no longer a cancel.
    answered: bool,
    height: f32,
    dark: bool,
    /// What a pattern caught, for the preview.
    captured: HashMap<String, String>,
    /// The text is copied rather than put in.
    copy: bool,
}

impl FillForm {
    /// The form for `template`'s blanks; `captured` is what a pattern abbreviation caught.
    /// `copy`: it's for copying the text, not putting it in.
    pub fn new(abbreviation: &str, template: &str, captured: HashMap<String, String>, copy: bool) -> FillForm {
        let fields = fields(template);
        let values = fields.iter().map(|f| f.default.clone()).collect();
        FillForm { abbreviation: abbreviation.into(), template: template.into(), height: estimated_height(fields.len()), fields, values, focus_first: true, answered: false, dark: false, captured, copy }
    }

    /// The values entered, keyed as `render` wants them.
    fn values(&self) -> HashMap<String, String> {
        self.fields.iter().zip(&self.values).map(|(f, v)| (f.key(), v.clone())).collect()
    }

    fn answer(&mut self, events: &mut Vec<TypeEvent>, insert: bool) {
        if !self.answered {
            self.answered = true;
            events.push(TypeEvent::FormDone { values: insert.then(|| self.values()), refocus: true });
        }
    }
}

/// The height in points of a form with `n` blanks, before it has been drawn.
pub fn estimated_height(n: usize) -> f32 {
    150.0 + 40.0 * n as f32 + 18.0 * PREVIEW_LINES as f32
}

impl UiWindow<Typemark> for FillForm {
    fn ui(&mut self, ui: &mut Ui, app: &mut TypeCtx) {
        let p = palette(ui);
        self.dark = ui.visuals().dark_mode;
        let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        // A drop-down that's open takes Enter and Esc for itself.
        let menu_open = egui::Popup::is_any_open(ui.ctx());
        let frame = egui::Frame::new().fill(p.popup).stroke(Stroke::new(1.0, p.popup_border)).inner_margin(egui::Margin::same(18));
        let response = egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.horizontal(|ui| {
                ui.label(semibold("Fill in", 16.0).color(p.text));
                if !self.abbreviation.is_empty() {
                    ui.add_space(4.0);
                    keycap(ui, &self.abbreviation, 22.0);
                }
            });
            let mut first = None;
            for (i, field) in self.fields.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(egui::vec2(LABEL_W, 28.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_width(LABEL_W);
                        ui.add(egui::Label::new(RichText::new(&field.name).color(p.text)).truncate());
                    });
                    let value = &mut self.values[i];
                    let width = ui.available_width();
                    let response = if field.choices.is_empty() {
                        // The theme outlines a focused box in white, which a light field hides.
                        ui.visuals_mut().selection.stroke = Stroke::new(1.0, accent());
                        ui.add(egui::TextEdit::singleline(value).font(FontId::proportional(14.0)).desired_width(width).margin(egui::vec2(8.0, 5.0)))
                    } else {
                        egui::ComboBox::from_id_salt(("fill choice", i))
                            .selected_text(value.as_str())
                            .width(width)
                            .show_ui(ui, |ui| {
                                for choice in &field.choices {
                                    ui.selectable_value(value, choice.clone(), choice);
                                }
                            })
                            .response
                    };
                    first.get_or_insert(response);
                });
            }
            if std::mem::take(&mut self.focus_first)
                && let Some(first) = first
            {
                first.request_focus();
            }
            // An empty blank shows its name, so the preview says where it goes.
            let mut values: HashMap<String, String> = self.fields.iter().zip(&self.values).map(|(f, v)| (f.key(), if v.is_empty() { format!("‹{}›", f.name) } else { v.clone() })).collect();
            values.extend(self.captured.clone());
            let preview = render(&self.template, &LocalTime::now(), &app.shared.formats, &mut || Some("‹clipboard›".into()), &values).text;
            let mut lines: Vec<&str> = preview.lines().collect();
            let more = lines.len() > PREVIEW_LINES;
            lines.truncate(PREVIEW_LINES);
            let shown = lines.join("\n") + if more { "\n…" } else { "" };
            egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.card_border)).corner_radius(6).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(shown).size(13.0).color(p.text_secondary));
            });
            let mut insert = false;
            let mut cancel = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(if self.copy { "Enter to copy · Esc to cancel" } else { "Enter to insert · Esc to cancel" }).size(12.0).color(p.text_secondary));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    insert = accent_button(ui, None, if self.copy { "Copy" } else { "Insert" }).clicked();
                    cancel = button(ui, None, "Cancel").clicked();
                });
            });
            (insert, cancel, ui.min_rect().height() + 36.0)
        });
        let (insert, cancel, height) = response.inner;
        self.height = height;
        if insert || (enter && !menu_open) {
            self.answer(app.events, true);
        } else if cancel || (esc && !menu_open) {
            self.answer(app.events, false);
        }
    }

    fn raw_event(&mut self, event: &WindowEvent, app: &mut TypeCtx) -> bool {
        // Another window was clicked: cancel, and stay there.
        if let WindowEvent::Focused(false) = event
            && !self.answered
        {
            self.answered = true;
            app.events.push(TypeEvent::FormDone { values: None, refocus: false });
        }
        false
    }

    fn close_requested(&mut self, app: &mut TypeCtx) -> bool {
        self.answer(app.events, false);
        false
    }

    fn clear_color(&self) -> [f32; 4] {
        let c = palette_for(self.dark).popup;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }

    fn wanted_inner_size(&mut self) -> Option<(f32, f32)> {
        Some((WIDTH, self.height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_form_starts_with_the_defaults_and_answers_once() {
        let mut form = FillForm::new(";r", "{ask:Name=Sir} {ask:Status=sent|late} {ask:name}", HashMap::new(), false);
        assert_eq!(form.values, ["Sir", "sent"], "one box per name");
        form.values[0] = "Ana".into();
        let mut events = Vec::new();
        form.answer(&mut events, true);
        form.answer(&mut events, false);
        assert_eq!(events.len(), 1, "a second answer (Esc after Enter) is ignored");
        let TypeEvent::FormDone { values: Some(values), refocus: true } = &events[0] else { panic!("{events:?}") };
        assert_eq!(values.get("name").map(String::as_str), Some("Ana"));
        assert_eq!(values.get("status").map(String::as_str), Some("sent"));
    }
}
