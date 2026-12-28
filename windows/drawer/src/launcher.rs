//! Opening Drawer: one panel to open apps and files, work out sums, search the web and reach every
//! feature, over whatever app is in front. What it finds is worked out in `panel`.
//!
//! - Just opened, it lists the features and apps used last, so Enter repeats the last one.
//! - Typing searches everything (`rows`). Settings is one feature: a single entry, not one for
//!   each page or tool.
//! - The row of tools at the bottom never moves. Clicking one shows its features as tiles in
//!   place of the list.
//! - Files come in a moment after typing pauses, below what's there. Ctrl+Y, or Space after an
//!   arrow key, previews the one that's marked beside the list.
//!
//! The panel only says what was chosen (`ShellEvent::LauncherDone`). `app` closes it, gives the
//! focus back to the app it opened over when that's needed, and starts or opens it.

use crate::events::ShellEvent;
use crate::host::{DrawerCtx, DrawerUi, Tools, UiWindow};
use crate::panel::apps::App;
use crate::panel::files::{self, PanelFile, is_enough, opened_with};
use crate::panel::preview::Preview;
use crate::panel::ranking::{Candidate, Name, best};
use crate::panel::sum::sum;
use crate::panel::texts::{PanelClip, PanelSnippet, PanelTexts};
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
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use winit::event::{ElementState, WindowEvent};

