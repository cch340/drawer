//! Opening Drawer: one panel to open apps, work out sums, search the web and reach every feature,
//! over whatever app is in front. What it finds is worked out in `panel`.
//!
//! - Just opened, it lists the features and apps used last, so Enter repeats the last one.
//! - Typing searches everything (`rows`). Settings is one feature: a single entry, not one for
//!   each page or tool.
//! - The row of tools at the bottom never moves. Clicking one shows its features as tiles in
//!   place of the list.
//!
//! The panel only says what was chosen (`ShellEvent::LauncherDone`). `app` closes it, gives the
//! focus back to the app it opened over when that's needed, and starts or opens it.

use crate::events::ShellEvent;
use crate::host::{DrawerCtx, DrawerUi, Tools, UiWindow};
use crate::panel::apps::App;
use crate::panel::ranking::{Candidate, Name, best};
use crate::panel::sum::sum;
use crate::panel::units::conversion;
use crate::panel::usage::{Used, now};
use crate::panel::web::{WebSearch, address};
use crate::settings_window::Page;
use cropmark::app::commands::Command;
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{SEMIBOLD_FAMILY, accent};
use drawer_shell::widgets::{glyph, icon_font, selected_fill};
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, FontFamily, FontId, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind, TextFormat, TextureHandle, Ui, UiBuilder, pos2, vec2};
use screenmark::app::RecKey;
use std::collections::HashMap;
use std::sync::Arc;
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
/// An app's icon, in points.
const ICON: f32 = 24.0;
/// How many things the list has before anything is typed.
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
    CompressVideo,
    RecordingsFolder,
    Settings,
}

impl Feature {
    /// Its name among what was used (`panel::usage`). Never changes.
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
            Feature::CompressVideo => "compress-video".into(),
            Feature::RecordingsFolder => "recordings-folder".into(),
            // From when each page had an entry.
            Feature::Settings => "settings-general".into(),
        }
    }

    /// It works on, or over, the app that was in front, so that app gets the focus back first.
    /// The others open a window of their own.
    pub fn over_app(self) -> bool {
        !matches!(self, Feature::Settings | Feature::EditSnippets | Feature::EditRecording | Feature::CompressVideo | Feature::RecordingsFolder)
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

/// A row of the panel.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Feature(Entry),
    App(App),
    /// A sum or a conversion: what was typed, the answer as it's shown, and as it's copied.
    Answer { typed: String, shown: String, copied: String },
    Search(String, WebSearch),
    /// An address that was typed.
    Open { url: String, typed: String },
}

impl Item {
    /// Its name among what was used. Never changes. `None`: not kept there.
    pub fn key(&self) -> Option<String> {
        match self {
            Item::Feature(entry) => entry.feature.remembered().then(|| entry.feature.key()),
            Item::App(app) => Some(format!("app:{}", app.id)),
            _ => None,
        }
    }

    pub fn name(&self) -> String {
        match self {
            Item::Feature(entry) => entry.name.clone(),
            Item::App(app) => app.name.clone(),
            Item::Answer { shown, .. } => shown.clone(),
            Item::Search(text, web) => format!("Search {} for “{text}”", web.title()),
            Item::Open { typed, .. } => format!("Open {typed}"),
        }
    }

    /// On the right: a feature's shortcut, or what the thing is.
    fn detail(&self) -> &str {
        match self {
            Item::Feature(entry) => entry.keys.as_deref().or(entry.tool.map(Page::title)).unwrap_or("Drawer"),
            Item::App(_) => "App",
            Item::Answer { .. } => "Copy",
            Item::Search(..) | Item::Open { .. } => "Web",
        }
    }

    fn glyph(&self) -> char {
        match self {
            Item::Feature(entry) => entry.glyph,
            // Until its icon is there.
            Item::App(_) => glyph::APP,
            Item::Answer { .. } => glyph::CALCULATOR,
            Item::Search(..) => glyph::SEARCH,
            Item::Open { .. } => glyph::GLOBE,
        }
    }
}

/// How the panel was answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Enter or a click: start it, open it or copy it.
    Choose(Item),
    /// Ctrl+Enter: show an app's program in its folder.
    Show(App),
}

