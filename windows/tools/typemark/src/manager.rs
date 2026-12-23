//! The Snippets window, in two panes like Clipmark's history. On the left: a search box, a
//! chip for each group, and the snippets. On the right: the chosen snippet (its abbreviation,
//! its text with the variables to insert, when it expands, its group and what it types now),
//! or a group's settings. A box at the bottom tries snippets out as they're typed.
//!
//! A snippet without an abbreviation is only kept here: Copy, on each row and by its text, puts
//! any snippet on the clipboard.
//!
//! Every change goes straight into the library; the app saves it a moment later.

use crate::events::TypeEvent;
use crate::host::{Shared, TypeCtx, Typemark, UiWindow};
use crate::library::Library;
use crate::render::render;
use crate::settings::Expand;
use drawer_shell::style::{Palette, accent_soft, palette};
use drawer_shell::theme::{accent, dark_mode, semibold};
use drawer_shell::widgets::{accent_button, button, chip, glyph, icon_font, note, switch};
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::time::{Duration, Instant};

/// Client size in points when it opens, and the smallest it can be made.
pub const SIZE: (f32, f32) = (920.0, 700.0);
pub const MIN_SIZE: (f32, f32) = (760.0, 500.0);
const LIST_W: f32 = 340.0;
const ROW_H: f32 = 48.0;
/// How long Copy says Copied.
const COPIED_FOR: Duration = Duration::from_millis(1500);
/// The group suggestions made into snippets go to.
const SUGGESTED: &str = "Suggested";

/// What the right pane shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pane {
    Snippet(u64),
    Group(u64),
    Nothing,
    /// Sentences typed again and again, to make snippets of.
    Suggestions,
}

pub struct SnippetsWindow {
    query: String,
    /// The group chip chosen; `None` is All.
    group: Option<u64>,
    pane: Pane,
    /// Put the focus in the abbreviation box (a new snippet).
    focus_abbreviation: bool,
    /// Where the text cursor was in the snippet's text, for Insert.
    text_cursor: Option<usize>,
    /// The "only in these apps" box being edited: its group and text.
    only_in: Option<(u64, String)>,
    confirm_delete_group: bool,
    try_text: String,
    /// Beeftext's snippets are on this PC, so it can import them.
    beeftext: bool,
    /// What the last import or export did.
    notice: Option<String>,
    /// The snippet just copied, and when.
    copied: Option<(u64, Instant)>,
}

impl Default for SnippetsWindow {
    fn default() -> Self {
        SnippetsWindow::new()
    }
}

impl SnippetsWindow {
    pub fn new() -> SnippetsWindow {
        SnippetsWindow {
            query: String::new(),
            group: None,
            pane: Pane::Nothing,
            focus_abbreviation: false,
            text_cursor: None,
            only_in: None,
            confirm_delete_group: false,
            try_text: String::new(),
            beeftext: crate::import::beeftext_file().is_some(),
            notice: None,
            copied: None,
        }
    }

    /// Chooses the snippet with this abbreviation (the harness).
    pub fn select_abbreviation(&mut self, library: &Library, abbreviation: &str) {
        if let Some((_, s)) = library.all().find(|(_, s)| s.abbreviation == abbreviation) {
            self.pane = Pane::Snippet(s.id);
        }
    }

    /// Shows the suggestions.
    pub fn show_suggestions(&mut self) {
        self.pane = Pane::Suggestions;
    }

    /// Says what the last import or export did, under the buttons.
    pub fn set_notice(&mut self, notice: String) {
        self.notice = Some(notice);
    }

    /// Says that snippet `id` was copied, for a moment.
    pub fn set_copied(&mut self, id: u64) {
        self.copied = Some((id, Instant::now()));
    }

    /// Whether `id` was copied just now. Comes back to it when that's over.
    fn just_copied(&self, ui: &Ui, id: u64) -> bool {
        let Some((_, at)) = self.copied.filter(|(copied, _)| *copied == id) else { return false };
        let left = COPIED_FOR.saturating_sub(at.elapsed());
        if !left.is_zero() {
            ui.ctx().request_repaint_after(left);
        }
        !left.is_zero()
    }

