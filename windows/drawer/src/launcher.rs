//! Opening Drawer: one panel to reach every feature, over whatever app is in front.
//!
//! - Just opened, it lists the features used last, so Enter repeats the last one.
//! - Typing searches every feature and every page of Settings, with one row at most for
//!   Settings (`found`).
//! - The row of tools at the bottom never moves. Clicking one shows its features as tiles in
//!   place of the list.
//!
//! The panel only says what was chosen (`ShellEvent::LauncherDone`). `app` closes it, gives the
//! focus back to the app it opened over, and starts the feature.

use crate::events::ShellEvent;
use crate::host::{DrawerCtx, DrawerUi, Tools, UiWindow};
use crate::settings_window::Page;
use cropmark::app::commands::Command;
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{SEMIBOLD_FAMILY, accent};
use drawer_shell::widgets::{glyph, icon_font, selected_fill};
use egui::{Align2, FontFamily, FontId, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use screenmark::app::RecKey;
use winit::event::{ElementState, WindowEvent};

const HEAD_H: f32 = 56.0;
/// A heading and six rows, or two rows of tiles.
const BODY_H: f32 = 304.0;
const FOOT_H: f32 = 65.0;
/// Client size in points. It never changes, so the tools stay under the pointer.
pub const SIZE: (f32, f32) = (640.0, HEAD_H + BODY_H + FOOT_H);
const ROW_H: f32 = 44.0;
const TILE_H: f32 = 132.0;
const COLUMNS: usize = 4;
/// How many features the list starts with, and how many are remembered.
pub const RECENT: usize = 6;

/// The tools, in the order of the row at the bottom.
const TOOLS: [Page; 4] = [Page::Cropmark, Page::Clipmark, Page::Typemark, Page::Screenmark];

/// Something the panel can start.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feature {
    Capture(Command),
    History,
    TextActions,
    FindSnippet,
    EditSnippets,
    RecordArea,
    RecordScreen,
    StopRecording,
    PauseRecording,
    EditRecording,
    RecordingsFolder,
    Settings(Page),
}

impl Feature {
    /// Its name in Drawer's settings (`recent`). Never changes.
    pub fn key(self) -> String {
        match self {
            Feature::Capture(c) => format!("capture-{}", c.key()),
            Feature::History => "history".into(),
            Feature::TextActions => "text-actions".into(),
            Feature::FindSnippet => "find-snippet".into(),
            Feature::EditSnippets => "edit-snippets".into(),
            Feature::RecordArea => "record-area".into(),
            Feature::RecordScreen => "record-screen".into(),
            Feature::StopRecording => "stop-recording".into(),
            Feature::PauseRecording => "pause-recording".into(),
            Feature::EditRecording => "edit-recording".into(),
            Feature::RecordingsFolder => "recordings-folder".into(),
            Feature::Settings(page) => format!("settings-{}", page.title().to_lowercase()),
        }
    }

    /// It works on, or over, the app that was in front, so that app gets the focus back first.
    /// The others open a window of their own.
    pub fn over_app(self) -> bool {
        !matches!(self, Feature::Settings(_) | Feature::EditSnippets | Feature::EditRecording | Feature::RecordingsFolder)
    }

    /// It takes a picture of the screen, which the panel must be gone from.
    pub fn sees_screen(self) -> bool {
        matches!(self, Feature::Capture(_) | Feature::RecordArea | Feature::RecordScreen)
    }

    /// Stopping and pausing are offered while they're of use, and aren't worth remembering.
    fn remembered(self) -> bool {
        !matches!(self, Feature::StopRecording | Feature::PauseRecording)
    }
}

/// Puts `feature` first among the features used last.
pub fn remember(recent: &mut Vec<String>, feature: Feature) {
    if feature.remembered() {
        let key = feature.key();
        recent.retain(|k| *k != key);
        recent.insert(0, key);
        recent.truncate(RECENT);
    }
}