/// A feature as the panel shows it.
#[derive(Clone, Debug, PartialEq)]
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
/// tiles in order, then Settings.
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
        add(Feature::CompressVideo, page, "Compress a video", "Compress", "smaller reduce shrink file size mp4 mov mb", None, glyph::SHRINK);
        add(Feature::RecordingsFolder, page, "Open recordings folder", "Recordings", "video files saved", None, glyph::FOLDER);
    }
    // What's on its pages finds it too. The tools' names are there for "clipmark settings".
    let words = "options preferences general sign in login startup tools administrator export import backup \
                 appearance theme dark light mode accent color colour shortcuts keys keyboard hotkeys \
                 about updates version cropmark clipmark typemark screenmark";
    add(Feature::Settings, None, "Drawer settings", "Settings", words, None, glyph::SETTINGS);
    list
}

/// What can be found, with the names that find it.
type Things = Vec<(Item, Name)>;

fn things(features: Vec<Entry>, apps: &[App]) -> Things {
    let features = features.into_iter().map(|e| {
        let name = Name::new(&[&e.name], &format!("{} {}", e.tool.map_or("", Page::title), e.words));
        (Item::Feature(e), name)
    });
    let apps = apps.iter().map(|a| {
        let names: Vec<&str> = std::iter::once(a.name.as_str()).chain(a.program.as_deref()).collect();
        (Item::App(a.clone()), Name::new(&names, ""))
    });
    features.chain(apps).collect()
}

fn feature(item: &Item) -> Option<&Entry> {
    if let Item::Feature(entry) = item { Some(entry) } else { None }
}

/// The list before anything is typed: stopping a recording that's running, then the features and
/// apps used last (`recent`), filled up with the features most people start with.
fn starting(things: &Things, recent: &[&str]) -> Vec<Item> {
    const FIRST: [&str; RECENT] = ["capture-area", "history", "record-area", "capture-text", "text-actions", "find-snippet"];
    let by_key: HashMap<String, &Item> = things.iter().filter_map(|(item, _)| Some((item.key()?, item))).collect();
    let features = || things.iter().map(|(item, _)| item).filter(|item| feature(item).is_some());
    let mut list: Vec<Item> = features().filter(|item| item.key().is_none()).cloned().collect();
    let known = recent.iter().chain(&FIRST).filter_map(|key| by_key.get(*key).copied());
    for item in known.chain(features()) {
        if list.len() >= RECENT {
            break;
        }
        if !list.contains(item) {
            list.push(item.clone());
        }
    }
    list
}

/// Everything the panel lists for `typed`: an answer, the features and apps it finds, and the web.
fn rows(typed: &str, things: &Things, used: &Used, web: WebSearch) -> Vec<Item> {
    let text = typed.trim();
    let mut rows = Vec::new();
    let answer = sum(text).map(|n| (n.clone(), n)).or_else(|| conversion(text).map(|(n, unit)| (format!("{n} {unit}"), n)));
    if let Some((shown, number)) = answer {
        rows.push(Item::Answer { typed: text.into(), shown, copied: crate::panel::sum::copied(&number) });
    }
    let now = now();
    let candidates = things.iter().map(|(item, name)| Candidate {
        name,
        is_app: matches!(item, Item::App(_)),
        used: item.key().map_or(0.0, |key| used.weight(&key, now)),
    });
    rows.extend(best(text, candidates).into_iter().map(|i| things[i].0.clone()));
    rows.push(match address(text) {
        Some(url) => Item::Open { url, typed: text.into() },
        None => Item::Search(text.into(), web),
    });
    rows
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
    things: Things,
    /// What `things` was made from: whether a recording runs (and is paused), and the apps.
    source: Option<(Option<bool>, Arc<Vec<App>>)>,
    /// The list, or the tool's tiles.
    shown: Vec<Item>,
    /// `shown` isn't for what's typed or open now.
    stale: bool,
    /// Something was used already, so the first list isn't only suggestions.
    has_recent: bool,
    icons: HashMap<String, TextureHandle>,
    /// The tool whose tiles are shown in place of the list.
    tool: Option<Page>,
    at: usize,
    focus_box: bool,
    /// Scroll the chosen row into view (a key moved it).
    reveal: bool,
    /// Enter went down in this panel. What's chosen starts when it's let go: held, it would
    /// repeat into the app that gets the focus back.
    enter_down: bool,
    /// Ctrl was down with it.
    showing_file: bool,
    /// A key was pressed here. Until then, a repeating key is the opening shortcut's, still held.
    typing: bool,
    answered: bool,
    dark: bool,
    /// The harness: as if a recording were running (paused or not).
    pub(crate) pretend_recording: Option<bool>,
}