    /// The sentences typed again and again, each with Make a snippet and Dismiss.
    fn suggestions(&mut self, ui: &mut Ui, shared: &mut Shared, p: &Palette) {
        ui.label(semibold("Suggestions", 18.0).color(p.text));
        note(ui, "Sentences you've typed several times since Drawer started. They're kept in memory only, never written down, and forgotten when Drawer quits.");
        ui.add_space(6.0);
        let mut make = None;
        let mut dismiss = None;
        for (i, s) in shared.suggestions.iter().enumerate() {
            egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.card_border)).corner_radius(6).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&s.text).size(14.0).color(p.text));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Typed {} times", s.count)).size(12.0).color(p.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if button(ui, None, "Dismiss").clicked() {
                            dismiss = Some(i);
                        }
                        if button(ui, Some(glyph::ADD), "Make a snippet").clicked() {
                            make = Some(i);
                        }
                    });
                });
            });
            ui.add_space(4.0);
        }
        if let Some(i) = dismiss {
            let gone = shared.suggestions.remove(i);
            shared.dismissed.insert(gone.text);
        }
        if let Some(i) = make {
            let made = shared.suggestions.remove(i);
            let group = match shared.library.groups.iter().find(|g| g.name == SUGGESTED) {
                Some(g) => g.id,
                None => shared.library.add_group(SUGGESTED),
            };
            let id = shared.library.add_snippet(group);
            if let Some(s) = shared.library.snippet_mut(id) {
                s.text = made.text.replace('{', "{{").replace('}', "}}");
            }
            shared.dismissed.insert(made.text);
            self.edit_new(id);
        }
        if shared.suggestions.is_empty() {
            self.pane = Pane::Nothing;
        }
    }

    /// Shows snippet `id`, just made, with the focus in its abbreviation box.
    pub fn edit_new(&mut self, id: u64) {
        self.query.clear();
        self.group = None;
        self.pane = Pane::Snippet(id);
        self.focus_abbreviation = true;
    }

    /// The snippets listed: in the chosen group, matching the search, in order.
    fn listed(&self, library: &Library) -> Vec<u64> {
        let words: Vec<String> = self.query.split_whitespace().map(str::to_lowercase).collect();
        library
            .all()
            .filter(|(g, _)| self.group.is_none_or(|id| g.id == id))
            .filter(|(_, s)| {
                let hay = format!("{} {}", s.abbreviation, s.text).to_lowercase();
                words.iter().all(|w| hay.contains(w))
            })
            .map(|(_, s)| s.id)
            .collect()
    }

    fn new_snippet(&mut self, library: &mut Library) {
        let group = self.group.or_else(|| self.pane_group(library)).or_else(|| library.groups.first().map(|g| g.id)).unwrap_or(0);
        let id = library.add_snippet(group);
        self.query.clear();
        if self.group.is_some() {
            self.group = library.group_of(id);
        }
        self.pane = Pane::Snippet(id);
        self.focus_abbreviation = true;
    }

    /// The group of what's shown on the right.
    fn pane_group(&self, library: &Library) -> Option<u64> {
        match self.pane {
            Pane::Snippet(id) => library.group_of(id),
            Pane::Group(id) => Some(id),
            Pane::Nothing | Pane::Suggestions => None,
        }
    }

    fn new_group(&mut self, library: &mut Library) {
        let name = (1..).map(|n| if n == 1 { "New group".to_string() } else { format!("New group {n}") }).find(|n| library.groups.iter().all(|g| &g.name != n)).unwrap_or_default();
        let id = library.add_group(&name);
        self.group = Some(id);
        self.pane = Pane::Group(id);
        self.confirm_delete_group = false;
    }

    // ---- left pane ----

    fn left(&mut self, ui: &mut Ui, shared: &mut Shared, events: &mut Vec<TypeEvent>, p: &Palette) {
        self.search_box(ui, p);
        ui.add_space(10.0);
        self.group_chips(ui, &mut shared.library);
        if !shared.suggestions.is_empty() {
            ui.add_space(6.0);
            let label = format!("Suggestions · {}", shared.suggestions.len());
            if chip(ui, &label, self.pane == Pane::Suggestions).on_hover_text("Sentences you've typed again and again").clicked() {
                self.pane = Pane::Suggestions;
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if accent_button(ui, Some(glyph::ADD), "New snippet").clicked() {
                self.new_snippet(&mut shared.library);
            }
            if let Some(g) = self.group
                && button(ui, Some(glyph::EDIT), "Edit group").clicked()
            {
                self.pane = Pane::Group(g);
                self.confirm_delete_group = false;
            }
            ui.menu_button("More", |ui| {
                if self.beeftext && ui.button("Import from Beeftext").on_hover_text("Its snippets and groups, as they are now").clicked() {
                    events.push(TypeEvent::ImportBeeftext);
                    ui.close();
                }
                if ui.button("Import a file…").on_hover_text("A Beeftext .json, an Espanso .yml, or a .csv of abbreviation, text and group").clicked() {
                    events.push(TypeEvent::ChooseImport);
                    ui.close();
                }
                if ui.button("Export as CSV…").clicked() {
                    events.push(TypeEvent::ChooseExport);
                    ui.close();
                }
            });
        });
        if let Some(notice) = &self.notice {
            ui.add_space(4.0);
            ui.label(RichText::new(notice).size(12.0).color(p.text_secondary));
        }
        ui.add_space(8.0);
        let listed = self.listed(&shared.library);
        if listed.is_empty() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| {
                let text = if self.query.trim().is_empty() { "No snippets here yet" } else { "No snippets match" };
                ui.label(RichText::new(text).size(13.0).color(p.text_secondary));
            });
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for id in listed {
                self.row(ui, &shared.library, events, id, p);
            }
        });
    }

    fn search_box(&mut self, ui: &mut Ui, p: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let painter = ui.painter();
        painter.rect(rect, 8.0, p.field, Stroke::new(1.0, p.field_border), StrokeKind::Inside);
        painter.text(pos2(rect.left() + 20.0, rect.center().y), Align2::CENTER_CENTER, glyph::SEARCH.to_string(), icon_font(16.0), p.text_secondary);
        let field = Rect::from_min_max(pos2(rect.left() + 38.0, rect.top() + 8.0), pos2(rect.right() - 12.0, rect.bottom() - 8.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
            let edit = egui::TextEdit::singleline(&mut self.query)
                .hint_text("Search snippets")
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(15.0))
                .desired_width(f32::INFINITY);
            ui.add(edit);
        });
    }

    fn group_chips(&mut self, ui: &mut Ui, library: &mut Library) {
        let mut delete = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            if chip(ui, "All", self.group.is_none()).clicked() {
                self.group = None;
            }
            for g in &library.groups {
                let label = if g.enabled { format!("{} · {}", g.name, g.snippets.len()) } else { format!("{} · off", g.name) };
                let response = chip(ui, &label, self.group == Some(g.id));
                if response.clicked() {
                    self.group = Some(g.id);
                }
                if response.double_clicked() {
                    self.pane = Pane::Group(g.id);
                }
                response.context_menu(|ui| {
                    if ui.button("Edit group").clicked() {
                        self.group = Some(g.id);
                        self.pane = Pane::Group(g.id);
                        self.confirm_delete_group = false;
                        ui.close();
                    }
                    let n = g.snippets.len();
                    if ui.button(format!("Delete “{}” and its {n} snippet{}", g.name, if n == 1 { "" } else { "s" })).clicked() {
                        delete = Some(g.id);
                        ui.close();
                    }
                });
            }
            if chip(ui, "+ Group", false).on_hover_text("Add a group").clicked() {
                self.new_group(library);
            }
        });
        if let Some(id) = delete {
            self.delete_group(library, id);
        }
    }

    fn delete_group(&mut self, library: &mut Library, id: u64) {
        library.delete_group(id);
        if self.group == Some(id) {
            self.group = None;
        }
        if self.pane_group(library).is_none() {
            self.pane = Pane::Nothing;
        }
        self.confirm_delete_group = false;
    }

    /// One snippet: its abbreviation (if it has one) as a key, the first line of its text, its
    /// group in All, and Copy instead of the group while the mouse is over it.
    fn row(&mut self, ui: &mut Ui, library: &Library, events: &mut Vec<TypeEvent>, id: u64, p: &Palette) {
        let Some(snippet) = library.snippet(id) else { return };
        let group = library.group_of(id).and_then(|g| library.group(g));
        let off = group.is_some_and(|g| !g.enabled);
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
        let selected = self.pane == Pane::Snippet(id);
        let copied = self.just_copied(ui, id);
        // Not `response.hovered()`: over the Copy button, that's the button's.
        let over = ui.rect_contains_pointer(rect);
        let copy = ((over || copied) && !snippet.text.is_empty()).then(|| {
            let at = Rect::from_center_size(pos2(rect.right() - 24.0, rect.center().y), vec2(32.0, 32.0));
            (at, ui.interact(at, response.id.with("copy"), Sense::click()).on_hover_text(if copied { "Copied" } else { "Copy" }))
        });
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 6.0, accent_soft(accent(), dark_mode()));
        } else if over {
            painter.rect_filled(rect, 6.0, p.hover);
        }
        let text_color = if off { p.text_disabled } else { p.text };
        let keyed = !snippet.abbreviation.is_empty();
        let mut x = rect.left() + 10.0;
        if keyed {
            let key = painter.layout_no_wrap(snippet.abbreviation.clone(), FontId::monospace(13.0), text_color);
            let key_w = key.size().x.min(130.0);
            let key_rect = Rect::from_min_size(pos2(x, rect.center().y - 12.0), vec2(key_w + 16.0, 24.0));
            painter.rect(key_rect, 4.0, p.keycap, Stroke::new(1.0, p.keycap_border), StrokeKind::Inside);
            painter.with_clip_rect(key_rect.shrink(4.0)).galley(pos2(key_rect.left() + 8.0, key_rect.center().y - key.size().y / 2.0), key, text_color);
            x = key_rect.right() + 10.0;
        }
        let right = if self.group.is_none() { group.map(|g| g.name.as_str()).unwrap_or("") } else { "" };
        let right_w = match (&copy, right.is_empty()) {
            (_, false) => 90.0,
            (Some(_), true) => 34.0,
            (None, true) => 0.0,
        };
        if let Some((at, button)) = &copy {
            if button.hovered() {
                painter.rect_filled(*at, 4.0, p.control_hover);
            }
            let (mark, color) = if copied { (glyph::CHECK, accent()) } else { (glyph::COPY, p.text) };
            painter.text(at.center(), Align2::CENTER_CENTER, mark.to_string(), icon_font(15.0), color);
        } else if !right.is_empty() {
            let g = painter.layout_no_wrap(right.to_string(), FontId::proportional(11.0), p.text_secondary);
            let clip = Rect::from_min_max(pos2(rect.right() - right_w, rect.top()), pos2(rect.right() - 10.0, rect.bottom()));
            painter.with_clip_rect(clip).galley(pos2((rect.right() - 10.0 - g.size().x).max(clip.left()), rect.center().y - g.size().y / 2.0), g, p.text_secondary);
        }
        let first_line = snippet.text.lines().next().unwrap_or("").to_string();
        let preview = if first_line.is_empty() { "(empty)".to_string() } else { first_line };
        let problem = library.problem(id).is_some();
        // Without an abbreviation, the text is what it goes by.
        let galley = painter.layout_no_wrap(preview, FontId::proportional(13.0), if keyed && !off { p.text_secondary } else { text_color });
        let clip = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.right() - right_w - 10.0 - if problem { 22.0 } else { 0.0 }, rect.bottom()));
        painter.with_clip_rect(clip).galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, p.text_secondary);
        if problem {
            painter.text(pos2(clip.right() + 11.0, rect.center().y), Align2::CENTER_CENTER, glyph::WARNING.to_string(), icon_font(13.0), p.warning);
        }
        if copy.is_some_and(|(_, button)| button.clicked()) {
            events.push(TypeEvent::Copy(id));
        } else if response.clicked() {
            self.pane = Pane::Snippet(id);
            self.text_cursor = None;
        }
    }

    // ---- right pane ----

    fn right(&mut self, ui: &mut Ui, shared: &mut Shared, events: &mut Vec<TypeEvent>, p: &Palette) {
        // The try-it box keeps its place at the bottom.
        egui::Panel::bottom("try it").exact_size(78.0).show_separator_line(false).frame(egui::Frame::NONE).show(ui, |ui| self.try_box(ui, shared, p));
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 8.0);
                match self.pane {
                    Pane::Snippet(id) if shared.library.snippet(id).is_some() => self.snippet_editor(ui, shared, events, id, p),
                    Pane::Group(id) if shared.library.group(id).is_some() => self.group_editor(ui, &mut shared.library, id, p),
                    Pane::Suggestions if !shared.suggestions.is_empty() => self.suggestions(ui, shared, p),
                    _ => self.empty(ui, p),
                }
            });
        });
    }

    fn label(ui: &mut Ui, text: &str, p: &Palette) {
        ui.add_space(10.0);
        ui.label(semibold(text, 13.0).color(p.text));
        ui.add_space(2.0);
    }

    fn snippet_editor(&mut self, ui: &mut Ui, shared: &mut Shared, events: &mut Vec<TypeEvent>, id: u64, p: &Palette) {
        let copied = self.just_copied(ui, id);
        let problem = shared.library.problem(id);
        let groups: Vec<(u64, String)> = shared.library.groups.iter().map(|g| (g.id, g.name.clone())).collect();
        let current_group = shared.library.group_of(id).unwrap_or(0);
        let mut move_to = None;
        let mut delete = false;
        let preview = {
            let s = shared.library.snippet(id).expect("checked");
            let text = render(&shared.library.full_text(s), &drawer_win::files::LocalTime::now(), &shared.formats, &mut || Some("(the clipboard's text)".into()), &Default::default()).text;
            match crate::rich::only_image(&text) {
                Some(path) => format!("(the picture {})", path.display()),
                None if s.formatted => crate::rich::to_plain(&text),
                None => text,
            }
        };
        let Some(snippet) = shared.library.snippet_mut(id) else { return };
        let keyed = !snippet.abbreviation.is_empty();
        let title = if keyed { &snippet.abbreviation } else { snippet.text.lines().find(|l| !l.trim().is_empty()).unwrap_or("New snippet") };
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (mark, label) = if copied { (glyph::CHECK, "Copied") } else { (glyph::COPY, "Copy") };
                let copy = ui.add_enabled_ui(!snippet.text.is_empty(), |ui| button(ui, Some(mark), label).on_hover_text("Copy its text")).inner;
                if copy.clicked() {
                    events.push(TypeEvent::Copy(id));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(semibold(title, 22.0).color(p.text)).truncate());
                });
            });
        });
        Self::label(ui, "Abbreviation (optional)", p);
        let field = egui::TextEdit::singleline(&mut snippet.abbreviation).hint_text(";addr").font(FontId::monospace(15.0)).desired_width(260.0);
        let response = ui.add(field);
        if std::mem::take(&mut self.focus_abbreviation) {
            response.request_focus();
        }
        match problem {
            Some(problem) => {
                ui.label(RichText::new(problem.message()).size(12.0).color(p.warning));
            }
            None if !keyed => note(ui, "Without one, the snippet is only kept: copy it here, or put it in an app with Search snippets."),
            None if snippet.pattern => note(ui, r"A pattern for what's typed (a regular expression), like #(\d+) for #123. {match:1} types what its first ( ) caught. Case counts unless it starts with (?i)."),
            None => note(ui, "Lowercase letters match any case: ;Addr starts the text with a capital, ;ADDR types it in capitals."),
        }
        ui.horizontal(|ui| {
            switch(ui, &mut snippet.pattern, accent());
            ui.label(RichText::new("The abbreviation is a pattern").size(13.0).color(p.text));
        });
        Self::label(ui, if keyed { "Expands to" } else { "Text" }, p);
        let text_id = egui::Id::unique(("typemark snippet text", id));
        let output = egui::TextEdit::multiline(&mut snippet.text).id(text_id).desired_rows(5).desired_width(f32::INFINITY).font(FontId::proportional(14.0)).show(ui);
        if let Some(range) = output.cursor_range {
            self.text_cursor = Some(range.primary.index.0);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Insert").size(12.0).color(p.text_secondary));
            for (label, variable, tip) in [
                ("Date", "{date}", "Today, in Windows' short date format. {date:dd MMM yyyy} for one of your own."),
                ("Time", "{time}", "Now, in Windows' short time format. {time:HH:mm} for one of your own."),
                ("Clipboard", "{clipboard}", "The text on the clipboard"),
                ("Cursor", "{cursor}", "Where the text cursor is left afterwards"),
                ("Ask…", "{ask:Name}", "A blank you fill in each time it expands: a small form asks for it. {ask:Name=Sir} starts with a value, {ask:Status=Open|Closed} gives a choice. The same name again is the same blank."),
                ("If…", "{if:Name}…{else}…{end}", "Text used only when the blank Name isn't empty; the part after {else} otherwise (it can be left out). {if:Name=Sir} and {if:Name!=Sir} compare it."),
                ("Snippet…", "{snippet:;abbreviation}", "Another snippet's text, by its abbreviation. Its blanks are asked too."),
                ("Picture…", r"{image:C:\Pictures\logo.png}", "A picture from a file. Alone in a snippet it's pasted as a picture; in formatted text it goes in with the text."),
            ] {
                if button(ui, None, label).on_hover_text(tip).clicked() {
                    let at = self.text_cursor.unwrap_or(snippet.text.chars().count());
                    let byte = snippet.text.char_indices().nth(at).map_or(snippet.text.len(), |(i, _)| i);
                    snippet.text.insert_str(byte, variable);
                    let end = at + variable.chars().count();
                    self.text_cursor = Some(end);
                    let mut state = egui::TextEdit::load_state(ui.ctx(), text_id).unwrap_or_default();
                    // What's to be typed over (a name, an abbreviation, a path) is selected.
                    let range = match variable.find(':').filter(|_| variable != "{date}") {
                        Some(colon) => {
                            let from = at + variable[..=colon].chars().count();
                            let to = at + variable.find('}').map_or(variable.len(), |i| variable[..i].chars().count());
                            egui::text::CCursorRange::two(egui::text::CCursor::new(from), egui::text::CCursor::new(to))
                        }
                        None => egui::text::CCursorRange::one(egui::text::CCursor::new(end)),
                    };
                    state.cursor.set_char_range(Some(range));
                    state.store(ui.ctx(), text_id);
                    ui.memory_mut(|m| m.request_focus(text_id));
                }
            }
        });
        Self::label(ui, "Expands", p);
        let settings_expand = shared.settings.expand;
        let label = |e: Option<Expand>| match e {
            None => format!("As in Settings ({})", lowercase_first(settings_expand.title())),
            Some(e) => e.title().to_string(),
        };
        egui::ComboBox::from_id_salt(("expand", id)).selected_text(label(snippet.expand)).width(380.0).show_ui(ui, |ui| {
            for option in [None, Some(Expand::AfterSeparator), Some(Expand::Immediately)] {
                ui.selectable_value(&mut snippet.expand, option, label(option));
            }
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            switch(ui, &mut snippet.formatted, accent());
            ui.label(RichText::new("Formatted text (Markdown)").size(13.0).color(p.text));
        });
        if snippet.formatted {
            note(ui, "**bold**, *italic*, [a link](https://example.com), # headings and - lists. Pasted formatted where the app takes it (Word, Outlook, Gmail), as plain text elsewhere.");
        }
        Self::label(ui, "Group", p);
        let group_name = groups.iter().find(|(g, _)| *g == current_group).map_or("", |(_, n)| n.as_str());
        egui::ComboBox::from_id_salt(("group", id)).selected_text(group_name).width(260.0).show_ui(ui, |ui| {
            for (g, name) in &groups {
                if ui.selectable_label(*g == current_group, name).clicked() {
                    move_to = Some(*g);
                }
            }
        });
        Self::label(ui, if keyed { "Types now" } else { "Copies now" }, p);
        egui::Frame::new().fill(p.card).stroke(Stroke::new(1.0, p.card_border)).corner_radius(6).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = if preview.is_empty() { "(nothing)".to_string() } else { preview.clone() };
            ui.label(RichText::new(text).size(13.0).color(p.text));
        });
        ui.add_space(14.0);
        if button(ui, Some(glyph::DELETE), "Delete snippet").clicked() {
            delete = true;
        }
        if let Some(g) = move_to {
            shared.library.move_snippet(id, g);
            if self.group.is_some() {
                self.group = Some(g);
            }
        }
        if delete {
            shared.library.delete_snippet(id);
            self.pane = Pane::Nothing;
        }
    }

    fn group_editor(&mut self, ui: &mut Ui, library: &mut Library, id: u64, p: &Palette) {
        let mut delete = false;
        let Some(group) = library.group_mut(id) else { return };
        ui.label(semibold(if group.name.is_empty() { "Group" } else { &group.name }, 22.0).color(p.text));
        Self::label(ui, "Name", p);
        ui.add(egui::TextEdit::singleline(&mut group.name).desired_width(300.0));
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            switch(ui, &mut group.enabled, accent());
            ui.label(RichText::new("Snippets in this group expand").size(14.0).color(p.text));
        });
        Self::label(ui, "Only in these apps", p);
        let text = match &mut self.only_in {
            Some((g, text)) if *g == id => text,
            other => {
                *other = Some((id, group.only_in.join("\n")));
                &mut other.as_mut().expect("just set").1
            }
        };
        if ui.add(egui::TextEdit::multiline(text).hint_text("OUTLOOK.EXE").desired_rows(3).desired_width(300.0)).changed() {
            group.only_in = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
        }
        note(ui, "One app per line, by its file name. Leave it empty to expand everywhere.");
        ui.add_space(16.0);
        let n = group.snippets.len();
        if self.confirm_delete_group {
            ui.horizontal(|ui| {
                let danger = egui::Button::new(RichText::new(format!("Delete the group and its {n} snippet{}", if n == 1 { "" } else { "s" })).color(Color32::WHITE))
                    .fill(Color32::from_rgb(0xC4, 0x2B, 0x1C))
                    .min_size(vec2(0.0, 32.0));
                if ui.add(danger).clicked() {
                    delete = true;
                }
                if button(ui, None, "Cancel").clicked() {
                    self.confirm_delete_group = false;
                }
            });
        } else if button(ui, Some(glyph::DELETE), "Delete group…").clicked() {
            self.confirm_delete_group = true;
        }
        if delete {
            self.delete_group(library, id);
        }
    }

    fn empty(&mut self, ui: &mut Ui, p: &Palette) {
        ui.add_space(40.0);
        ui.label(semibold("Snippets", 22.0).color(p.text));
        ui.add_space(6.0);
        for line in [
            "Type an abbreviation in any app and Typemark replaces it with its text.",
            "Choose a snippet on the left, or make a new one. One without an abbreviation is kept here to copy.",
            "",
            "In the text, {date} and {time} type now, {clipboard} the copied text, and {cursor} leaves the text cursor there.",
        ] {
            ui.label(RichText::new(line).size(13.0).color(p.text_secondary));
        }
    }

    fn try_box(&mut self, ui: &mut Ui, shared: &Shared, p: &Palette) {
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(line, 0.0, p.divider);
        ui.add_space(8.0);
        let paused = shared.settings.paused;
        let hint = if paused { "Snippets are paused (tray menu › Pause Snippets)" } else { "Type an abbreviation here, then a space" };
        ui.label(RichText::new("Try it").size(12.0).color(p.text_secondary));
        ui.add(egui::TextEdit::singleline(&mut self.try_text).hint_text(hint).desired_width(f32::INFINITY).font(FontId::proportional(14.0)));
    }
}