/// A feature as the panel shows it.
#[derive(Clone, Debug)]
pub struct Entry {
    pub feature: Feature,
    /// The tool it's a tile of.
    pub tool: Option<Page>,
    /// In the list.
    pub name: String,
    /// On a tile, under its tool.
    pub short: &'static str,
    /// Other words that find it.
    words: &'static str,
    pub keys: Option<String>,
    glyph: char,
}

/// Everything that can be started now: the features of the tools that are on, each tool's
/// tiles in order, then Drawer's own pages of Settings.
pub fn entries(tools: &Tools, recording: Option<bool>) -> Vec<Entry> {
    let mut list = Vec::new();
    let mut add = |feature, tool, name: &str, short, words, keys: Option<drawer_win::shortcut::Shortcut>, glyph| {
        list.push(Entry { feature, tool, name: name.into(), short, words, keys: keys.map(|s| s.display()), glyph });
    };
    if tools.settings.cropmark {
        for c in Command::ALL {
            let (short, words, glyph) = match c {
                Command::Area => ("Area", "screenshot snip window region", glyph::CROP),
                Command::FullScreen => ("Full screen", "screenshot monitor display", glyph::FULL_SCREEN),
                Command::Text => ("Copy text", "ocr qr barcode read screenshot", glyph::TEXT_SCAN),
                Command::Scrolling => ("Scrolling", "screenshot long scroll", glyph::SCROLL),
                Command::FullPage => ("Full page", "screenshot web browser long scroll", glyph::PAGE),
                Command::LastArea => ("Last area", "screenshot again repeat same", glyph::REPEAT),
            };
            let name = match c {
                Command::Area => "Capture area",
                Command::FullScreen => "Capture full screen",
                Command::Text => "Copy text from screen",
                Command::Scrolling => "Scrolling capture",
                Command::FullPage => "Capture full page",
                Command::LastArea => "Capture last area again",
            };
            let keys = tools.cropmark.settings().shortcut(c).filter(|_| !tools.cropmark.unavailable().contains(&c));
            add(Feature::Capture(c), Some(Page::Cropmark), name, short, words, keys, glyph);
        }
    }
    if tools.settings.clipmark {
        use clipmark::app::ClipKey;
        let clip = &tools.clipmark;
        let keys = clip.settings().shortcut.filter(|_| !clip.is_taken(ClipKey::History));
        add(Feature::History, Some(Page::Clipmark), "Clipboard history", "History", "paste copied clips", keys, glyph::HISTORY);
        if clip.settings().text_actions {
            let keys = clip.settings().actions_shortcut.filter(|_| !clip.is_taken(ClipKey::Actions));
            let words = "selection uppercase lowercase title case join lines trim spaces duplicates json timestamp links sum total search find clips";
            add(Feature::TextActions, Some(Page::Clipmark), "Text actions", "Text actions", words, keys, glyph::RENAME);
        }
    }
    if tools.settings.typemark {
        let typ = &tools.typemark;
        let keys = typ.settings().search_shortcut.filter(|_| !typ.is_taken(typemark::app::TypeKey::Search));
        add(Feature::FindSnippet, Some(Page::Typemark), "Find a snippet", "Find", "search snippets text replacement abbreviation", keys, glyph::SEARCH);
        add(Feature::EditSnippets, Some(Page::Typemark), "Edit snippets", "Edit", "add new snippet text replacement abbreviation", None, glyph::EDIT);
    }
    if tools.settings.screenmark {
        let rec = &tools.screenmark;
        let keys = |key| {
            let s = rec.settings();
            let shortcut = match key {
                RecKey::Area => s.area_shortcut,
                RecKey::Screen => s.screen_shortcut,
                RecKey::Pause => s.pause_shortcut,
            };
            shortcut.filter(|_| !rec.is_taken(key))
        };
        let page = Some(Page::Screenmark);
        if let Some(paused) = recording {
            add(Feature::StopRecording, page, "Stop recording", "Stop", "video finish save end", keys(RecKey::Area), glyph::STOP);
            let (name, short, glyph) = if paused { ("Resume recording", "Resume", glyph::PLAY) } else { ("Pause recording", "Pause", glyph::PAUSE) };
            add(Feature::PauseRecording, page, name, short, "video hold continue", keys(RecKey::Pause), glyph);
        } else {
            add(Feature::RecordArea, page, "Record area", "Area", "screen recording video gif window", keys(RecKey::Area), glyph::VIDEO);
            add(Feature::RecordScreen, page, "Record full screen", "Full screen", "screen recording video gif monitor", keys(RecKey::Screen), glyph::MONITOR);
        }
        add(Feature::EditRecording, page, "Edit a recording", "Edit", "video trim zoom gif open", None, glyph::EDIT);
        add(Feature::RecordingsFolder, page, "Open recordings folder", "Recordings", "video files saved", None, glyph::FOLDER);
    }
    for page in TOOLS {
        if page.shown(&tools.settings) {
            add(Feature::Settings(page), Some(page), &format!("{} settings", page.title()), "Settings", "options preferences", None, glyph::SETTINGS);
        }
    }
    let own = [
        (Page::General, "Drawer settings", "options preferences general sign in login startup tools administrator export import backup"),
        (Page::Appearance, "Appearance settings", "options preferences theme dark light mode accent color colour"),
        (Page::Shortcuts, "Shortcut settings", "options preferences shortcuts keys keyboard hotkeys"),
        (Page::About, "About and updates", "settings version new"),
    ];
    for (page, name, words) in own {
        add(Feature::Settings(page), None, name, page.title(), words, None, page.glyph());
    }
    list
}

