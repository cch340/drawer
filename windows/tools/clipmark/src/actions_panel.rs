//! The text actions panel: the actions on the left (those made for this text first), what the
//! chosen one makes of it on the right. Enter replaces the selection, Ctrl+Enter copies; Esc,
//! or clicking elsewhere, closes it.

use crate::actions::{Action, Entry, MAX_CHARS, Offset, Outcome, entries, normalized};
use crate::events::{Answer, ClipEvent};
use crate::host::{ClipCtx, Clipmark, UiWindow};
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{accent_button, button, glyph, selected_fill};
use egui::{Align, FontId, Key, Layout, RichText, Sense, Stroke, Ui, UiBuilder, vec2};
use winit::event::WindowEvent;

/// Client size in points.
pub const SIZE: (f32, f32) = (700.0, 522.0);
const ROW_H: f32 = 32.0;
const LIST_W: f32 = 210.0;
/// More of a result than this isn't drawn (all of it is pasted or copied).
const SHOWN_CHARS: usize = 6_000;
const SHOWN_LINES: usize = 200;

/// Where the text came from.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Source {
    /// Selected in the app in front, so a result can replace it.
    Selection,
    /// The clipboard, because there was no selection to read; results are only copied.
    Clipboard,
    /// There's no text to work on: why.
    Nothing(String),
}

pub struct ActionsPanel {
    source: Source,
    /// The start of the text, to show what it's about.
    about: String,
    entries: Vec<Entry>,
    query: String,
    selected: usize,
    focus_box: bool,
    answered: bool,
    dark: bool,
    /// Scroll the selected row into view (after a key moved it).
    reveal: bool,
}

/// Whether an outcome goes in place of the text (otherwise it's copied).
pub fn replaces(source: &Source, outcome: &Outcome) -> bool {
    *source == Source::Selection && !outcome.copy_only
}

/// The text to work on, with `\n` line ends, or why there's none.
pub fn checked(source: Source, text: &str) -> (Source, String) {
    let text = normalized(text);
    let source = match source {
        Source::Nothing(why) => Source::Nothing(why),
        Source::Selection if text.trim().is_empty() => Source::Nothing("There's no text in the selection.".into()),
        Source::Clipboard if text.trim().is_empty() => Source::Nothing(NO_TEXT.into()),
        _ if text.chars().nth(MAX_CHARS).is_some() => Source::Nothing(format!("That's more than {MAX_CHARS} characters, too long for text actions.")),
        source => source,
    };
    (source, text)
}

/// As much of `text` as is worth drawing.
fn shown(text: &str) -> String {
    let mut out = String::new();
    for (i, line) in text.split('\n').enumerate() {
        let left = SHOWN_CHARS.saturating_sub(out.len());
        if i == SHOWN_LINES || left == 0 {
            out.push_str("\n…");
            break;
        }
        if i > 0 {
            out.push('\n');
        }
        out.extend(line.chars().take(left));
        if line.chars().nth(left).is_some() {
            out.push('…');
            break;
        }
    }
    out
}

impl ActionsPanel {
    pub fn new(source: Source, text: &str, offset: Offset) -> ActionsPanel {
        let (source, text) = checked(source, text);
        let entries = if matches!(source, Source::Nothing(_)) { Vec::new() } else { entries(&text, offset) };
        let about = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim().chars().take(200).collect();
        ActionsPanel { source, about, entries, query: String::new(), selected: 0, focus_box: true, answered: false, dark: false, reveal: false }
    }

    pub(crate) fn set_query(&mut self, query: &str) {
        self.query = query.into();
    }

    fn answer(&mut self, events: &mut Vec<ClipEvent>, answer: Answer, refocus: bool) {
        if !self.answered {
            self.answered = true;
            events.push(ClipEvent::ActionDone { answer, refocus });
        }
    }

    fn found(&self) -> Vec<usize> {
        (0..self.entries.len()).filter(|i| self.entries[*i].action.matches(&self.query)).collect()
    }