impl Default for Launcher {
    fn default() -> Launcher {
        Launcher {
            query: String::new(),
            things: Vec::new(),
            source: None,
            shown: Vec::new(),
            stale: true,
            has_recent: false,
            icons: HashMap::new(),
            tool: None,
            at: 0,
            focus_box: true,
            reveal: false,
            enter_down: false,
            showing_file: false,
            typing: false,
            answered: false,
            dark: false,
            pretend_recording: None,
        }
    }
}

impl Launcher {
    /// The harness: what's typed, and the tool that's open.
    pub(crate) fn showing(query: &str, tool: Option<Page>) -> Launcher {
        Launcher { query: query.into(), tool: tool.filter(|t| TOOLS.contains(t)), ..Launcher::default() }
    }

    fn answer(&mut self, events: &mut Vec<ShellEvent>, answer: Option<Answer>, refocus: bool) {
        if !std::mem::replace(&mut self.answered, true) {
            events.push(ShellEvent::LauncherDone { answer: answer.map(Box::new), refocus });
        }
    }

    fn show_tool(&mut self, tool: Option<Page>) {
        self.tool = tool;
        self.query.clear();
        self.at = 0;
        self.stale = true;
    }

    /// Tab goes from the list through the tools and back to the list.
    fn next_tool(&mut self, tools: &[Page], back: bool) {
        let stops = tools.len() + 1;
        let now = self.tool.and_then(|t| tools.iter().position(|p| *p == t)).map_or(0, |i| i + 1);
        let next = if back { (now + stops - 1) % stops } else { (now + 1) % stops };
        self.show_tool(next.checked_sub(1).map(|i| tools[i]));
    }

    /// Makes `shown` for what's typed or the tool that's open, if it isn't already.
    fn refresh(&mut self, tools: &Tools, recording: Option<bool>) {
        let apps = tools.panel.apps.now();
        // An app installed while it's open waits for the next time: the list mustn't move under
        // the person. But the first reading may still be on its way.
        let is_same = self.source.as_ref().is_some_and(|(before, had)| *before == recording && (!had.is_empty() || apps.is_empty()));
        if !is_same {
            self.things = things(entries(tools, recording), &apps);
            self.source = Some((recording, apps));
            self.stale = true;
        }
        if !std::mem::take(&mut self.stale) {
            return;
        }
        let used = &tools.panel.used;
        self.shown = match self.tool {
            Some(tool) => self.things.iter().map(|(item, _)| item).filter(|i| feature(i).is_some_and(|e| e.tool == Some(tool))).cloned().collect(),
            None if self.query.trim().is_empty() => {
                let recent = used.recent();
                let list = starting(&self.things, &recent);
                self.has_recent = list.iter().filter_map(Item::key).any(|key| recent.contains(&key.as_str()));
                list
            }
            None => rows(&self.query, &self.things, used, tools.settings.web_search),
        };
    }

    /// An app's icon, once it has been read.
    fn icon(&mut self, ui: &Ui, app: &App, tools: &mut Tools) -> Option<egui::TextureId> {
        if let Some(texture) = self.icons.get(&app.id) {
            return Some(texture.id());
        }
        let size = (ICON * ui.ctx().pixels_per_point()).round() as u32;
        let image = tools.panel.apps.icon(&app.id, size)?;
        let texture = ui.ctx().load_texture(format!("app {}", app.id), image, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.icons.insert(app.id.clone(), texture);
        Some(id)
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
            .hint_text("Search apps, sums and Drawer")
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
            self.stale = true;
            self.reveal = true;
        }
    }