/// The list before anything is typed: stopping a recording that's running, then the features
/// used last, filled up with the ones most people start with.
fn starting(all: &[Entry], recent: &[String]) -> Vec<Entry> {
    const FIRST: [&str; RECENT] = ["capture-area", "history", "record-area", "capture-text", "text-actions", "find-snippet"];
    let mut list: Vec<Entry> = all.iter().filter(|e| !e.feature.remembered()).cloned().collect();
    let by_key = recent.iter().map(String::as_str).chain(FIRST).filter_map(|key| all.iter().find(|e| e.feature.key() == key));
    for entry in by_key.chain(all) {
        if list.len() >= RECENT {
            break;
        }
        if !list.iter().any(|e| e.feature == entry.feature) {
            list.push(entry.clone());
        }
    }
    list
}

/// The features every typed word is about, best first: words of the name, then of the tool and
/// the other words, then a part of a word.
///
/// Settings gets one row: the page the words are about, or Drawer settings when they're about
/// several ("settings" is about all of them).
fn found(all: &[Entry], typed: &str) -> Vec<Entry> {
    let typed = typed.to_lowercase();
    let typed: Vec<&str> = typed.split_whitespace().collect();
    let score = |e: &Entry| -> Option<usize> {
        let name = e.name.to_lowercase();
        let more = format!("{} {}", e.tool.map_or("", Page::title), e.words).to_lowercase();
        let mut total = 0;
        for word in &typed {
            total += if name.split(' ').any(|w| w.starts_with(word)) {
                0
            } else if more.split(' ').any(|w| w.starts_with(word)) {
                1
            } else if word.chars().count() >= 3 && (name.contains(word) || more.contains(word)) {
                4
            } else {
                return None;
            };
        }
        Some(total)
    };
    let mut hits: Vec<(usize, &Entry)> = all.iter().filter_map(|e| Some((score(e)?, e))).collect();
    // Stable: equally good ones stay in the tools' order.
    hits.sort_by_key(|(score, _)| *score);
    let is_page = |e: &Entry| matches!(e.feature, Feature::Settings(_));
    if hits.iter().filter(|(_, e)| is_page(e)).count() > 1
        && let Some(whole) = all.iter().find(|e| e.feature == Feature::Settings(Page::General))
        && let Some(first) = hits.iter().position(|(_, e)| is_page(e))
    {
        hits[first].1 = whole;
        let mut at = 0..;
        hits.retain(|(_, e)| at.next() == Some(first) || !is_page(e));
    }
    hits.into_iter().map(|(_, e)| e.clone()).collect()
}