    /// The list of actions; returns whether one was double-clicked.
    fn list(&mut self, ui: &mut Ui, found: &[usize]) -> bool {
        let p = palette(ui);
        let mut picked = false;
        egui::ScrollArea::vertical().id_salt("actions").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if found.is_empty() {
                ui.add_space(12.0);
                ui.label(RichText::new("No action has that").color(p.text_secondary));
            }
            for (row, i) in found.iter().enumerate() {
                let entry = &self.entries[*i];
                let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                if row == self.selected {
                    ui.painter().rect_filled(rect, 6.0, selected_fill(ui));
                    if std::mem::take(&mut self.reveal) {
                        ui.scroll_to_rect(rect, None);
                    }
                } else if response.hovered() {
                    ui.painter().rect_filled(rect, 6.0, p.hover);
                }
                let color = if entry.outcome.is_some() { p.text } else { p.text_disabled };
                let mut inside = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(10.0, 0.0))).layout(Layout::left_to_right(Align::Center)));
                inside.add(egui::Label::new(RichText::new(entry.action.title()).color(color)).truncate().selectable(false));
                if response.clicked() {
                    self.selected = row;
                }
                picked |= response.double_clicked();
            }
        });
        picked
    }

    /// What the chosen action makes of the text.
    fn result(&self, ui: &mut Ui, entry: Option<&Entry>) {
        let p = palette(ui);
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.card_border)).corner_radius(6).inner_margin(12).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            let secondary = |text: &str| RichText::new(text).size(13.0).color(p.text_secondary);
            let entry = match (&self.source, entry) {
                (Source::Nothing(why), _) => {
                    ui.label(secondary(why));
                    return;
                }
                (_, None) => return,
                (_, Some(entry)) => entry,
            };
            let Some(outcome) = &entry.outcome else {
                ui.label(secondary(entry.action.nothing()));
                return;
            };
            egui::ScrollArea::vertical().id_salt(entry.action.title()).auto_shrink([false, false]).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(shown(&outcome.text)).size(14.0).color(p.text)).wrap());
                if let Some(note) = &outcome.note {
                    ui.add_space(8.0);
                    ui.add(egui::Label::new(secondary(note)).wrap());
                }
            });
        });
    }
}

/// Neither a selection nor text on the clipboard.
const NO_TEXT: &str = "Select some text first, or copy some, then press the shortcut again.";