    fn list(&mut self, ui: &mut Ui, shown: &[Item], tools: &mut Tools) -> bool {
        let p = palette(ui);
        let mut picked = false;
        let recent = self.query.trim().is_empty();
        egui::ScrollArea::vertical().id_salt(("features", recent)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(8.0);
            if recent {
                let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                ui.painter().text(rect.left_center() + vec2(20.0, 0.0), Align2::LEFT_CENTER, if self.has_recent { "Recent" } else { "Suggested" }, semibold_font(12.0), p.text_secondary);
            }
            for (i, item) in shown.iter().enumerate() {
                let (whole, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                self.point(ui, i, &response, &mut picked);
                let rect = whole.shrink2(vec2(8.0, 0.0));
                if i == self.at {
                    ui.painter().rect_filled(rect, 6.0, selected_fill(ui));
                    if std::mem::take(&mut self.reveal) {
                        ui.scroll_to_rect(whole.expand2(vec2(0.0, 8.0)), None);
                    }
                }
                let icon = if let Item::App(app) = item { self.icon(ui, app, tools) } else { None };
                let painter = ui.painter();
                let y = rect.center().y;
                let middle = pos2(rect.left() + 22.0, y);
                match icon {
                    Some(icon) => {
                        painter.image(icon, Rect::from_center_size(middle, vec2(ICON, ICON)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        painter.text(middle, Align2::CENTER_CENTER, item.glyph(), icon_font(18.0), p.text);
                    }
                }
                let detail = painter.text(pos2(rect.right() - 12.0, y), Align2::RIGHT_CENTER, item.detail(), FontId::proportional(12.0), p.text_secondary);
                let left = rect.left() + 46.0;
                let mut job = LayoutJob::default();
                match item {
                    Item::Answer { typed, shown, .. } => {
                        job.append(&format!("{typed} ="), 0.0, TextFormat::simple(FontId::proportional(14.0), p.text_secondary));
                        job.append(shown, 6.0, TextFormat::simple(semibold_font(14.0), p.text));
                    }
                    _ => job.append(&item.name(), 0.0, TextFormat::simple(FontId::proportional(14.0), p.text)),
                }
                job.wrap = TextWrapping::truncate_at_width(detail.left() - 16.0 - left);
                let title = painter.layout_job(job);
                painter.galley(pos2(left, y - title.size().y / 2.0), title, p.text);
            }
            ui.add_space(8.0);
        });
        picked
    }

    fn tiles(&mut self, ui: &mut Ui, shown: &[Item]) -> bool {
        let p = palette(ui);
        let mut picked = false;
        let area = ui.max_rect().shrink(16.0);
        let width = (area.width() - 8.0 * (COLUMNS - 1) as f32) / COLUMNS as f32;
        for (i, entry) in shown.iter().filter_map(feature).enumerate() {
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
        let tools: Vec<Page> = TOOLS.into_iter().filter(|t| t.shown(&app.tools.settings)).collect();

        // Before the search box sees them.
        let (tab, back, esc, enter, let_go) = ui.input_mut(|i| {
            let back = i.consume_key(Modifiers::SHIFT, Key::Tab);
            (i.consume_key(Modifiers::NONE, Key::Tab), back, i.key_pressed(Key::Escape), i.key_pressed(Key::Enter), i.key_released(Key::Enter))
        });
        if tab || back {
            self.next_tool(&tools, back);
        }
        if enter && !self.enter_down {
            (self.enter_down, self.showing_file) = (true, ui.input(|i| i.modifiers.ctrl));
        }

        let mut picked = false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.popup)).show(ui, |ui| {
            let whole = ui.max_rect();
            let head = Rect::from_min_size(whole.min, vec2(whole.width(), HEAD_H));
            let foot = Rect::from_min_max(pos2(whole.left(), whole.bottom() - FOOT_H), whole.max);
            let body = Rect::from_min_max(head.left_bottom(), foot.right_top());
            self.search_box(ui, head);
            ui.painter().hline(whole.x_range(), head.bottom() - 0.5, Stroke::new(1.0, p.popup_border));

            // The arrows, once it's settled what they move through.
            self.refresh(app.tools, recording);
            let shown = std::mem::take(&mut self.shown);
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
            picked = if self.tool.is_some() { self.tiles(&mut inside, &shown) } else { self.list(&mut inside, &shown, app.tools) };
            let chosen = shown.get(self.at).cloned();
            self.shown = shown;
            self.tool_row(ui, foot, &tools);
            ui.painter().rect_stroke(whole, 8.0, Stroke::new(1.0, p.popup_border), StrokeKind::Inside);

            let entered = let_go && std::mem::take(&mut self.enter_down);
            if (picked || entered) && let Some(item) = chosen {
                let answer = match item {
                    Item::App(app) if entered && self.showing_file && app.path.is_some() => Answer::Show(app),
                    item => Answer::Choose(item),
                };
                self.answer(app.events, Some(answer), true);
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

    fn gpu_reset(&mut self) {
        self.icons.clear();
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

    /// The names of the features in a list.
    fn chosen(list: &[Item]) -> Vec<Feature> {
        list.iter().filter_map(feature).map(|e| e.feature).collect()
    }

    fn used(keys: &[&str]) -> Used {
        let mut used = Used::default();
        for (i, key) in keys.iter().enumerate() {
            used.note(key, now() + i as f64 / 1000.0);
        }
        used
    }

    fn sample(name: &str) -> App {
        crate::panel::apps::samples().into_iter().find(|a| a.name == name).unwrap()
    }

    #[test]
    fn only_what_can_be_started_is_offered() {
        let mut t = tools("on", DrawerSettings { typemark: false, screenmark: false, ..Default::default() });
        let all = features(&entries(&t, None));
        assert!(all.contains(&Feature::Capture(Command::Area)) && all.contains(&Feature::TextActions));
        assert!(!all.contains(&Feature::FindSnippet) && !all.contains(&Feature::RecordArea), "tools that are off");
        assert_eq!(all.iter().filter(|f| **f == Feature::Settings).count(), 1);
        t.clipmark.settings_mut().text_actions = false;
        assert!(!features(&entries(&t, None)).contains(&Feature::TextActions), "it has its own switch");
        let none = DrawerSettings { cropmark: false, clipmark: false, typemark: false, screenmark: false, ..Default::default() };
        let all = things(entries(&tools("off", none), None), &[]);
        assert_eq!(chosen(&starting(&all, &[])), [Feature::Settings]);
    }

    #[test]
    fn names_kept_in_the_settings_are_all_different() {
        let t = tools("keys", Default::default());
        let mut keys: Vec<String> = entries(&t, None).into_iter().chain(entries(&t, Some(false))).map(|e| e.feature.key()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 6 + 2 + 2 + 7 + 1);
    }

    #[test]
    fn it_opens_on_what_was_used_last() {
        let t = tools("recent", Default::default());
        let all = things(entries(&t, None), &crate::panel::apps::samples());
        assert_eq!(starting(&all, &[]).len(), RECENT);
        assert_eq!(chosen(&starting(&all, &[]))[0], Feature::Capture(Command::Area), "only features are suggested");
        let edge = Item::App(sample("Microsoft Edge"));
        let recent = ["history", "app:MSEdge", "gone-in-this-version", "app:Uninstalled", "record-screen"];
        let list = starting(&all, &recent);
        assert_eq!((list.len(), &list[1]), (RECENT, &edge));
        assert_eq!(chosen(&list)[..3], [Feature::History, Feature::RecordScreen, Feature::Capture(Command::Area)]);
        assert_eq!(chosen(&list).iter().filter(|f| **f == Feature::History).count(), 1);
    }

    #[test]
    fn a_recording_is_stopped_first() {
        let t = tools("recording", Default::default());
        let list = starting(&things(entries(&t, Some(false)), &[]), &["record-area"]);
        assert_eq!(chosen(&list)[..2], [Feature::StopRecording, Feature::PauseRecording]);
        assert!(list.len() == RECENT && !chosen(&list).contains(&Feature::RecordArea));
        assert!(list[0].key().is_none(), "and isn't kept as used");
        assert_eq!(starting(&things(entries(&t, Some(true)), &[]), &[])[1].name(), "Resume recording");
    }

    #[test]
    fn searching() {
        let t = tools("search", Default::default());
        let all = things(entries(&t, None), &[]);
        let find = |typed| chosen(&rows(typed, &all, &Used::default(), WebSearch::Google));
        assert_eq!(find("rec")[..2], [Feature::RecordArea, Feature::RecordScreen]);
        assert_eq!(find("ocr"), [Feature::Capture(Command::Text)]);
        assert_eq!(find("area rec"), [Feature::RecordArea], "every word, in any order");
        assert_eq!(find("  TEXT act "), [Feature::TextActions]);
        assert_eq!(find("shot").len(), Command::ALL.len(), "a part of a word");
        for typed in ["setting", "settings", "preferences", "drawer", "theme", "shortcut", "update", "clipmark set"] {
            assert_eq!(find(typed), [Feature::Settings], "{typed}");
        }
        assert!(find("zzz").is_empty());
        assert_eq!(find("clip"), [Feature::History, Feature::TextActions, Feature::Settings], "the tool's features before Settings");
        let mut l = Launcher::default();
        for tool in TOOLS {
            l.show_tool(Some(tool));
            l.refresh(&t, None);
            let tiles = chosen(&l.shown);
            assert!(!tiles.is_empty() && !tiles.contains(&Feature::Settings), "{tool:?}");
        }
    }

    #[test]
    fn apps_answers_and_the_web() {
        let t = tools("finding", Default::default());
        let all = things(entries(&t, None), &crate::panel::apps::samples());
        let find = |typed: &str, keys: &[&str]| -> Vec<String> { rows(typed, &all, &used(keys), WebSearch::DuckDuckGo).iter().map(Item::name).collect() };
        let web = |text: &str| format!("Search DuckDuckGo for “{text}”");
        assert_eq!(find("calc", &[]), ["Calculator".to_string(), web("calc")], "an app");
        assert_eq!(find("me", &[])[0], "Microsoft Edge", "by its initials");
        assert_eq!(find("cmd", &[])[0], "Command Prompt", "by its program");
        assert_eq!(find("zzz", &[]), [web("zzz")], "the web when there's nothing else, so Enter searches it");
        assert_eq!(find(" what is  this ", &[]), [web("what is  this")]);
        assert_eq!(find("github.com", &[]), ["Open github.com"], "an address");
        assert_eq!(find("2+3", &[]), ["5".to_string(), web("2+3")], "a sum");
        assert_eq!(find("10 kg in lb", &[])[0], "22.0462 lb", "a conversion");
        assert!(matches!(&rows("1000*1000", &all, &Used::default(), WebSearch::Google)[0], Item::Answer { copied, .. } if copied == "1000000"));
        assert_eq!(find("settings", &[]), ["Settings".to_string(), "Drawer settings".into(), web("settings")], "the whole name first");
        assert_eq!(find("te", &[])[..2], ["Text actions", "Terminal"], "a feature, then an app, while neither was used");
        let terminal = Item::App(sample("Terminal")).key().unwrap();
        assert_eq!(find("te", &[&terminal])[..2], ["Terminal", "Text actions"], "what's used comes first");
        assert_eq!(find("text", &[&terminal, "capture-text"])[0], "Text actions", "but not before a better match");
        assert_eq!(find("rec", &["record-screen", "record-screen", "record-area"])[..2], ["Record full screen", "Record area"], "used more, more first");
        assert!(find("c", &[]).len() <= crate::panel::ranking::MOST + 1);
    }

    #[test]
    fn apps_that_arrive_late_join_but_a_list_never_changes_under_the_person() {
        let mut t = tools("late", Default::default());
        let mut l = Launcher::showing("calc", None);
        l.refresh(&t, None);
        assert_eq!(l.shown.len(), 1);
        t.panel.apps = crate::panel::apps::AppList::only(crate::panel::apps::samples(), None);
        l.refresh(&t, None);
        assert_eq!(l.shown[0].name(), "Calculator", "the first reading was on its way");
        t.panel.apps = crate::panel::apps::AppList::only(vec![sample("Terminal")], None);
        l.refresh(&t, None);
        assert_eq!(l.shown[0].name(), "Calculator", "a later one waits for the next time");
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