/// Where an arrow key goes from `at` among `n` things in rows of `columns`; stays put at the edges.
fn step(at: usize, n: usize, columns: usize, key: Key) -> usize {
    let to = match key {
        Key::ArrowRight if columns > 1 => at + 1,
        Key::ArrowLeft if columns > 1 => at.wrapping_sub(1),
        // Down from above a shorter last row goes to its end.
        Key::ArrowDown if at / columns < n.saturating_sub(1) / columns => (at + columns).min(n - 1),
        Key::ArrowUp => at.wrapping_sub(columns),
        _ => at,
    };
    if to < n { to } else { at }
}

pub struct Launcher {
    query: String,
    /// The tool whose tiles are shown in place of the list.
    tool: Option<Page>,
    at: usize,
    focus_box: bool,
    /// Scroll the chosen row into view (a key moved it).
    reveal: bool,
    /// Enter went down in this panel. What's chosen starts when it's let go: held, it would
    /// repeat into the app that gets the focus back.
    enter_down: bool,
    /// A key was pressed here. Until then, a repeating key is the opening shortcut's, still held.
    typing: bool,
    answered: bool,
    dark: bool,
    /// The harness: as if a recording were running (paused or not).
    pub(crate) pretend_recording: Option<bool>,
}

impl Default for Launcher {
    fn default() -> Launcher {
        Launcher { query: String::new(), tool: None, at: 0, focus_box: true, reveal: false, enter_down: false, typing: false, answered: false, dark: false, pretend_recording: None }
    }
}

impl Launcher {
    /// The harness: what's typed, and the tool that's open.
    pub(crate) fn showing(query: &str, tool: Option<Page>) -> Launcher {
        Launcher { query: query.into(), tool: tool.filter(|t| TOOLS.contains(t)), ..Launcher::default() }
    }

    fn answer(&mut self, events: &mut Vec<ShellEvent>, feature: Option<Feature>, refocus: bool) {
        if !std::mem::replace(&mut self.answered, true) {
            events.push(ShellEvent::LauncherDone { feature, refocus });
        }
    }

    fn show_tool(&mut self, tool: Option<Page>) {
        self.tool = tool;
        self.query.clear();
        self.at = 0;
    }

    /// Tab goes from the list through the tools and back to the list.
    fn next_tool(&mut self, tools: &[Page], back: bool) {
        let stops = tools.len() + 1;
        let now = self.tool.and_then(|t| tools.iter().position(|p| *p == t)).map_or(0, |i| i + 1);
        let next = if back { (now + stops - 1) % stops } else { (now + 1) % stops };
        self.show_tool(next.checked_sub(1).map(|i| tools[i]));
    }

    /// The things shown for what's typed or the tool that's open.
    fn shown(&self, all: &[Entry], recent: &[String]) -> Vec<Entry> {
        match self.tool {
            Some(tool) => all.iter().filter(|e| e.tool == Some(tool)).cloned().collect(),
            None if self.query.trim().is_empty() => starting(all, recent),
            None => found(all, &self.query),
        }
    }