fn lowercase_first(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map(|c| c.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

impl UiWindow<Typemark> for SnippetsWindow {
    fn ui(&mut self, ui: &mut Ui, app: &mut TypeCtx) {
        let p = palette(ui);
        if let Pane::Snippet(id) = self.pane
            && app.shared.library.snippet(id).is_none()
        {
            self.pane = Pane::Nothing;
        }
        egui::Panel::left("snippets list")
            .exact_size(LIST_W)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin { left: 16, right: 16, top: 16, bottom: 12 }))
            .show(ui, |ui| self.left(ui, app.shared, app.events, p));
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.popup).stroke(Stroke::new(1.0, p.card_border)).inner_margin(egui::Margin { left: 24, right: 20, top: 16, bottom: 12 }))
            .show(ui, |ui| self.right(ui, app.shared, app.events, p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_follows_the_group_and_the_search() {
        let mut lib = Library::starter();
        let work = lib.add_group("Work");
        let id = lib.add_snippet(work);
        lib.snippet_mut(id).unwrap().abbreviation = ";meet".into();
        lib.snippet_mut(id).unwrap().text = "Zoom link".into();
        let mut w = SnippetsWindow::new();
        assert_eq!(w.listed(&lib).len(), 6, "All");
        w.group = Some(work);
        assert_eq!(w.listed(&lib), [id]);
        w.group = None;
        w.query = "ZOOM".into();
        assert_eq!(w.listed(&lib), [id], "the text is searched too, any case");
        w.query = ";da".into();
        assert_eq!(w.listed(&lib).len(), 1);
    }

    #[test]
    fn copy_on_a_row_copies_it_and_a_click_beside_it_chooses_it() {
        let mut lib = Library::default();
        let id = lib.add_snippet(0);
        lib.snippet_mut(id).unwrap().text = "🔵 Claim form".into();
        let mut w = SnippetsWindow::new();
        let mut events = Vec::new();
        let ctx = egui::Context::default();
        drawer_shell::theme::install(&ctx);
        let click = |w: &mut SnippetsWindow, events: &mut Vec<TypeEvent>, from_right: f32| {
            let mut at = egui::Pos2::ZERO;
            let button = |pressed, pos| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            for step in 0..5 {
                let input = match step {
                    0 => vec![],
                    1 | 2 => vec![egui::Event::PointerMoved(at)],
                    3 => vec![button(true, at)],
                    _ => vec![button(false, at)],
                };
                let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(340.0, 200.0));
                let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events: input, ..Default::default() }, |ui| {
                    at = pos2(ui.max_rect().right() - from_right, ui.cursor().top() + ROW_H / 2.0);
                    w.row(ui, &lib, events, id, palette(ui));
                });
                output.textures_delta.clear();
            }
        };
        click(&mut w, &mut events, 24.0);
        assert!(matches!(events.as_slice(), [TypeEvent::Copy(copied)] if *copied == id), "{events:?}");
        assert_eq!(w.pane, Pane::Nothing, "Copy doesn't choose it");
        click(&mut w, &mut events, 200.0);
        assert_eq!((events.len(), w.pane), (1, Pane::Snippet(id)));
    }

    #[test]
    fn a_new_snippet_goes_into_the_group_shown_and_is_chosen() {
        let mut lib = Library::default();
        let mut w = SnippetsWindow::new();
        w.new_snippet(&mut lib);
        assert_eq!(lib.groups.len(), 1, "a group is made");
        let Pane::Snippet(first) = w.pane else { panic!("chosen") };
        assert!(w.focus_abbreviation);
        w.new_group(&mut lib);
        assert_eq!(w.pane, Pane::Group(w.group.unwrap()));
        w.new_snippet(&mut lib);
        let Pane::Snippet(second) = w.pane else { panic!("chosen") };
        assert_eq!(lib.group_of(second), w.group);
        assert_ne!(lib.group_of(first), lib.group_of(second));
        w.delete_group(&mut lib, w.group.unwrap());
        assert_eq!((w.group, w.pane), (None, Pane::Nothing));
    }
}