const HEAD_H: f32 = 56.0;
/// A heading and six rows, or two rows of tiles.
const BODY_H: f32 = 304.0;
const FOOT_H: f32 = 65.0;
/// Client size in points, without a preview. The tools stay under the pointer: a preview only
/// makes it wider.
pub const SIZE: (f32, f32) = (640.0, HEAD_H + BODY_H + FOOT_H);
/// The preview, and the line before it.
pub const PREVIEW_W: f32 = 421.0;
const ROW_H: f32 = 44.0;
const TILE_H: f32 = 132.0;
const COLUMNS: usize = 4;
/// An app's icon, in points.
const ICON: f32 = 24.0;
/// The widest a file's folder is written.
const FOLDER_W: f32 = 230.0;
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
    File(PanelFile),
    /// Put into the app behind, after its form if it has blanks. While snippets are on in Settings.
    Snippet(PanelSnippet),
    /// Pasted into the app behind. While clips are on in Settings.
    Clip(PanelClip),
    /// Opens the clipboard history with that search. While clips are off.
    SearchClips(String),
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
            Item::File(file) => Some(file.key()),
            _ => None,
        }
    }

    /// The app's program, or the file, which File Explorer can show.
    fn path(&self) -> Option<PathBuf> {
        match self {
            Item::App(app) => app.path.clone(),
            Item::File(file) => Some((&file.path).into()),
            _ => None,
        }
    }

    pub fn name(&self) -> String {
        match self {
            Item::Feature(entry) => entry.name.clone(),
            Item::App(app) => app.name.clone(),
            Item::File(file) => file.name().into(),
            Item::Snippet(s) if s.abbreviation.is_empty() => s.text.clone(),
            Item::Snippet(s) => format!("{}  {}", s.abbreviation, s.text),
            Item::Clip(clip) => clip.line.clone(),
            Item::SearchClips(text) => format!("Search clips for “{text}”"),
            Item::Answer { shown, .. } => shown.clone(),
            Item::Search(text, web) => format!("Search {} for “{text}”", web.title()),
            Item::Open { typed, .. } => format!("Open {typed}"),
        }
    }

    /// On the right: a feature's shortcut, or what the thing is.
    fn detail(&self) -> String {
        match self {
            Item::Feature(entry) => return entry.keys.clone().or(entry.tool.map(|t| t.title().into())).unwrap_or("Drawer".into()),
            Item::File(file) => return file.folder(&files::home()),
            Item::App(_) => "App",
            Item::Snippet(_) => "Snippet",
            Item::Clip(_) => "Clip",
            Item::SearchClips(_) => "Clipmark",
            Item::Answer { .. } => "Copy",
            Item::Search(..) | Item::Open { .. } => "Web",
        }
        .into()
    }

    fn glyph(&self) -> char {
        match self {
            Item::Feature(entry) => entry.glyph,
            // Until its icon is there.
            Item::App(_) => glyph::APP,
            Item::File(_) => glyph::PAGE,
            Item::Snippet(_) => glyph::FONT,
            Item::Clip(clip) => clip.glyph,
            Item::SearchClips(_) => glyph::HISTORY,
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
    /// Ctrl+Enter: show a file, or an app's program, in its folder.
    Show { name: String, path: PathBuf },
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

/// What a search looks through.
struct Sources<'a> {
    things: &'a Things,
    /// The files opened before.
    opened: &'a [(PanelFile, Name)],
    texts: &'a PanelTexts,
    /// Clips aren't listed, so the history is offered with what's typed as its search.
    search_clips: bool,
    web: WebSearch,
}

/// Everything the panel lists for `typed`: an answer, the features and apps it finds, an address,
/// snippets, clips, files opened before, and the web.
fn rows(typed: &str, from: &Sources, used: &Used) -> Vec<Item> {
    let text = typed.trim();
    let mut rows = Vec::new();
    let answer = sum(text).map(|n| (n.clone(), n)).or_else(|| conversion(text).map(|(n, unit)| (format!("{n} {unit}"), n)));
    let is_answer = answer.is_some();
    if let Some((shown, number)) = answer {
        rows.push(Item::Answer { typed: text.into(), shown, copied: crate::panel::sum::copied(&number) });
    }
    let now = now();
    let candidates = from.things.iter().map(|(item, name)| Candidate {
        name,
        is_app: matches!(item, Item::App(_)),
        used: item.key().map_or(0.0, |key| used.weight(&key, now)),
    });
    rows.extend(best(text, candidates).into_iter().map(|i| from.things[i].0.clone()));
    let address = address(text);
    let is_address = address.is_some();
    rows.extend(address.map(|url| Item::Open { url, typed: text.into() }));
    let is_text = text.chars().count() > 1 && !is_answer;
    if is_text {
        rows.extend(from.texts.snippets(text).into_iter().map(Item::Snippet));
        rows.extend(from.texts.clips(text).into_iter().map(Item::Clip));
        rows.extend(opened_with(text, from.opened, |key| used.weight(key, now)).into_iter().map(Item::File));
    }
    if !is_address {
        rows.push(Item::Search(text.into(), from.web));
    }
    // Last, so that Enter never means it by itself.
    if is_text && from.search_clips {
        rows.push(Item::SearchClips(text.into()));
    }
    rows
}

/// `rows` with the files the index `found`: below the last file, text or address there, or else
/// before the web. The files there stay where they are.
fn adding(found: Vec<PanelFile>, mut rows: Vec<Item>) -> Vec<Item> {
    let there = rows.iter().filter(|item| matches!(item, Item::File(_))).count();
    let new: Vec<Item> = found.into_iter().map(Item::File).filter(|item| !rows.contains(item)).take(files::MOST.saturating_sub(there)).collect();
    let last = rows.iter().rposition(|item| matches!(item, Item::File(_) | Item::Clip(_) | Item::Snippet(_) | Item::Open { .. }));
    let at = last.map(|i| i + 1).or_else(|| rows.iter().position(|item| matches!(item, Item::Search(..)))).unwrap_or(rows.len());
    rows.splice(at..at, new);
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
    texts: Arc<PanelTexts>,
    /// When to ask the index for files, unless something is typed before.
    look_at: Option<Instant>,
    /// What it was asked, until the files it found are listed.
    looking_for: Option<String>,
    /// The person moved to the row that's marked, which then stays marked when files come in.
    moved: bool,
    /// They did it with the arrows, and typed nothing since: Space previews then.
    arrowed: bool,
    /// The file that's marked is previewed beside the list.
    previewing: bool,
    /// The window is as wide as that takes, or was told to be.
    widened: bool,
    /// The picture in the preview, and the file it's of.
    picture: Option<(String, TextureHandle)>,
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
    /// The harness: preview the first file that's marked.
    pub(crate) preview_first_file: bool,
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
            texts: Default::default(),
            look_at: None,
            looking_for: None,
            moved: false,
            arrowed: false,
            previewing: false,
            widened: false,
            picture: None,
            focus_box: true,
            reveal: false,
            enter_down: false,
            showing_file: false,
            typing: false,
            answered: false,
            dark: false,
            preview_first_file: false,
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
        let searching = self.tool.is_none() && !self.query.trim().is_empty();
        // A moment after it opened. What was typed by then is looked for again, unless the person is
        // choosing already.
        let texts = tools.panel.texts.now();
        if !Arc::ptr_eq(&texts, &self.texts) {
            self.texts = texts;
            self.stale |= searching && !self.moved && !self.enter_down;
        }
        if std::mem::take(&mut self.stale) {
            self.list_again(tools, searching);
        }
        // Not while Enter is down: what it's on mustn't change under it.
        if !self.enter_down
            && let Some(found) = self.looking_for.as_ref().and_then(|text| tools.panel.files.found(text))
        {
            self.looking_for = None;
            let marked = self.shown.get(self.at).cloned();
            self.shown = adding(found, std::mem::take(&mut self.shown));
            if self.moved {
                self.at = self.shown.iter().position(|item| Some(item) == marked.as_ref()).unwrap_or(self.at);
            }
        }
        self.previewing |= self.preview_first_file && self.marked_file().is_some();
    }

    fn list_again(&mut self, tools: &Tools, searching: bool) {
        let used = &tools.panel.used;
        (self.moved, self.arrowed, self.look_at, self.looking_for) = (false, false, None, None);
        self.shown = match self.tool {
            Some(tool) => self.things.iter().map(|(item, _)| item).filter(|i| feature(i).is_some_and(|e| e.tool == Some(tool))).cloned().collect(),
            None if !searching => {
                let recent = used.recent();
                let list = starting(&self.things, &recent);
                self.has_recent = list.iter().filter_map(Item::key).any(|key| recent.contains(&key.as_str()));
                list
            }
            None => {
                let settings = &tools.settings;
                let opened = if settings.panel_files { tools.panel.files.opened() } else { Default::default() };
                let search_clips = settings.clipmark && !settings.panel_clips;
                rows(&self.query, &Sources { things: &self.things, opened: &opened, texts: &self.texts, search_clips, web: settings.web_search }, used)
            }
        };
        if searching && tools.settings.panel_files && is_enough(self.query.trim()) && !matches!(self.shown.first(), Some(Item::Answer { .. })) {
            self.look_at = Some(Instant::now() + files::PAUSE);
        }
        self.previewing &= self.marked_file().is_some();
    }

    /// Asks the index for files once typing has paused. Returns how long it still has to.
    fn look_for_files(&mut self, tools: &mut Tools) -> Option<std::time::Duration> {
        let wait = self.look_at?.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            return Some(wait);
        }
        self.look_at = None;
        let text = self.query.trim().to_string();
        tools.panel.files.ask(&text, tools.panel.used.weights(files::KEY, now()));
        self.looking_for = Some(text);
        None
    }

    /// The file that's marked, which can be previewed.
    fn marked_file(&self) -> Option<&PanelFile> {
        if let Some(Item::File(file)) = self.shown.get(self.at) { Some(file) } else { None }
    }

    /// An app's or a file's icon, once it has been read.
    fn icon(&mut self, ui: &Ui, item: &Item, tools: &mut Tools) -> Option<egui::TextureId> {
        let key = match item {
            Item::App(app) => app.id.clone(),
            Item::File(file) => file.key(),
            _ => return None,
        };
        if let Some(texture) = self.icons.get(&key) {
            return Some(texture.id());
        }
        let size = (ICON * ui.ctx().pixels_per_point()).round() as u32;
        let image = tools.panel.apps.icon(&key, size)?;
        let texture = ui.ctx().load_texture(format!("icon {key}"), image, egui::TextureOptions::LINEAR);
        let id = texture.id();
        self.icons.insert(key, texture);
        Some(id)
    }

    /// Choosing with the pointer: moving onto something marks it, a click starts it.
    fn point(&mut self, ui: &Ui, i: usize, response: &Response, picked: &mut bool) {
        // Only when it moves, or it would undo the arrow keys.
        if response.hovered() && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            (self.at, self.moved) = (i, true);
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
            .hint_text("Search apps, files, sums and Drawer")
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
                let icon = self.icon(ui, item, tools);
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
                let mut detail = item.detail();
                if matches!(item, Item::File(_)) {
                    detail = end_of(painter, &detail, FOLDER_W);
                }
                let detail = painter.text(pos2(rect.right() - 12.0, y), Align2::RIGHT_CENTER, detail, FontId::proportional(12.0), p.text_secondary);
                let left = rect.left() + 46.0;
                let mut job = LayoutJob::default();
                match item {
                    Item::Answer { typed, shown, .. } => {
                        job.append(&format!("{typed} ="), 0.0, TextFormat::simple(FontId::proportional(14.0), p.text_secondary));
                        job.append(shown, 6.0, TextFormat::simple(semibold_font(14.0), p.text));
                    }
                    Item::Snippet(snippet) => {
                        let gap = if snippet.abbreviation.is_empty() { 0.0 } else { 10.0 };
                        job.append(&snippet.abbreviation, 0.0, TextFormat::simple(FontId::monospace(13.0), p.text));
                        job.append(&snippet.text, gap, TextFormat::simple(FontId::proportional(14.0), if gap > 0.0 { p.text_secondary } else { p.text }));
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

    /// The file that's marked, beside the list.
    fn preview(&mut self, ui: &mut Ui, rect: Rect, tools: &mut Tools) {
        let p = palette(ui);
        ui.painter().rect_filled(rect, 0.0, p.window);
        ui.painter().vline(rect.left() + 0.5, rect.y_range(), Stroke::new(1.0, p.popup_border));
        let quiet = |ui: &Ui, text: &str| {
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(13.0), p.text_secondary);
        };
        let Some(file) = self.marked_file().cloned() else { return quiet(ui, "No preview") };
        let area = rect.shrink2(vec2(20.0, 16.0));
        let size = (area.width() * ui.ctx().pixels_per_point()).round() as u32;
        let Some(preview) = tools.panel.previews.of(&file.path, size) else { return };

        let line = |ui: &Ui, text: &str, font: FontId, color: Color32| {
            let mut job = LayoutJob::single_section(text.into(), TextFormat::simple(font, color));
            job.wrap = TextWrapping::truncate_at_width(area.width());
            ui.painter().layout_job(job)
        };
        ui.painter().galley(area.left_bottom() - vec2(0.0, 38.0), line(ui, file.name(), semibold_font(13.0), p.text), p.text);
        ui.painter().galley(area.left_bottom() - vec2(0.0, 17.0), line(ui, &preview.about, FontId::proportional(12.0), p.text_secondary), p.text_secondary);
        let body = Rect::from_min_max(area.min, area.max - vec2(0.0, 52.0));
        if let Some(text) = &preview.text {
            let mut inside = ui.new_child(UiBuilder::new().max_rect(body));
            inside.set_clip_rect(body);
            egui::ScrollArea::vertical().id_salt(("preview", &file.path)).auto_shrink([false, false]).show(&mut inside, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(text).monospace().size(12.0).color(p.text)).wrap().selectable(false));
            });
        } else if let Some(picture) = self.picture_of(ui, &file.path, &preview) {
            let natural = picture.size_vec2() / ui.ctx().pixels_per_point();
            let most = if preview.is_icon { vec2(96.0, 96.0) } else { body.size() };
            let fitted = natural * (most.x / natural.x).min(most.y / natural.y).min(1.0);
            ui.painter().image(picture.id(), Rect::from_center_size(body.center(), fitted), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        } else {
            quiet(ui, "No preview");
        }
    }

    fn picture_of(&mut self, ui: &Ui, path: &str, preview: &Preview) -> Option<&TextureHandle> {
        if self.picture.as_ref().is_none_or(|(of, _)| of != path) {
            let texture = ui.ctx().load_texture("preview", preview.picture.clone()?, egui::TextureOptions::LINEAR);
            self.picture = Some((path.into(), texture));
        }
        self.picture.as_ref().map(|(_, texture)| texture)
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

/// As much of the end of a folder as fits: the folder the file is in says more than the drive.
fn end_of(painter: &egui::Painter, folder: &str, width: f32) -> String {
    let fits = |text: &str| painter.layout_no_wrap(text.into(), FontId::proportional(12.0), Color32::WHITE).size().x <= width;
    if fits(folder) {
        return folder.into();
    }
    let ends = folder.match_indices('\\').map(|(i, _)| format!("…{}", &folder[i..]));
    let mut last = String::new();
    for end in ends {
        if fits(&end) {
            return end;
        }
        last = end;
    }
    // One folder with a very long name.
    let mut start: Vec<char> = if last.is_empty() { folder } else { &last }.chars().collect();
    while start.len() > 1 && !fits(&format!("{}…", start.iter().collect::<String>())) {
        start.pop();
    }
    format!("{}…", start.into_iter().collect::<String>())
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
        let can_preview = self.marked_file().is_some();
        let space = can_preview && (self.arrowed || self.previewing);
        let preview = ui.input_mut(|i| {
            let mut pressed = false;
            i.events.retain(|event| match event {
                egui::Event::Key { key: Key::Space, modifiers, pressed: true, repeat, .. } if space && modifiers.is_none() => {
                    pressed |= !repeat;
                    false
                }
                egui::Event::Text(text) if space && text == " " => false,
                // For the search box it would mean to redo.
                egui::Event::Key { key: Key::Y, modifiers, pressed: true, repeat, .. } if modifiers.command_only() => {
                    pressed |= can_preview && !repeat;
                    false
                }
                _ => true,
            });
            pressed
        });
        if preview {
            self.previewing = !self.previewing;
        }
        if enter && !self.enter_down {
            (self.enter_down, self.showing_file) = (true, ui.input(|i| i.modifiers.ctrl));
        }

        let mut picked = false;
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.popup)).show(ui, |ui| {
            let window = ui.max_rect();
            // The rest is the preview's, also while the window is still getting wider or narrower.
            let whole = window.with_max_x(window.right().min(window.left() + SIZE.0));
            let head = Rect::from_min_size(whole.min, vec2(whole.width(), HEAD_H));
            let foot = Rect::from_min_max(pos2(whole.left(), whole.bottom() - FOOT_H), whole.max);
            let body = Rect::from_min_max(head.left_bottom(), foot.right_top());
            self.search_box(ui, head);
            ui.painter().hline(whole.x_range(), head.bottom() - 0.5, Stroke::new(1.0, p.popup_border));

            // The arrows, once it's settled what they move through.
            self.refresh(app.tools, recording);
            if let Some(wait) = self.look_for_files(app.tools) {
                ui.ctx().request_repaint_after(wait);
            }
            let shown = std::mem::take(&mut self.shown);
            let columns = if self.tool.is_some() { COLUMNS } else { 1 };
            for key in [Key::ArrowDown, Key::ArrowUp, Key::ArrowLeft, Key::ArrowRight] {
                if ui.input(|i| i.key_pressed(key)) {
                    self.at = step(self.at, shown.len(), columns, key);
                    (self.reveal, self.moved, self.arrowed) = (true, true, true);
                }
            }
            self.at = self.at.min(shown.len().saturating_sub(1));

            let mut inside = ui.new_child(UiBuilder::new().max_rect(body));
            inside.set_clip_rect(body);
            picked = if self.tool.is_some() { self.tiles(&mut inside, &shown) } else { self.list(&mut inside, &shown, app.tools) };
            let chosen = shown.get(self.at).cloned();
            self.shown = shown;
            self.tool_row(ui, foot, &tools);
            if window.width() > whole.width() + 1.0 {
                self.preview(ui, window.with_min_x(whole.right()), app.tools);
            }
            ui.painter().rect_stroke(window, 8.0, Stroke::new(1.0, p.popup_border), StrokeKind::Inside);

            let entered = let_go && std::mem::take(&mut self.enter_down);
            if (picked || entered) && let Some(item) = chosen {
                let answer = match item.path().filter(|_| entered && self.showing_file) {
                    Some(path) => Answer::Show { name: item.name(), path },
                    None => Answer::Choose(item),
                };
                self.answer(app.events, Some(answer), true);
            }
        });
        if esc {
            // The preview goes, then back to how it opened, then closed.
            if self.previewing {
                self.previewing = false;
                ui.ctx().request_repaint();
            } else if self.tool.is_some() || !self.query.is_empty() {
                self.show_tool(None);
                ui.ctx().request_repaint();
            } else {
                self.answer(app.events, None, true);
            }
        }
        if self.previewing != self.widened {
            self.widened = self.previewing;
            app.events.push(ShellEvent::PanelPreview(self.previewing));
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
        self.picture = None;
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

    /// Without files, snippets or clips.
    fn listed(typed: &str, things: &Things, used: &Used, web: WebSearch) -> Vec<Item> {
        rows(typed, &Sources { things, opened: &[], texts: &Default::default(), search_clips: false, web }, used)
    }

    fn names(l: &Launcher) -> Vec<String> {
        l.shown.iter().map(Item::name).collect()
    }

    fn file(name: &str) -> PanelFile {
        PanelFile::new(format!(r"D:\Work\{name}"))
    }

    /// Types `query` into a panel, and has the index answer if it would be asked.
    fn typing(l: &mut Launcher, t: &mut Tools, query: &str) {
        (l.query, l.at, l.stale) = (query.into(), 0, true);
        l.refresh(t, None);
    }

    fn pause(l: &mut Launcher, t: &mut Tools) {
        l.look_at = l.look_at.map(|_| Instant::now());
        l.look_for_files(t);
        l.refresh(t, None);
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
        let find = |typed| chosen(&listed(typed, &all, &Used::default(), WebSearch::Google));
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
        let find = |typed: &str, keys: &[&str]| -> Vec<String> { listed(typed, &all, &used(keys), WebSearch::DuckDuckGo).iter().map(Item::name).collect() };
        let web = |text: &str| format!("Search DuckDuckGo for “{text}”");
        assert_eq!(find("calc", &[]), ["Calculator".to_string(), web("calc")], "an app");
        assert_eq!(find("me", &[])[0], "Microsoft Edge", "by its initials");
        assert_eq!(find("cmd", &[])[0], "Command Prompt", "by its program");
        assert_eq!(find("zzz", &[]), [web("zzz")], "the web when there's nothing else, so Enter searches it");
        assert_eq!(find(" what is  this ", &[]), [web("what is  this")]);
        assert_eq!(find("github.com", &[]), ["Open github.com"], "an address");
        assert_eq!(find("2+3", &[]), ["5".to_string(), web("2+3")], "a sum");
        assert_eq!(find("10 kg in lb", &[])[0], "22.0462 lb", "a conversion");
        assert!(matches!(&listed("1000*1000", &all, &Used::default(), WebSearch::Google)[0], Item::Answer { copied, .. } if copied == "1000000"));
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
        assert_eq!(names(&l), ["Search Google for “calc”", "Search clips for “calc”"]);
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

    fn with_invoices(name: &str) -> Tools {
        use crate::panel::files::FileList;
        let mut t = tools(name, DrawerSettings { clipmark: false, ..Default::default() });
        let found = (1..10).map(|i| file(&format!("Invoice {i}.pdf"))).collect();
        t.panel.files = FileList::only(found, vec![file("Budget.xlsx"), file("Old invoice.pdf"), file("Invoice 7.pdf")], None);
        t
    }

    #[test]
    fn files_come_in_below_what_is_there() {
        let web = Item::Search("inv".into(), WebSearch::Google);
        let invoices: Vec<PanelFile> = (1..10).map(|i| file(&format!("Invoice {i}.pdf"))).collect();
        assert_eq!(adding(vec![invoices[0].clone()], vec![web.clone()]), [Item::File(invoices[0].clone()), web.clone()], "before the web");
        let there = vec![Item::App(sample("Terminal")), Item::File(invoices[4].clone()), web, Item::SearchClips("inv".into())];
        let all: Vec<String> = adding(invoices, there.clone()).iter().map(Item::name).collect();
        assert_eq!(all[1..7], ["5", "1", "2", "3", "4", "6"].map(|i| format!("Invoice {i}.pdf")), "once each, six at most, those there first");
        assert_eq!((all.len(), all[7].as_str(), all[8].as_str()), (9, "Search Google for “inv”", "Search clips for “inv”"));
        assert_eq!(adding(Vec::new(), there.clone()), there);
    }

    #[test]
    fn files_opened_before_are_there_at_once() {
        let mut t = with_invoices("files");
        let mut l = Launcher::default();
        typing(&mut l, &mut t, "in");
        assert_eq!(names(&l)[l.shown.len() - 3..], ["Invoice 7.pdf", "Old invoice.pdf", "Search Google for “in”"], "from two letters");
        assert!(l.look_at.is_none(), "the index isn't asked about two letters");
        typing(&mut l, &mut t, "invoice");
        assert!(l.look_for_files(&mut t).is_some() && l.looking_for.is_none(), "not before typing pauses");
        pause(&mut l, &mut t);
        assert_eq!(names(&l), ["Invoice 7.pdf", "Old invoice.pdf", "Invoice 1.pdf", "Invoice 2.pdf", "Invoice 3.pdf", "Invoice 4.pdf", "Search Google for “invoice”"]);
        assert_eq!(l.at, 0, "the first row stays marked while the person didn't move");

        typing(&mut l, &mut t, "invoice ");
        (l.at, l.moved) = (2, true);
        pause(&mut l, &mut t);
        assert_eq!((l.at, l.shown.len()), (6, 7), "the row the person moved to stays marked");

        typing(&mut l, &mut t, "invoice");
        l.enter_down = true;
        let before = l.shown.clone();
        pause(&mut l, &mut t);
        assert_eq!(l.shown, before, "nothing moves while Enter is down");
        l.enter_down = false;

        typing(&mut l, &mut t, "2+3");
        assert!(l.look_at.is_none() && l.marked_file().is_none(), "a sum isn't looked for");
        t.panel.used.note(&file("Old invoice.pdf").key(), now());
        typing(&mut l, &mut t, "");
        assert!(l.shown.iter().all(|item| feature(item).is_some()) && !l.has_recent, "files aren't in the first list, though one was used");
        typing(&mut l, &mut t, "invoi");
        assert_eq!(names(&l)[0], "Invoice 7.pdf", "a better match first");
        t.settings.panel_files = false;
        typing(&mut l, &mut t, "invoice");
        assert_eq!((l.shown.len(), l.look_at), (1, None), "switched off");
    }

    #[test]
    fn an_address_stays_first() {
        use crate::panel::files::FileList;
        let mut t = tools("address", Default::default());
        t.panel.files = FileList::only(vec![file("github.com copy.html")], vec![file("github.com.html")], None);
        let mut l = Launcher::default();
        typing(&mut l, &mut t, "github.com");
        pause(&mut l, &mut t);
        assert_eq!(names(&l), ["Open github.com", "github.com.html", "github.com copy.html", "Search clips for “github.com”"]);
    }

    #[test]
    fn a_preview_ends_when_no_file_is_marked() {
        let mut t = with_invoices("preview");
        let mut l = Launcher::default();
        typing(&mut l, &mut t, "invoice");
        l.previewing = true;
        typing(&mut l, &mut t, "invoice 7");
        assert!(l.previewing && l.marked_file() == Some(&file("Invoice 7.pdf")), "it goes on with the next file");
        typing(&mut l, &mut t, "zzz");
        assert!(!l.previewing);
    }

    /// Draws the panel once, as its window would, with these keys pressed. What it asked for.
    fn frame(l: &mut Launcher, t: &mut Tools, ctx: &egui::Context, mut events: Vec<egui::Event>) -> Vec<ShellEvent> {
        let mut asked = Vec::new();
        let wide = SIZE.0 + if l.widened { PREVIEW_W } else { 0.0 };
        let modifiers = events.iter().find_map(|e| if let egui::Event::Key { modifiers, .. } = e { Some(*modifiers) } else { None }).unwrap_or_default();
        events.insert(0, egui::Event::ModifiersChanged(modifiers));
        // Let go at once, but for Enter: what's held repeats.
        for event in events.clone() {
            if let egui::Event::Key { key, pressed: true, modifiers, .. } = event
                && key != Key::Enter
            {
                events.push(egui::Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers });
            }
        }
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(wide, SIZE.1))), events, focused: true, ..Default::default() };
        ctx.run_ui(input, |ui| l.ui(ui, &mut DrawerCtx { window: winit::window::WindowId::dummy(), tools: t, events: &mut asked })).textures_delta.clear();
        asked
    }

    fn press(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }

    #[test]
    fn the_keys_of_the_preview() {
        let mut t = with_invoices("keys");
        let ctx = egui::Context::default();
        drawer_shell::theme::install(&ctx);
        let mut l = Launcher::default();
        let l = &mut l;
        let space = || vec![press(Key::Space, Modifiers::NONE), egui::Event::Text(" ".into())];
        let widened = |asked: &[ShellEvent]| asked.iter().filter_map(|e| if let ShellEvent::PanelPreview(on) = e { Some(*on) } else { None }).collect::<Vec<_>>();
        frame(l, &mut t, &ctx, vec![]);
        frame(l, &mut t, &ctx, vec![egui::Event::Text("invoice".into())]);
        assert_eq!((l.query.as_str(), l.marked_file()), ("invoice", Some(&file("Invoice 7.pdf"))));
        frame(l, &mut t, &ctx, space());
        assert_eq!((l.query.as_str(), l.previewing), ("invoice ", false), "Space is typed after typing");
        let asked = frame(l, &mut t, &ctx, vec![press(Key::Y, Modifiers::COMMAND | Modifiers::CTRL)]);
        assert!(l.previewing && widened(&asked) == [true] && l.query == "invoice ", "Ctrl+Y previews");
        let asked = frame(l, &mut t, &ctx, vec![press(Key::Escape, Modifiers::NONE)]);
        assert!(!l.previewing && widened(&asked) == [false] && l.query == "invoice ", "Esc closes the preview first");
        frame(l, &mut t, &ctx, vec![press(Key::ArrowDown, Modifiers::NONE)]);
        let asked = frame(l, &mut t, &ctx, space());
        assert!(l.previewing && widened(&asked) == [true] && l.query == "invoice ", "Space does after an arrow");
        frame(l, &mut t, &ctx, vec![press(Key::ArrowUp, Modifiers::NONE)]);
        assert!(l.previewing && l.marked_file() == Some(&file("Invoice 7.pdf")), "the arrows go on");
        frame(l, &mut t, &ctx, space());
        assert!(!l.previewing);
        let let_go = egui::Event::Key { key: Key::Enter, physical_key: None, pressed: false, repeat: false, modifiers: Modifiers::CTRL };
        frame(l, &mut t, &ctx, vec![press(Key::Enter, Modifiers::COMMAND | Modifiers::CTRL)]);
        let asked = frame(l, &mut t, &ctx, vec![let_go]);
        let shown = asked.iter().any(|e| matches!(e, ShellEvent::LauncherDone { answer: Some(a), .. } if matches!(&**a, Answer::Show { name, .. } if name == "Invoice 7.pdf")));
        assert!(shown, "Ctrl+Enter shows it in its folder: {asked:?}");
    }

    #[test]
    fn snippets_and_clips_among_the_rest() {
        use crate::panel::texts::{Sources as Texts, tests::{clip, library}};
        let both = || Texts::new(Some(&library()), Some(&[clip(1, "Reply by Friday"), clip(2, "github.com/cch340")])).prepare();
        let mut t = tools("texts", DrawerSettings { panel_clips: true, ..Default::default() });
        t.panel.files = crate::panel::files::FileList::only(vec![file("Reply.pdf")], Vec::new(), None);
        t.panel.texts.set(both());
        let mut l = Launcher::default();
        let kinds = |l: &Launcher| -> Vec<&str> {
            let kind = |item: &Item| match item {
                Item::Snippet(_) => "snippet",
                Item::Clip(_) => "clip",
                Item::File(_) => "file",
                Item::Search(..) => "web",
                Item::SearchClips(_) => "search clips",
                Item::Open { .. } => "open",
                Item::Answer { .. } => "answer",
                Item::App(_) | Item::Feature(_) => "thing",
            };
            l.shown.iter().map(kind).collect()
        };
        typing(&mut l, &mut t, "r");
        assert!(!kinds(&l).contains(&"snippet") && !kinds(&l).contains(&"clip"), "not from one letter");
        typing(&mut l, &mut t, "reply");
        assert_eq!(kinds(&l), ["snippet", "snippet", "clip", "web"]);
        assert_eq!(names(&l)[0], ";reply  Hi {ask:Name}, thanks for writing.");
        assert!(l.shown[0].key().is_none() && l.shown[2].key().is_none(), "what's in them isn't kept as used");
        pause(&mut l, &mut t);
        assert_eq!(kinds(&l), ["snippet", "snippet", "clip", "file", "web"], "files go below them");
        typing(&mut l, &mut t, "re");
        let (thing, text) = (kinds(&l).iter().rposition(|k| *k == "thing"), kinds(&l).iter().position(|k| *k == "snippet"));
        assert!(thing < text, "below the apps and features");
        typing(&mut l, &mut t, "github.com");
        assert_eq!(kinds(&l), ["open", "clip"], "and below an address");

        // Their texts may come after the first letters.
        t.panel.texts.set(Default::default());
        typing(&mut l, &mut t, "reply");
        assert_eq!(kinds(&l), ["web"]);
        t.panel.texts.set(both());
        l.enter_down = true;
        l.refresh(&t, None);
        assert_eq!(kinds(&l), ["web"], "nothing moves while Enter is down");
        l.enter_down = false;
        t.panel.texts.set(both());
        l.refresh(&t, None);
        assert_eq!(kinds(&l)[0], "snippet", "looked for again");

        // While clips aren't listed, the history is a row away.
        t.settings.panel_clips = false;
        t.panel.texts.set(Default::default());
        typing(&mut l, &mut t, "reply");
        assert_eq!(names(&l), ["Search Google for “reply”", "Search clips for “reply”"], "after the web, so that Enter still means that");
        for not in ["r", "2+3"] {
            typing(&mut l, &mut t, not);
            assert!(!kinds(&l).contains(&"search clips"), "{not}");
        }
        t.settings.clipmark = false;
        typing(&mut l, &mut t, "reply");
        assert_eq!(kinds(&l), ["web"], "nor when Clipmark is off");
    }

    #[test]
    fn it_stays_out_of_captures_with_clips_in_it() {
        let mut t = tools("hidden", DrawerSettings { panel_clips: true, ..Default::default() });
        t.clipmark.settings_mut().hide_from_capture = true;
        assert!(t.panel_hides_clips());
        t.settings.panel_clips = false;
        assert!(!t.panel_hides_clips(), "no clips in it");
        t.settings.panel_clips = true;
        t.clipmark.settings_mut().hide_from_capture = false;
        assert!(!t.panel_hides_clips(), "as Clipmark's history");
    }
}