    /// Choosing with the pointer: moving onto something marks it, a click starts it.
    fn point(&mut self, ui: &Ui, i: usize, response: &Response, picked: &mut bool) {
        // Only when it moves, or it would undo the arrow keys.
        if response.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.at = i;
        }
        if response.clicked() {
            self.at = i;
            *picked = true;
        }
    }

    fn search_box(&mut self, ui: &mut Ui, rect: Rect) {
        let p = palette(ui);
        ui.painter().text(pos2(rect.left() + 29.0, rect.center().y), Align2::CENTER_CENTER, glyph::SEARCH, icon_font(17.0), p.text_secondary);
        let field = Rect::from_min_max(pos2(rect.left() + 50.0, rect.center().y - 16.0), pos2(rect.right() - 20.0, rect.center().y + 16.0));
        let before = self.query.clone();
        let edit = egui::TextEdit::singleline(&mut self.query)
            .hint_text("What do you want to do?")
            .frame(egui::Frame::NONE)
            .font(FontId::proportional(16.0))
            .lock_focus(true)
            .align(Align2::LEFT_CENTER)
            .margin(egui::Margin::ZERO)
            .min_size(field.size())
            .desired_width(field.width());
        let response = ui.put(field, edit);
        if std::mem::take(&mut self.focus_box) || !response.has_focus() {
            response.request_focus();
        }
        if self.query != before {
            // Typing always searches all of Drawer.
            self.tool = None;
            self.at = 0;
            self.reveal = true;
        }
    }

    fn list(&mut self, ui: &mut Ui, shown: &[Entry], used: bool) -> bool {
        let p = palette(ui);
        let mut picked = false;
        let recent = self.query.trim().is_empty();
        egui::ScrollArea::vertical().id_salt(("features", recent)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(8.0);
            if recent {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                ui.painter().text(rect.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, if used { "Recent" } else { "Suggested" }, semibold_font(12.0), p.text_secondary);
            }
            if shown.is_empty() {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::hover());
                ui.painter().text(rect.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, "Nothing in Drawer has that name", FontId::proportional(14.0), p.text_secondary);
            }
            for (i, entry) in shown.iter().enumerate() {
                let (whole, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                self.point(ui, i, &response, &mut picked);
                let rect = whole.shrink2(vec2(8.0, 0.0));
                let painter = ui.painter();
                if i == self.at {
                    painter.rect_filled(rect, 6.0, selected_fill(ui));
                    if std::mem::take(&mut self.reveal) {
                        ui.scroll_to_rect(whole.expand2(vec2(0.0, 8.0)), None);
                    }
                }
                let y = rect.center().y;
                painter.text(pos2(rect.left() + 22.0, y), Align2::CENTER_CENTER, entry.glyph, icon_font(18.0), p.text);
                painter.text(pos2(rect.left() + 46.0, y), Align2::LEFT_CENTER, &entry.name, FontId::proportional(14.0), p.text);
                if let Some(keys) = &entry.keys {
                    painter.text(pos2(rect.right() - 12.0, y), Align2::RIGHT_CENTER, keys, FontId::proportional(12.0), p.text_secondary);
                }
            }
            ui.add_space(8.0);
        });
        picked
    }

    fn tiles(&mut self, ui: &mut Ui, shown: &[Entry]) -> bool {
        let p = palette(ui);
        let mut picked = false;
        let area = ui.max_rect().shrink(16.0);
        let width = (area.width() - 8.0 * (COLUMNS - 1) as f32) / COLUMNS as f32;
        for (i, entry) in shown.iter().enumerate() {
            let corner = area.min + vec2((i % COLUMNS) as f32 * (width + 8.0), (i / COLUMNS) as f32 * (TILE_H + 8.0));
            let rect = Rect::from_min_size(corner, vec2(width, TILE_H));
            let response = ui.interact(rect, ui.scope_id().with(("tile", i)), Sense::click());
            self.point(ui, i, &response, &mut picked);
            let painter = ui.painter();
            painter.rect(rect, 8.0, p.control, Stroke::new(1.0, p.card_border), StrokeKind::Inside);
            if i == self.at {
                painter.rect(rect, 8.0, selected_fill(ui), Stroke::new(1.0, accent()), StrokeKind::Inside);
            }
            let x = rect.center().x;
            painter.text(pos2(x, rect.top() + 44.0), Align2::CENTER_CENTER, entry.glyph, icon_font(28.0), p.text);
            painter.text(pos2(x, rect.top() + 82.0), Align2::CENTER_CENTER, entry.short, FontId::proportional(13.0), p.text);
            if let Some(keys) = &entry.keys {
                painter.text(pos2(x, rect.top() + 104.0), Align2::CENTER_CENTER, keys, FontId::proportional(12.0), p.text_secondary);
            }
        }
        picked
    }

    fn tool_row(&mut self, ui: &mut Ui, rect: Rect, tools: &[Page]) {
        let p = palette(ui);
        ui.painter().rect_filled(rect, 0.0, p.window);
        ui.painter().hline(rect.x_range(), rect.top() + 0.5, Stroke::new(1.0, p.popup_border));
        if tools.is_empty() {
            return;
        }
        let area = Rect::from_min_max(rect.min + vec2(8.0, 9.0), rect.max - vec2(8.0, 8.0));
        let width = (area.width() - 8.0 * (tools.len() - 1) as f32) / tools.len() as f32;
        for (i, tool) in tools.iter().enumerate() {
            let button = Rect::from_min_size(area.min + vec2(i as f32 * (width + 8.0), 0.0), vec2(width, area.height()));
            let response = ui.interact(button, ui.scope_id().with(("tool", i)), Sense::click());
            let on = self.tool == Some(*tool);
            let painter = ui.painter();
            if on {
                painter.rect(button, 8.0, p.keycap, Stroke::new(1.0, p.keycap_border), StrokeKind::Inside);
            } else if response.hovered() {
                painter.rect_filled(button, 8.0, p.hover);
            }
            let font = if on { semibold_font(13.0) } else { FontId::proportional(13.0) };
            let label = painter.layout_no_wrap(tool.title().into(), font, p.text);
            // The icon and the name, together in the middle.
            let left = button.center().x - (18.0 + 10.0 + label.size().x) / 2.0;
            painter.text(pos2(left + 9.0, button.center().y), Align2::CENTER_CENTER, tool.glyph(), icon_font(18.0), p.text);
            painter.galley(pos2(left + 28.0, button.center().y - label.size().y / 2.0), label, p.text);
            if response.clicked() {
                self.show_tool(if on { None } else { Some(*tool) });
            }
        }
    }
}