impl UiWindow<Clipmark> for ActionsPanel {
    fn ui(&mut self, ui: &mut Ui, app: &mut ClipCtx) {
        let p = palette(ui);
        self.dark = ui.visuals().dark_mode;
        let (up, down, enter, ctrl, esc) =
            ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.modifiers.ctrl, i.key_pressed(Key::Escape)));
        let mut picked = false;
        let mut copy = enter && ctrl;
        let frame = egui::Frame::new().fill(p.popup).stroke(Stroke::new(1.0, p.popup_border)).inner_margin(egui::Margin::same(14));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            egui::Frame::new().fill(p.field).stroke(Stroke::new(1.0, p.control_border)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 3)).show(ui, |ui| {
                let before = self.query.clone();
                let response = ui.add(egui::TextEdit::singleline(&mut self.query).hint_text("What to do with the text").frame(egui::Frame::NONE).font(FontId::proportional(16.0)).align(egui::Align2::LEFT_CENTER).desired_width(f32::INFINITY));
                if std::mem::take(&mut self.focus_box) || !response.has_focus() {
                    response.request_focus();
                }
                if self.query != before {
                    self.selected = 0;
                }
            });
            let found = self.found();
            if down && self.selected + 1 < found.len() {
                self.selected += 1;
                self.reveal = true;
            }
            if up && self.selected > 0 {
                self.selected -= 1;
                self.reveal = true;
            }
            self.selected = self.selected.min(found.len().saturating_sub(1));
            let from = match self.source {
                Source::Selection => "Selected:",
                Source::Clipboard => "No selection, so from the clipboard:",
                Source::Nothing(_) => "",
            };
            if !from.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(semibold(from, 12.0).color(p.text_secondary));
                    ui.add(egui::Label::new(RichText::new(&self.about).size(12.0).color(p.text_secondary)).truncate().selectable(false));
                });
            }
            let body = vec2(ui.available_width(), ui.available_height() - 42.0);
            ui.allocate_ui_with_layout(body, Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if !self.entries.is_empty() {
                    ui.allocate_ui_with_layout(vec2(LIST_W, body.y), Layout::top_down(Align::Min), |ui| {
                        ui.set_width(LIST_W);
                        picked |= self.list(ui, &found);
                    });
                }
                let entry = found.get(self.selected).map(|i| &self.entries[*i]);
                ui.vertical(|ui| self.result(ui, entry));
            });
            let entry = found.get(self.selected).map(|i| &self.entries[*i]);
            let outcome = entry.and_then(|e| e.outcome.as_ref());
            let searches = entry.is_some_and(|e| e.action == Action::Search);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(outcome) = outcome {
                    if searches {
                        picked |= accent_button(ui, Some(glyph::SEARCH), "Search").on_hover_text("Enter").clicked();
                    } else if replaces(&self.source, outcome) {
                        picked |= accent_button(ui, None, "Replace").on_hover_text("Enter").clicked();
                        copy |= button(ui, Some(glyph::COPY), "Copy").on_hover_text("Ctrl+Enter").clicked();
                    } else {
                        copy |= accent_button(ui, Some(glyph::COPY), "Copy").on_hover_text("Enter").clicked();
                    }
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let keys = match outcome {
                        Some(_) if searches => "to search   Esc to close",
                        Some(o) if replaces(&self.source, o) => "to replace it   Ctrl+Enter to copy   Esc to close",
                        Some(_) => "to copy the result   Esc to close",
                        None => "",
                    };
                    if keys.is_empty() {
                        ui.label(semibold("Esc", 12.0).color(accent()));
                        ui.label(RichText::new("to close").size(12.0).color(p.text_secondary));
                    } else {
                        ui.label(semibold("Enter", 12.0).color(accent()));
                        ui.label(RichText::new(keys).size(12.0).color(p.text_secondary));
                    }
                });
            });
        });
        if copy || picked || enter {
            let found = self.found();
            let chosen = found.get(self.selected).map(|i| &self.entries[*i]);
            if let Some((action, outcome)) = chosen.and_then(|e| Some((e.action, e.outcome.clone()?))) {
                let answer = match action {
                    Action::Search => Answer::Search(outcome.text),
                    _ if !copy && replaces(&self.source, &outcome) => Answer::Replace(outcome.text),
                    _ => Answer::Copy(outcome.text),
                };
                self.answer(app.events, answer, true);
            }
        } else if esc {
            self.answer(app.events, Answer::Nothing, true);
        }
    }

    fn raw_event(&mut self, event: &WindowEvent, app: &mut ClipCtx) -> bool {
        if let WindowEvent::Focused(false) = event {
            self.answer(app.events, Answer::Nothing, false);
        }
        false
    }

    fn close_requested(&mut self, app: &mut ClipCtx) -> bool {
        self.answer(app.events, Answer::Nothing, true);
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

    fn panel(source: Source, text: &str) -> ActionsPanel {
        ActionsPanel::new(source, text, &|_| 0)
    }

    #[test]
    fn only_a_selection_is_replaced() {
        let panel = panel(Source::Selection, "1\r\n2");
        let outcome = |a: Action| panel.entries.iter().find(|e| e.action == a).unwrap().outcome.clone().unwrap();
        assert!(replaces(&Source::Selection, &outcome(Action::JoinLines)));
        assert!(!replaces(&Source::Clipboard, &outcome(Action::JoinLines)), "the clipboard's text isn't in the app");
        assert!(!replaces(&Source::Selection, &outcome(Action::Sum)), "a total doesn't replace the numbers");
    }

    #[test]
    fn nothing_to_work_on_says_why() {
        assert!(matches!(panel(Source::Clipboard, " \r\n").source, Source::Nothing(_)));
        assert!(matches!(panel(Source::Selection, &"a".repeat(MAX_CHARS + 1)).source, Source::Nothing(_)));
        assert_eq!(panel(Source::Selection, &"a".repeat(MAX_CHARS)).source, Source::Selection);
        assert!(panel(Source::Nothing("why".into()), "text").entries.is_empty());
    }

    #[test]
    fn long_results_are_cut_for_drawing() {
        assert_eq!(shown("a\nb"), "a\nb");
        assert!(shown(&"x\n".repeat(1000)).lines().count() <= SHOWN_LINES + 1);
        let long = shown(&"é".repeat(50_000));
        assert!(long.chars().count() <= SHOWN_CHARS + 1 && long.ends_with('…'));
    }
}