fn semibold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD_FAMILY.into()))
}

impl UiWindow<DrawerUi> for Launcher {
    fn ui(&mut self, ui: &mut Ui, app: &mut DrawerCtx) {
        self.dark = ui.visuals().dark_mode;
        let p = palette(ui);
        let recording = self.pretend_recording.or_else(|| app.tools.screenmark.recording());
        let all = entries(app.tools, recording);
        let tools: Vec<Page> = TOOLS.into_iter().filter(|t| t.shown(&app.tools.settings)).collect();

        // Before the search box sees them.
        let (tab, back, esc, enter, let_go) = ui.input_mut(|i| {
            let back = i.consume_key(Modifiers::SHIFT, Key::Tab);
            (i.consume_key(Modifiers::NONE, Key::Tab), back, i.key_pressed(Key::Escape), i.key_pressed(Key::Enter), i.key_released(Key::Enter))
        });
        if tab || back {
            self.next_tool(&tools, back);
        }
        self.enter_down |= enter;

        let mut picked = false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.popup)).show(ui, |ui| {
            let whole = ui.max_rect();
            let head = Rect::from_min_size(whole.min, vec2(whole.width(), HEAD_H));
            let foot = Rect::from_min_max(pos2(whole.left(), whole.bottom() - FOOT_H), whole.max);
            let body = Rect::from_min_max(head.left_bottom(), foot.right_top());
            self.search_box(ui, head);
            ui.painter().hline(whole.x_range(), head.bottom() - 0.5, Stroke::new(1.0, p.popup_border));

            // The arrows, once it's settled what they move through.
            let shown = self.shown(&all, &app.tools.settings.recent);
            let columns = if self.tool.is_some() { COLUMNS } else { 1 };
            for key in [Key::ArrowDown, Key::ArrowUp, Key::ArrowLeft, Key::ArrowRight] {
                if ui.input(|i| i.key_pressed(key)) {
                    self.at = step(self.at, shown.len(), columns, key);
                    self.reveal = true;
                }
            }
            self.at = self.at.min(shown.len().saturating_sub(1));

            let mut inside = ui.new_child(UiBuilder::new().max_rect(body));
            inside.set_clip_rect(body);
            picked = if self.tool.is_some() { self.tiles(&mut inside, &shown) } else { self.list(&mut inside, &shown, !app.tools.settings.recent.is_empty()) };
            let chosen = shown.get(self.at).map(|e| e.feature);
            self.tool_row(ui, foot, &tools);
            ui.painter().rect_stroke(whole, 8.0, Stroke::new(1.0, p.popup_border), StrokeKind::Inside);

            let entered = let_go && std::mem::take(&mut self.enter_down);
            if (picked || entered) && let Some(feature) = chosen {
                self.answer(app.events, Some(feature), true);
            }
        });
        if esc {
            // Back to how it opened, then closed.
            if self.tool.is_some() || !self.query.is_empty() {
                self.show_tool(None);
                ui.ctx().request_repaint();
            } else {
                self.answer(app.events, None, true);
            }
        }
    }

    fn raw_event(&mut self, event: &WindowEvent, app: &mut DrawerCtx) -> bool {
        match event {
            WindowEvent::Focused(false) => self.answer(app.events, None, false),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if event.repeat && !self.typing {
                    return true;
                }
                self.typing = true;
            }
            _ => {}
        }
        false
    }

    fn close_requested(&mut self, app: &mut DrawerCtx) -> bool {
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
    use crate::settings::DrawerSettings;

    fn tools(name: &str, settings: DrawerSettings) -> Tools {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::app::harness_tools(settings, &dir)
    }

    fn features(list: &[Entry]) -> Vec<Feature> {
        list.iter().map(|e| e.feature).collect()
    }

    #[test]
    fn only_what_can_be_started_is_offered() {
        let mut t = tools("on", DrawerSettings { typemark: false, screenmark: false, ..Default::default() });
        let all = features(&entries(&t, None));
        assert!(all.contains(&Feature::Capture(Command::Area)) && all.contains(&Feature::TextActions));
        assert!(!all.contains(&Feature::FindSnippet) && !all.contains(&Feature::RecordArea), "tools that are off");
        assert!(!all.contains(&Feature::Settings(Page::Typemark)) && all.contains(&Feature::Settings(Page::General)));
        t.clipmark.settings_mut().text_actions = false;
        assert!(!features(&entries(&t, None)).contains(&Feature::TextActions), "it has its own switch");
        let none = DrawerSettings { cropmark: false, clipmark: false, typemark: false, screenmark: false, ..Default::default() };
        let all = entries(&tools("off", none), None);
        assert_eq!(features(&starting(&all, &[])), [Page::General, Page::Appearance, Page::Shortcuts, Page::About].map(Feature::Settings));
    }

    #[test]
    fn names_kept_in_the_settings_are_all_different() {
        let t = tools("keys", Default::default());
        let mut keys: Vec<String> = entries(&t, None).into_iter().chain(entries(&t, Some(false))).map(|e| e.feature.key()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 6 + 2 + 2 + 6 + 8);
    }

    #[test]
    fn it_opens_on_what_was_used_last() {
        let t = tools("recent", Default::default());
        let all = entries(&t, None);
        assert_eq!(starting(&all, &[]).len(), RECENT);
        assert_eq!(starting(&all, &[])[0].feature, Feature::Capture(Command::Area));
        let mut recent = vec!["gone-in-this-version".to_string()];
        remember(&mut recent, Feature::History);
        remember(&mut recent, Feature::RecordScreen);
        remember(&mut recent, Feature::History);
        remember(&mut recent, Feature::StopRecording);
        assert_eq!(recent, ["history", "record-screen", "gone-in-this-version"]);
        let list = features(&starting(&all, &recent));
        assert_eq!(list[..3], [Feature::History, Feature::RecordScreen, Feature::Capture(Command::Area)]);
        assert_eq!(list.iter().filter(|f| **f == Feature::History).count(), 1);
        for page in Page::ALL {
            remember(&mut recent, Feature::Settings(page));
        }
        assert_eq!(recent.len(), RECENT);
    }

    #[test]
    fn a_recording_is_stopped_first() {
        let t = tools("recording", Default::default());
        let recent = ["record-area".to_string()];
        let list = starting(&entries(&t, Some(false)), &recent);
        assert_eq!(features(&list)[..2], [Feature::StopRecording, Feature::PauseRecording]);
        assert!(list.len() == RECENT && !features(&list).contains(&Feature::RecordArea));
        assert_eq!(starting(&entries(&t, Some(true)), &recent)[1].name, "Resume recording");
    }

    #[test]
    fn searching() {
        let t = tools("search", Default::default());
        let all = entries(&t, None);
        let find = |typed| features(&found(&all, typed));
        assert_eq!(find("rec")[..2], [Feature::RecordArea, Feature::RecordScreen]);
        assert_eq!(find("ocr"), [Feature::Capture(Command::Text)]);
        assert_eq!(find("area rec"), [Feature::RecordArea], "every word, in any order");
        assert_eq!(find("  TEXT act "), [Feature::TextActions]);
        assert_eq!(find("theme"), [Feature::Settings(Page::Appearance)]);
        assert_eq!(find("update"), [Feature::Settings(Page::About)]);
        assert_eq!(find("clipmark set"), [Feature::Settings(Page::Clipmark)]);
        assert_eq!(find("shot").len(), Command::ALL.len(), "a part of a word");
        for typed in ["setting", "settings", "preferences", "drawer", "general", "export"] {
            assert_eq!(find(typed), [Feature::Settings(Page::General)], "{typed}");
        }
        assert_eq!(found(&all, "settings")[0].name, "Drawer settings");
        assert_eq!(find("shortcut"), [Feature::Settings(Page::Shortcuts)]);
        for typed in ('a'..='z').map(String::from).chain(["mark".into(), "cl".into(), "se".into()]) {
            let pages = features(&found(&all, &typed)).iter().filter(|f| matches!(f, Feature::Settings(_))).count();
            assert!(pages <= 1, "{typed}: {pages} rows for Settings");
        }
        assert!(find("zzz").is_empty());
        assert_eq!(find("clip")[0], Feature::History, "the tool's features before its settings");
    }

    #[test]
    fn arrows_stop_at_the_edges() {
        // Seven tiles: four, then three.
        let go = |at, key| step(at, 7, COLUMNS, key);
        assert_eq!((go(0, Key::ArrowRight), go(6, Key::ArrowRight), go(0, Key::ArrowLeft)), (1, 6, 0));
        assert_eq!((go(1, Key::ArrowDown), go(3, Key::ArrowDown), go(5, Key::ArrowDown)), (5, 6, 5));
        assert_eq!((go(5, Key::ArrowUp), go(2, Key::ArrowUp)), (1, 2));
        assert_eq!((step(0, 3, 1, Key::ArrowDown), step(2, 3, 1, Key::ArrowDown), step(1, 3, 1, Key::ArrowRight)), (1, 2, 1));
        assert_eq!(step(0, 0, 1, Key::ArrowDown), 0);
    }

    #[test]
    fn tab_goes_round_the_tools() {
        let mut l = Launcher::default();
        let tools = [Page::Cropmark, Page::Screenmark];
        let mut seen = Vec::new();
        for _ in 0..3 {
            l.next_tool(&tools, false);
            seen.push(l.tool);
        }
        assert_eq!(seen, [Some(Page::Cropmark), Some(Page::Screenmark), None]);
        l.next_tool(&tools, true);
        assert_eq!(l.tool, Some(Page::Screenmark));
        l.next_tool(&[], false);
        assert_eq!(l.tool, None);
    }
}
