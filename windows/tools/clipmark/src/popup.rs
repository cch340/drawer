//! The history popup, in two panes. On the left: the search box, the filter chips, a row of
//! chips for the collections of table rows from Cropmark, and the matching clips (grouped into
//! Pinned, Today, Yesterday and Earlier while nothing is typed). On the right: the selected
//! clip, large, with where it came from, buttons for what can be done with it, and the keys.
//!
//! The search box has the focus, so typing searches at once. Keys:
//! - Up/Down, Page Up/Page Down: move the selection
//! - Tab, Shift+Tab: the next or previous filter (All, Text, Images, Files, Links, Pinned, then
//!   each collection)
//! - In a collection: Alt+Up/Alt+Down move the row
//! - On a collection's row (in a collection, or found by a search from All): Ctrl+Enter pastes
//!   in order from it
//! - Enter: paste (with formatting, if it was copied with some); Shift+Enter: paste as plain text
//! - Ctrl+1 to Ctrl+9: paste that row
//! - Ctrl+E: edit (text in place; an image in Cropmark's editor); Ctrl+S saves, Esc cancels
//! - Ctrl+P: pin or unpin; Shift+Delete: delete
//! - Esc: close
//!
//! The history never lists collection rows, but words typed in All find them too, ranked with
//! the history's matches by how well they match.
//! Choosing a collection's chip lists its rows, and right-clicking the chip offers Paste in
//! order and Delete. Clicking a row selects it; double-clicking pastes it. The popup hides when
//! it loses focus.

use crate::events::ClipEvent;
use crate::host::{ClipCtx, Clipmark, UiWindow};
use crate::model::{Clip, Kind, TextKind, age, now_ms};
use crate::search::{Query, search};
use drawer_shell::style::{Palette, accent_soft, palette, palette_for};
use drawer_shell::theme::accent;
use drawer_shell::widgets::{chip, icon_font, keycap};
use egui::{Align2, Color32, FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2, pos2, vec2};
use std::collections::HashMap;
use winit::event::WindowEvent;

/// The popup's size in points.
pub const SIZE: (f32, f32) = (920.0, 620.0);
/// The list pane's width; the preview pane takes the rest.
const LIST_W: f32 = 380.0;
const ROW_H: f32 = 40.0;
/// Rows under the Images filter and in a collection: room for a wide thumbnail.
const IMAGE_ROW_H: f32 = 56.0;
const HEADER_H: f32 = 28.0;
const FOOTER_H: f32 = 28.0;
/// The largest side of a preview image's texture (a tall capture is shown scaled down).
const PREVIEW_MAX: u32 = 2048;
/// Rows a Page Up or Page Down moves.
const PAGE: usize = 8;

mod glyph {
    pub const SEARCH: char = '\u{E721}';
    pub const PIN: char = '\u{E718}';
    pub const TEXT: char = '\u{E8D2}';
    pub const LINK: char = '\u{E71B}';
    pub const MAIL: char = '\u{E715}';
    pub const COLOR: char = '\u{E790}';
    pub const PATH: char = '\u{E8B7}';
    pub const FILES: char = '\u{E8A5}';
    pub const IMAGE: char = '\u{EB9F}';
    pub const ROWS: char = '\u{E8A9}';
    pub const EDIT: char = '\u{E70F}';
    pub const DELETE: char = '\u{E74D}';
    pub const PASTE: char = '\u{E77F}';
    pub const SAVE: char = '\u{E74E}';
}

/// The filter chips under the search box. Each adds a `type:` or `is:` term to the search,
/// or shows one collection of table rows (in their order).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Text,
    Images,
    Files,
    Links,
    Pinned,
    Collection(i64),
}

impl Filter {
    pub const ALL: [Filter; 6] = [Filter::All, Filter::Text, Filter::Images, Filter::Files, Filter::Links, Filter::Pinned];

    pub fn title(self) -> &'static str {
        match self {
            Filter::Collection(_) => "Collection",
            Filter::All => "All",
            Filter::Text => "Text",
            Filter::Images => "Images",
            Filter::Files => "Files",
            Filter::Links => "Links",
            Filter::Pinned => "Pinned",
        }
    }

    /// The search term it stands for.
    pub fn term(self) -> &'static str {
        match self {
            Filter::All | Filter::Collection(_) => "",
            Filter::Text => "type:text",
            Filter::Images => "type:image",
            Filter::Files => "type:file",
            Filter::Links => "type:link",
            Filter::Pinned => "is:pinned",
        }
    }

    /// The next (`by` 1) or previous (`by` -1) filter in `list`, wrapping around.
    pub fn step(self, by: isize, list: &[Filter]) -> Filter {
        let i = list.iter().position(|f| *f == self).unwrap_or(0) as isize;
        list[(i + by).rem_euclid(list.len().max(1) as isize) as usize]
    }
}

/// The group a clip is listed under while nothing is typed: pinned ones first, then by the
/// local day it was last copied or pasted. `today` is when the local day began (ms).
pub fn group(clip: &Clip, today: i64) -> &'static str {
    if clip.pinned {
        "Pinned"
    } else if clip.used >= today {
        "Today"
    } else if clip.used >= today - 86_400_000 {
        "Yesterday"
    } else {
        "Earlier"
    }
}

/// When the local day began, in Unix milliseconds.
fn local_day_start(now: i64) -> i64 {
    let t = drawer_win::files::LocalTime::now();
    now - ((t.hour as i64 * 60 + t.minute as i64) * 60 + t.second as i64) * 1000
}

/// One line of the list: a group's heading or a clip (its position in `matches`).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Header(&'static str),
    Row(usize),
}

pub struct Popup {
    query: String,
    /// Text searched for as it is while the search box still has it: selected text may look like
    /// a filter (`type:image`).
    literal: Option<String>,
    /// Select what's in the search box, so that typing replaces it.
    select_query: bool,
    filter: Filter,
    /// Indices into `Shared::clips` that match the search, best first.
    matches: Vec<usize>,
    /// What `matches` was computed for: the search and the list's revision.
    matched: Option<(String, u64)>,
    /// The list, with group headings, and where each line starts (points from the top).
    items: Vec<(Item, f32, f32)>,
    /// Position in `matches`.
    selected: usize,
    /// The selected clip's id: a reload can reorder the list, so the selection follows the clip.
    selected_id: Option<i64>,
    /// Keep the selected row in view on the next frame.
    reveal: bool,
    scroll_offset: f32,
    view_height: f32,
    thumbs: HashMap<i64, Option<TextureHandle>>,
    /// The last frame's theme, for the color behind the first frame.
    dark: bool,
    /// The collections (id, name, rows), as of this frame.
    collections: Vec<(i64, String, usize)>,
    /// Save as snippet is offered (Typemark is on).
    snippets: bool,
    /// The selected image, larger than its thumbnail, for the preview pane.
    previews: HashMap<i64, Option<TextureHandle>>,
    /// Text being edited: the clip's id and the text so far.
    editing: Option<(i64, String)>,
    /// The editor should take the focus on the next frame.
    focus_editor: bool,
    /// Start editing the selected clip on the next frame (the harness, `--edit`).
    edit_soon: bool,
}

impl Default for Popup {
    fn default() -> Self {
        Self::new()
    }
}

impl Popup {
    pub fn new() -> Popup {
        Popup {
            query: String::new(),
            literal: None,
            select_query: false,
            filter: Filter::All,
            matches: Vec::new(),
            matched: None,
            items: Vec::new(),
            selected: 0,
            selected_id: None,
            reveal: true,
            scroll_offset: 0.0,
            view_height: 0.0,
            thumbs: HashMap::new(),
            dark: drawer_shell::theme::dark_mode(),
            collections: Vec::new(),
            snippets: false,
            previews: HashMap::new(),
            editing: None,
            focus_editor: false,
            edit_soon: false,
        }
    }

    /// Back to an empty search, all clips, the first one selected (each time it's shown).
    pub fn reset(&mut self) {
        self.query.clear();
        self.literal = None;
        self.select_query = false;
        self.filter = Filter::All;
        self.matched = None;
        self.selected = 0;
        self.selected_id = None;
        self.scroll_offset = 0.0;
        self.reveal = true;
        self.editing = None;
        self.previews.clear();
    }

    /// Starts editing the selected clip: text here, an image in Cropmark's editor. Files can't
    /// be edited.
    fn start_edit(&mut self, clip: &Clip, events: &mut Vec<ClipEvent>) {
        match clip.kind {
            Kind::Text => {
                self.editing = Some((clip.id, clip.text.clone()));
                self.focus_editor = true;
            }
            Kind::Image => events.push(ClipEvent::EditImage(clip.id)),
            Kind::Files => {}
        }
    }

    /// Saves the text being edited (an empty text isn't saved).
    fn save_edit(&mut self, events: &mut Vec<ClipEvent>) {
        if let Some((id, text)) = self.editing.take()
            && !text.trim().is_empty()
        {
            events.push(ClipEvent::EditText { id, text });
        }
    }

    /// Starts with this search (the harness).
    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
    }

    /// Searches for text selected in another app, none of it taken as a filter.
    pub fn search_for(&mut self, text: &str) {
        self.query = text.to_string();
        self.literal = Some(text.to_string());
        self.select_query = true;
    }

    /// The search, from the box and the filter.
    fn parsed(&self, fuzzy: bool) -> Query {
        let mut query = Query::parse(&self.search_text());
        if self.literal.as_deref() == Some(&self.query) {
            query = Query::parse(self.filter.term());
            query.words.extend(self.query.split_whitespace().map(str::to_lowercase));
        }
        Query { fuzzy, ..query }
    }

    /// Opens editing the selected clip (the harness).
    pub fn edit_soon(&mut self) {
        self.edit_soon = true;
    }

    /// Starts with this filter (the harness).
    pub fn set_filter(&mut self, filter: Filter) {
        self.filter = filter;
    }

    /// What's searched: the typed words and the filter's term.
    fn search_text(&self) -> String {
        format!("{} {}", self.query.trim(), self.filter.term()).trim().to_string()
    }

    /// Every filter, in chip order: the built-in ones, then each collection.
    fn filters(&self) -> Vec<Filter> {
        Filter::ALL.into_iter().chain(self.collections.iter().map(|(id, _, _)| Filter::Collection(*id))).collect()
    }

    fn collection_name(&self, id: i64) -> &str {
        self.collections.iter().find(|(c, _, _)| *c == id).map_or("", |(_, n, _)| n.as_str())
    }

    fn in_collection(&self) -> Option<i64> {
        match self.filter {
            Filter::Collection(id) => Some(id),
            _ => None,
        }
    }

    /// Rows with wide thumbnails: images, and table rows (wide and short).
    fn wide(&self) -> bool {
        self.filter == Filter::Images || self.in_collection().is_some()
    }

    fn row_height(&self) -> f32 {
        if self.wide() { IMAGE_ROW_H } else { ROW_H }
    }

    fn selected_clip<'c>(&self, clips: &'c [Clip]) -> Option<&'c Clip> {
        self.matches.get(self.selected).and_then(|i| clips.get(*i))
    }

    fn rematch(&mut self, clips: &[Clip], revision: u64, fuzzy: bool) {
        let query = self.parsed(fuzzy);
        let key = format!("{:?}|{query:?}|{}", self.filter, self.query.trim());
        if self.matched.as_ref().is_some_and(|(q, r)| *q == key && *r == revision) {
            return;
        }
        let query_changed = self.matched.as_ref().is_none_or(|(q, _)| *q != key);
        let found = search(clips, &query);
        // A collection lists its rows in order. The history doesn't list collection rows, but
        // words searched in All find them too, ranked with the history's matches by how well
        // they match (on an equal match, the history comes first: it's listed first).
        let typed = !self.query.trim().is_empty();
        let only = self.in_collection();
        let everywhere = self.filter == Filter::All && !query.words.is_empty();
        let mut matches: Vec<usize> = found.into_iter().filter(|i| everywhere || clips[*i].collection == only).collect();
        if only.is_some() && !typed {
            matches.sort_by_key(|i| clips[*i].position);
        }
        self.matches = matches;
        let text = key;
        self.matched = Some((text, revision));
        // A new search starts at the best match (the newest unpinned clip while nothing is
        // typed); a reload keeps the same clip selected.
        let start = self.start_row(clips);
        self.selected = match self.selected_id {
            Some(id) if !query_changed => self.matches.iter().position(|i| clips[*i].id == id).unwrap_or(start),
            _ => start,
        };
        self.selected_id = self.selected_clip(clips).map(|c| c.id);
        self.items = self.lay_out(clips, local_day_start(now_ms()));
        self.reveal = true;
    }

    /// The row selected when the list opens or the search changes. Pinned clips are listed
    /// first, but what's wanted is usually the latest copy, so while nothing is typed the first
    /// unpinned clip is selected (the first row when every clip is pinned, or in a collection).
    fn start_row(&self, clips: &[Clip]) -> usize {
        if !self.query.trim().is_empty() || self.in_collection().is_some() {
            return 0;
        }
        self.matches.iter().position(|i| !clips[*i].pinned).unwrap_or(0)
    }

    /// The lines of the list: with a heading before each group while nothing is typed (a
    /// search lists by how well clips match, so groups would cut it up).
    fn lay_out(&self, clips: &[Clip], today: i64) -> Vec<(Item, f32, f32)> {
        let grouped = self.query.trim().is_empty() && self.in_collection().is_none();
        let row_h = self.row_height();
        let mut items = Vec::with_capacity(self.matches.len() + 4);
        let mut y = 0.0;
        let mut last = None;
        for (pos, index) in self.matches.iter().enumerate() {
            if grouped {
                let g = group(&clips[*index], today);
                if last != Some(g) {
                    items.push((Item::Header(g), y, HEADER_H));
                    y += HEADER_H;
                    last = Some(g);
                }
            }
            items.push((Item::Row(pos), y, row_h));
            y += row_h;
        }
        items
    }

    /// Selects row `row` of the matches.
    fn select(&mut self, row: usize, clips: &[Clip]) {
        self.selected = row.min(self.matches.len().saturating_sub(1));
        self.selected_id = self.selected_clip(clips).map(|c| c.id);
        self.reveal = true;
    }

    fn move_selection(&mut self, by: isize, clips: &[Clip]) {
        if self.matches.is_empty() {
            return;
        }
        let last = self.matches.len() as isize - 1;
        self.select((self.selected as isize + by).clamp(0, last) as usize, clips);
    }

    /// Handles the popup's keys. Runs before the search box sees them.
    fn keys(&mut self, ctx: &egui::Context, clips: &[Clip], events: &mut Vec<ClipEvent>) {
        let consume = |mods: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(mods, key));
        // While text is edited, the keys are the editor's, but for saving and cancelling.
        if self.editing.is_some() {
            if consume(Modifiers::NONE, Key::Escape) {
                self.editing = None;
            } else if consume(Modifiers::CTRL, Key::S) || consume(Modifiers::CTRL, Key::Enter) {
                self.save_edit(events);
            }
            return;
        }
        if consume(Modifiers::CTRL, Key::E)
            && let Some(clip) = self.selected_clip(clips).cloned()
        {
            self.start_edit(&clip, events);
            return;
        }
        if consume(Modifiers::NONE, Key::Escape) {
            events.push(ClipEvent::HidePopup { refocus: true });
            return;
        }
        // Alt+Up/Alt+Down first: egui's plain Up and Down also match with Alt held. They move
        // a row in a collection, and do nothing elsewhere (a row found from All doesn't have
        // its neighbours listed).
        let by = if consume(Modifiers::ALT, Key::ArrowUp) {
            Some(-1)
        } else if consume(Modifiers::ALT, Key::ArrowDown) {
            Some(1)
        } else {
            None
        };
        if let Some(by) = by
            && self.in_collection().is_some()
            && let Some(clip) = self.selected_clip(clips)
        {
            events.push(ClipEvent::MoveInCollection { id: clip.id, by });
        }
        if consume(Modifiers::NONE, Key::ArrowDown) {
            self.move_selection(1, clips);
        }
        if consume(Modifiers::NONE, Key::ArrowUp) {
            self.move_selection(-1, clips);
        }
        if consume(Modifiers::NONE, Key::PageDown) {
            self.move_selection(PAGE as isize, clips);
        }
        if consume(Modifiers::NONE, Key::PageUp) {
            self.move_selection(-(PAGE as isize), clips);
        }
        let filters = self.filters();
        if consume(Modifiers::SHIFT, Key::Tab) {
            self.filter = self.filter.step(-1, &filters);
        } else if consume(Modifiers::NONE, Key::Tab) {
            self.filter = self.filter.step(1, &filters);
        }
        // On any collection's row: paste in order from it.
        if let Some(clip) = self.selected_clip(clips)
            && clip.collection.is_some()
        {
            let id = clip.id;
            if consume(Modifiers::CTRL, Key::Enter) {
                events.push(ClipEvent::StartQueue { from: id });
                return;
            }
        }
        // Shift+Enter first: a plain Enter pattern also matches with Shift held.
        let plain = consume(Modifiers::SHIFT, Key::Enter);
        if (plain || consume(Modifiers::NONE, Key::Enter))
            && let Some(clip) = self.selected_clip(clips)
        {
            events.push(ClipEvent::Paste { id: clip.id, plain });
        }
        const DIGITS: [Key; 9] = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (n, key) in DIGITS.into_iter().enumerate() {
            if consume(Modifiers::CTRL, key)
                && let Some(clip) = self.matches.get(n).and_then(|i| clips.get(*i))
            {
                events.push(ClipEvent::Paste { id: clip.id, plain: false });
            }
        }
        // Collection rows can't be pinned.
        if consume(Modifiers::CTRL, Key::P)
            && let Some(clip) = self.selected_clip(clips).filter(|c| c.collection.is_none())
        {
            events.push(ClipEvent::SetPinned(clip.id, !clip.pinned));
        }
        if consume(Modifiers::SHIFT, Key::Delete)
            && let Some(clip) = self.selected_clip(clips)
        {
            events.push(ClipEvent::Delete(clip.id));
        }
    }

    /// The thumbnail texture for image clip `id`, loaded once.
    fn thumb(&mut self, ctx: &egui::Context, store: &crate::store::Store, id: i64) -> Option<TextureHandle> {
        self.thumbs
            .entry(id)
            .or_insert_with(|| {
                let png = store.thumb_png(id)?;
                let img = image::load_from_memory(&png).ok()?.to_rgba8();
                let color = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                Some(ctx.load_texture(format!("thumb {id}"), color, egui::TextureOptions::LINEAR))
            })
            .clone()
    }

    /// Image clip `id` for the preview pane: the whole picture, scaled down to `PREVIEW_MAX`
    /// at most. Only the last few are kept.
    fn preview_image(&mut self, ctx: &egui::Context, store: &crate::store::Store, id: i64) -> Option<TextureHandle> {
        if !self.previews.contains_key(&id) && self.previews.len() >= 6 {
            self.previews.clear();
        }
        self.previews
            .entry(id)
            .or_insert_with(|| {
                let png = store.image_png(id)?;
                let mut img = image::load_from_memory(&png).ok()?.to_rgba8();
                let (w, h) = img.dimensions();
                if w.max(h) > PREVIEW_MAX {
                    let scale = PREVIEW_MAX as f32 / w.max(h) as f32;
                    img = image::imageops::thumbnail(&img, ((w as f32 * scale) as u32).max(1), ((h as f32 * scale) as u32).max(1));
                }
                let color = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
                Some(ctx.load_texture(format!("preview {id}"), color, egui::TextureOptions::LINEAR))
            })
            .clone()
    }
}

pub fn glyph_for(clip: &Clip) -> char {
    match clip.kind {
        Kind::Image => glyph::IMAGE,
        Kind::Files => glyph::FILES,
        Kind::Text => match clip.text_kind() {
            TextKind::Link => glyph::LINK,
            TextKind::Email => glyph::MAIL,
            TextKind::Color(_) => glyph::COLOR,
            TextKind::Path => glyph::PATH,
            TextKind::Plain => glyph::TEXT,
        },
    }
}

/// Text laid out on one line, cut with "…" to fit `width`.
fn one_line(painter: &egui::Painter, text: &str, font: FontId, color: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::single_section(text.to_string(), egui::TextFormat::simple(font, color));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    painter.layout_job(job)
}

/// The largest size with `size`'s shape that fits in `bounds`, never enlarged.
fn fit(size: Vec2, bounds: Vec2) -> Vec2 {
    let scale = (bounds.x / size.x).min(bounds.y / size.y).min(1.0);
    size * scale
}

/// The part of an image of `size` that fills a box of `bounds`' shape, centered (texture
/// coordinates, 0–1): a cover fit.
fn cover_uv(size: Vec2, bounds: Vec2) -> Rect {
    let (image, frame) = (size.x / size.y.max(1.0), bounds.x / bounds.y.max(1.0));
    if image > frame {
        let w = frame / image;
        Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = image / frame;
        Rect::from_min_max(pos2(0.0, (1.0 - h) / 2.0), pos2(1.0, (1.0 + h) / 2.0))
    }
}

impl UiWindow<Clipmark> for Popup {
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut ClipCtx<'_>) {
        let ctx = ui.ctx().clone();
        self.dark = ui.visuals().dark_mode;
        self.collections = app.shared.collections.iter().map(|c| (c.id, c.name.clone(), c.rows)).collect();
        self.snippets = app.shared.snippets;
        if let Filter::Collection(id) = self.filter
            && !self.collections.iter().any(|(c, _, _)| *c == id)
        {
            self.filter = Filter::All;
        }
        self.keys(&ctx, &app.shared.clips, app.events);
        let revision = app.shared.revision;
        self.rematch(&app.shared.clips, revision, app.shared.settings.fuzzy_search);
        if std::mem::take(&mut self.edit_soon)
            && let Some(clip) = self.selected_clip(&app.shared.clips).cloned()
        {
            self.start_edit(&clip, app.events);
        }
        // Editing follows the selection: choosing another clip drops the edit.
        if self.editing.as_ref().is_some_and(|(id, _)| Some(*id) != self.selected_id) {
            self.editing = None;
        }

        let p = palette(ui);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.popup)).show(ui, |ui| {
            let full = ui.max_rect();
            let left = Rect::from_min_max(full.min, pos2(full.left() + LIST_W, full.bottom()));
            let right = Rect::from_min_max(pos2(left.right(), full.top()), full.max);
            ui.painter().rect_filled(right, 0.0, p.card);
            ui.painter().line_segment([left.right_top(), left.right_bottom()], Stroke::new(1.0, p.card_border));
            ui.scope_builder(egui::UiBuilder::new().max_rect(left.shrink(12.0)), |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                self.search_box(ui, p, app.shared.clips.iter().filter(|c| c.collection.is_none()).count());
                self.chips(ui);
                self.collection_chips(ui, &app.shared.clips, app.events, p);
                ui.add_space(2.0);
                let list_h = ui.available_height().max(ROW_H * 2.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                self.list(ui, app, list_h, p);
            });
            ui.scope_builder(egui::UiBuilder::new().max_rect(right.shrink2(vec2(22.0, 18.0))), |ui| {
                self.detail(ui, app, p);
            });
        });
    }

    fn raw_event(&mut self, event: &WindowEvent, app: &mut ClipCtx<'_>) -> bool {
        if let WindowEvent::Focused(false) = event {
            app.events.push(ClipEvent::HidePopup { refocus: false });
        }
        false
    }

    fn close_requested(&mut self, app: &mut ClipCtx<'_>) -> bool {
        app.events.push(ClipEvent::HidePopup { refocus: true });
        false
    }

    fn clear_color(&self) -> [f32; 4] {
        let c = palette_for(self.dark).popup;
        [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0, 1.0]
    }

    fn gpu_reset(&mut self) {
        self.thumbs.clear();
        self.previews.clear();
    }
}

impl Popup {
    /// The search field: an icon, the text, and how many clips there are; the accent under it.
    fn search_box(&mut self, ui: &mut egui::Ui, p: &Palette, total: usize) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let painter = ui.painter();
        painter.rect(rect, 8.0, p.field, Stroke::new(1.0, p.field_border), StrokeKind::Inside);
        let line = Rect::from_min_max(pos2(rect.left() + 1.0, rect.bottom() - 2.0), pos2(rect.right() - 1.0, rect.bottom()));
        painter.rect_filled(line, egui::CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 }, accent());
        painter.text(pos2(rect.left() + 20.0, rect.center().y), Align2::CENTER_CENTER, glyph::SEARCH.to_string(), icon_font(16.0), p.text_secondary);
        let count = one_line(painter, &total.to_string(), FontId::proportional(12.0), p.text_secondary, 120.0);
        let count_w = count.size().x;
        painter.galley(pos2(rect.right() - 12.0 - count_w, rect.center().y - count.size().y / 2.0), count, p.text_secondary);
        let field = Rect::from_min_max(pos2(rect.left() + 38.0, rect.top() + 8.0), pos2(rect.right() - 24.0 - count_w, rect.bottom() - 8.0));
        let editing = self.editing.is_some();
        ui.scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
            let edit = egui::TextEdit::singleline(&mut self.query)
                .id(egui::Id::unique("clipmark search"))
                .hint_text("Search clipboard history")
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(15.0))
                .desired_width(f32::INFINITY);
            let response = ui.add(edit);
            if !editing && !response.has_focus() {
                response.request_focus();
            }
            if std::mem::take(&mut self.select_query)
                && let Some(mut state) = egui::text_edit::TextEditState::load(ui.ctx(), response.id)
            {
                let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(self.query.chars().count()));
                state.cursor.set_char_range(Some(all));
                state.store(ui.ctx(), response.id);
            }
        });
    }

    /// All, Text, Images, Files, Links, Pinned.
    fn chips(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for f in Filter::ALL {
                if chip(ui, f.title(), self.filter == f).clicked() {
                    self.filter = f;
                    self.editing = None;
                }
            }
        });
    }

    /// One chip per collection, on a row of their own: choosing one lists its rows;
    /// right-clicking it offers Paste in order and Delete.
    fn collection_chips(&mut self, ui: &mut egui::Ui, clips: &[Clip], events: &mut Vec<ClipEvent>, p: &Palette) {
        if self.collections.is_empty() {
            return;
        }
        let collections = self.collections.clone();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            ui.label(egui::RichText::new(glyph::ROWS.to_string()).font(icon_font(14.0)).color(p.text_secondary)).on_hover_text("Collections: table rows from Cropmark");
            for (id, name, rows) in collections {
                let short: String = if name.chars().count() > 22 { format!("{}…", name.chars().take(21).collect::<String>()) } else { name.clone() };
                let f = Filter::Collection(id);
                let response = chip(ui, &format!("{short} · {rows}"), self.filter == f).on_hover_text(format!("{name}: {rows} row{} · right-click for more", if rows == 1 { "" } else { "s" }));
                if response.clicked() {
                    self.filter = f;
                    self.editing = None;
                }
                response.context_menu(|ui| {
                    ui.set_min_width(220.0);
                    let first = clips.iter().filter(|c| c.collection == Some(id)).min_by_key(|c| c.position).map(|c| c.id);
                    if ui.add_enabled(first.is_some(), egui::Button::new("Paste in order from row 1")).clicked()
                        && let Some(from) = first
                    {
                        events.push(ClipEvent::StartQueue { from });
                        ui.close();
                    }
                    let again = ui.button("Read the text again").on_hover_text("For rows whose text was misread: searching finds them once it's right");
                    if again.clicked() {
                        events.push(ClipEvent::RereadCollection(id));
                        ui.close();
                    }
                    ui.separator();
                    let delete = egui::RichText::new(format!("Delete “{short}” and its {rows} row{}", if rows == 1 { "" } else { "s" })).color(Color32::from_rgb(0xC4, 0x2B, 0x1C));
                    if ui.button(delete).clicked() {
                        events.push(ClipEvent::DeleteCollection(id));
                        if self.filter == f {
                            self.filter = Filter::All;
                        }
                        ui.close();
                    }
                });
            }
        });
    }

    fn list(&mut self, ui: &mut egui::Ui, app: &mut ClipCtx<'_>, height: f32, p: &Palette) {
        if self.matches.is_empty() {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let text = if app.shared.clips.is_empty() {
                "Nothing copied yet.\nCopy something and it shows up here."
            } else if self.query.trim().is_empty() {
                "No clips of this kind"
            } else {
                "No clips match"
            };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(14.0), p.text_secondary);
            return;
        }
        let total = self.items.last().map_or(0.0, |(_, y, h)| y + h);
        // Keep the selection in view: work out the offset before the area is built.
        if self.reveal
            && self.view_height > 0.0
            && let Some((_, top, h)) = self.items.iter().find(|(i, _, _)| *i == Item::Row(self.selected))
        {
            // A group's heading comes into view with its first row.
            let top = if self.items.iter().any(|(i, y, hh)| matches!(i, Item::Header(_)) && (y + hh - top).abs() < 0.5) { top - HEADER_H } else { *top };
            if top < self.scroll_offset {
                self.scroll_offset = top.max(0.0);
            } else if top + h > self.scroll_offset + self.view_height {
                self.scroll_offset = top + h - self.view_height;
            }
        }
        let mut area = egui::ScrollArea::vertical().max_height(height).auto_shrink([false, false]);
        if self.reveal {
            area = area.vertical_scroll_offset(self.scroll_offset);
            self.reveal = false;
        }
        let now = now_ms();
        let ctx = ui.ctx().clone();
        let mut clicked = None;
        let mut pasted = None;
        let items = self.items.clone();
        let output = area.show_viewport(ui, |ui, viewport| {
            let width = ui.available_width();
            let origin = ui.max_rect().min;
            for (item, top, h) in items.iter().copied() {
                if top + h < viewport.min.y || top > viewport.max.y {
                    continue;
                }
                let rect = Rect::from_min_size(origin + vec2(0.0, top), vec2(width, h));
                match item {
                    Item::Header(title) => {
                        ui.painter().text(pos2(rect.left() + 10.0, rect.bottom() - 8.0), Align2::LEFT_BOTTOM, title.to_uppercase(), FontId::new(11.0, egui::FontFamily::Name(drawer_shell::theme::SEMIBOLD_FAMILY.into())), p.text_secondary);
                    }
                    Item::Row(pos) => {
                        let clip = app.shared.clips[self.matches[pos]].clone();
                        let response = ui.interact(rect, ui.scope_id().with(("row", clip.id)), Sense::click());
                        let thumb = if clip.kind == Kind::Image && self.wide() { self.thumb(&ctx, &app.shared.store, clip.id) } else { None };
                        self.paint_row(ui, rect, &clip, pos, now, response.hovered(), p, thumb.as_ref());
                        if response.double_clicked() {
                            pasted = Some(clip.id);
                        } else if response.clicked() {
                            clicked = Some(pos);
                        }
                    }
                }
            }
            ui.allocate_rect(Rect::from_min_size(origin, vec2(width, total)), Sense::hover());
        });
        self.scroll_offset = output.state.clamped_offset().y;
        self.view_height = output.inner_rect.height();
        if let Some(row) = clicked {
            self.select(row, &app.shared.clips);
        }
        if let Some(id) = pasted {
            app.events.push(ClipEvent::Paste { id, plain: false });
        }
    }

    /// One line of the list: the kind's icon (or the color, or a wide thumbnail), the title,
    /// and on the right Ctrl+N when selected or pointed at (else how long ago), and the pin.
    #[expect(clippy::too_many_arguments, reason = "one row's drawing needs all of it")]
    fn paint_row(&self, ui: &egui::Ui, rect: Rect, clip: &Clip, pos: usize, now: i64, hovered: bool, p: &Palette, thumb: Option<&TextureHandle>) {
        let painter = ui.painter_at(rect);
        let selected = pos == self.selected;
        let a = accent();
        let inner = rect.shrink2(vec2(0.0, 1.0));
        if selected {
            painter.rect_filled(inner, 6.0, accent_soft(a, self.dark));
        } else if hovered {
            painter.rect_filled(inner, 6.0, p.hover);
        }
        let wide = self.wide();
        let lead_size = if wide { vec2(72.0, 40.0) } else { vec2(18.0, 18.0) };
        let lead = Rect::from_min_size(pos2(inner.left() + 10.0, inner.center().y - lead_size.y / 2.0), lead_size);
        match (clip.text_kind(), thumb) {
            (_, Some(tex)) => {
                let uv = cover_uv(tex.size_vec2(), lead.size());
                painter.add(egui::Shape::Rect(egui::epaint::RectShape::filled(lead, 5.0, Color32::WHITE).with_texture(tex.id(), uv)));
                if selected {
                    painter.rect_stroke(lead.expand(1.0), 6.0, Stroke::new(2.0, a), StrokeKind::Outside);
                }
            }
            (TextKind::Color([r, g, b]), _) => {
                painter.rect(lead.shrink(2.0), 4.0, Color32::from_rgb(r, g, b), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
            }
            _ => {
                painter.text(lead.center(), Align2::CENTER_CENTER, glyph_for(clip).to_string(), icon_font(15.0), if selected { a } else { p.text_secondary });
            }
        }
        // Right side: Ctrl+N (selected or pointed at) or the age; then the pin.
        let mut right = inner.right() - 10.0;
        let (text, cap) = if (selected || hovered) && pos < 9 {
            (format!("Ctrl {}", pos + 1), true)
        } else if clip.collection.is_some() {
            (format!("Row {}", clip.position + 1), false)
        } else {
            (short_age(now, clip.used), false)
        };
        let g = one_line(&painter, &text, FontId::proportional(11.5), p.text_secondary, 90.0);
        if cap {
            let r = Rect::from_min_size(pos2(right - g.size().x - 12.0, inner.center().y - 10.0), vec2(g.size().x + 12.0, 20.0));
            painter.rect(r, 4.0, p.keycap, Stroke::new(1.0, p.keycap_border), StrokeKind::Inside);
            painter.galley(r.center() - g.size() / 2.0, g, p.text_secondary);
            right = r.left() - 8.0;
        } else {
            let w = g.size().x;
            painter.galley(pos2(right - w, inner.center().y - g.size().y / 2.0), g, p.text_secondary);
            right -= w + 8.0;
        }
        if clip.pinned {
            painter.text(pos2(right - 7.0, inner.center().y), Align2::CENTER_CENTER, glyph::PIN.to_string(), icon_font(13.0), a);
            right -= 22.0;
        }
        let x = lead.right() + 10.0;
        let width = (right - x).max(20.0);
        let font = if selected { FontId::new(13.5, egui::FontFamily::Name(drawer_shell::theme::SEMIBOLD_FAMILY.into())) } else { FontId::proportional(13.5) };
        let mono = clip.kind == Kind::Text && clip.text_kind() == TextKind::Plain && looks_like_code(&clip.text);
        let font = if mono && !selected { FontId::monospace(12.5) } else { font };
        let title = one_line(&painter, &clip.title(200), font, p.text, width);
        painter.galley(pos2(x, inner.center().y - title.size().y / 2.0), title, p.text);
    }

    /// The preview pane: the selected clip's header, the clip itself (or the text being
    /// edited), where it came from, the buttons, and the keys.
    fn detail(&mut self, ui: &mut egui::Ui, app: &mut ClipCtx<'_>, p: &Palette) {
        let Some(clip) = self.selected_clip(&app.shared.clips).cloned() else {
            let rect = ui.max_rect();
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Nothing selected", FontId::proportional(14.0), p.text_secondary);
            return;
        };
        let a = accent();
        let area = ui.max_rect();
        // Header: a tile with the kind's icon, the title, what it is; the pin on the right.
        let tile = Rect::from_min_size(area.min, vec2(38.0, 38.0));
        let painter = ui.painter();
        painter.rect_filled(tile, 9.0, accent_soft(a, self.dark));
        painter.text(tile.center(), Align2::CENTER_CENTER, glyph_for(&clip).to_string(), icon_font(18.0), a);
        let mut title_right = area.right();
        if clip.pinned {
            painter.text(pos2(area.right() - 8.0, tile.center().y), Align2::CENTER_CENTER, glyph::PIN.to_string(), icon_font(16.0), a);
            title_right -= 28.0;
        }
        let x = tile.right() + 12.0;
        let title = one_line(painter, &clip.title(120), FontId::new(16.0, egui::FontFamily::Name(drawer_shell::theme::SEMIBOLD_FAMILY.into())), p.text, title_right - x);
        let meta = one_line(painter, &what_it_is(&clip), FontId::proportional(12.0), p.text_secondary, title_right - x);
        painter.galley(pos2(x, tile.top() - 1.0), title, p.text);
        painter.galley(pos2(x, tile.bottom() - meta.size().y + 1.0), meta, p.text_secondary);

        // From the bottom up: the keys, the buttons, the details; the clip takes the rest.
        let footer = Rect::from_min_max(pos2(area.left(), area.bottom() - FOOTER_H), area.max);
        let buttons = Rect::from_min_max(pos2(area.left(), footer.top() - 10.0 - 34.0), pos2(area.right(), footer.top() - 10.0));
        let details = self.details(&clip, app);
        let details_h = details.len() as f32 * 20.0;
        let details_rect = Rect::from_min_max(pos2(area.left(), buttons.top() - 14.0 - details_h), pos2(area.right(), buttons.top() - 14.0));
        let body = Rect::from_min_max(pos2(area.left(), tile.bottom() + 14.0), pos2(area.right(), details_rect.top() - 14.0));

        self.body(ui, body, &clip, app, p);
        let painter = ui.painter();
        for (i, (k, v)) in details.iter().enumerate() {
            let y = details_rect.top() + i as f32 * 20.0;
            painter.text(pos2(area.left(), y), Align2::LEFT_TOP, k, FontId::proportional(12.0), p.text_secondary);
            let v = one_line(painter, v, FontId::proportional(12.5), p.text, area.width() - 96.0);
            painter.galley(pos2(area.left() + 96.0, y), v, p.text);
        }
        ui.scope_builder(egui::UiBuilder::new().max_rect(buttons).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            self.buttons(ui, &clip, app.events);
        });
        self.footer(ui, footer, &clip, p);
    }

    /// The clip itself, as large as fits: text (or the editor), the image, the files, the color.
    fn body(&mut self, ui: &mut egui::Ui, rect: Rect, clip: &Clip, app: &mut ClipCtx<'_>, p: &Palette) {
        let a = accent();
        let editing = self.editing.as_ref().is_some_and(|(id, _)| *id == clip.id);
        let border = if editing { Stroke::new(2.0, a) } else { Stroke::new(1.0, p.card_border) };
        ui.painter().rect(rect, 10.0, p.popup, border, StrokeKind::Inside);
        let inner = rect.shrink(14.0);
        let mono = clip.kind == Kind::Text && looks_like_code(&clip.text);
        let font = if mono { FontId::monospace(13.0) } else { FontId::proportional(14.0) };
        if editing {
            let focus = std::mem::take(&mut self.focus_editor);
            let Some((_, text)) = &mut self.editing else { return };
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                egui::ScrollArea::vertical().id_salt("edit").auto_shrink([false, false]).show(ui, |ui| {
                    let response = ui.add(
                        egui::TextEdit::multiline(text)
                            .id(egui::Id::unique("clipmark edit"))
                            .font(font.clone())
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY)
                            .desired_rows(12)
                            .lock_focus(true),
                    );
                    if focus {
                        response.request_focus();
                    }
                });
            });
            return;
        }
        match clip.kind {
            Kind::Image => {
                let ctx = ui.ctx().clone();
                let has_text = !clip.text.trim().is_empty();
                let text_h = if has_text { 44.0 } else { 0.0 };
                let room = Rect::from_min_max(inner.min, pos2(inner.right(), inner.bottom() - text_h));
                if let Some(tex) = self.preview_image(&ctx, &app.shared.store, clip.id) {
                    let size = fit(tex.size_vec2(), room.size());
                    let r = Rect::from_center_size(room.center(), size);
                    ui.painter().add(egui::Shape::Rect(egui::epaint::RectShape::filled(r, 4.0, Color32::WHITE).with_texture(tex.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)))));
                }
                if has_text {
                    let row = clip.text.split('\t').map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>().join("  ·  ");
                    let mut job = egui::text::LayoutJob::single_section(row, egui::TextFormat::simple(FontId::proportional(13.0), p.text));
                    job.wrap = egui::text::TextWrapping { max_width: inner.width(), max_rows: 2, break_anywhere: false, overflow_character: Some('…') };
                    let g = ui.painter().layout_job(job);
                    ui.painter().galley(pos2(inner.left(), inner.bottom() - g.size().y), g, p.text);
                }
            }
            Kind::Files => {
                ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                    egui::ScrollArea::vertical().id_salt("files").auto_shrink([false, false]).show(ui, |ui| {
                        for file in clip.files() {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(glyph::FILES.to_string()).font(icon_font(14.0)).color(p.text_secondary));
                                ui.label(egui::RichText::new(file.display().to_string()).size(13.0).color(p.text));
                            });
                        }
                    });
                });
            }
            Kind::Text => {
                if let TextKind::Color([r, g, b]) = clip.text_kind() {
                    let swatch = Rect::from_min_size(inner.min, vec2(96.0, 96.0));
                    ui.painter().rect(swatch, 12.0, Color32::from_rgb(r, g, b), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
                    let x = swatch.right() + 16.0;
                    ui.painter().text(pos2(x, swatch.top() + 20.0), Align2::LEFT_CENTER, clip.text.trim(), FontId::proportional(18.0), p.text);
                    ui.painter().text(pos2(x, swatch.top() + 48.0), Align2::LEFT_CENTER, format!("rgb({r}, {g}, {b})"), FontId::proportional(14.0), p.text_secondary);
                    return;
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                    egui::ScrollArea::vertical().id_salt(("text", clip.id)).auto_shrink([false, false]).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(clip.text.replace('\t', "    ")).font(font).color(p.text)).wrap());
                    });
                });
            }
        }
    }

    /// Where the clip came from and when, as label and value.
    fn details(&self, clip: &Clip, app: &ClipCtx<'_>) -> Vec<(&'static str, String)> {
        let now = now_ms();
        if let Some(id) = clip.collection {
            let rows = self.collections.iter().find(|(c, _, _)| *c == id).map_or(0, |(_, _, n)| *n);
            let paste = match app.shared.settings.rows_as {
                crate::settings::RowsAs::Image => "the image (Shift+Enter: its text)",
                crate::settings::RowsAs::Text => "its text, columns separated by tabs",
                crate::settings::RowsAs::Both => "the image and its text",
            };
            return vec![("Collection", self.collection_name(id).to_string()), ("Row", format!("{} of {rows}", clip.position + 1)), ("Enter pastes", paste.into())];
        }
        let pasted = match clip.uses {
            0 => "Not yet".to_string(),
            1 => format!("Once, {}", age(now, clip.used)),
            n => format!("{n} times, last {}", age(now, clip.used)),
        };
        let from = if clip.source.is_empty() { "Unknown".to_string() } else { source_line(clip) };
        vec![("From", from), ("Copied", age(now, clip.created)), ("Pasted", pasted)]
    }

    /// What can be done with the clip, as buttons (the keys do the same).
    fn buttons(&mut self, ui: &mut egui::Ui, clip: &Clip, events: &mut Vec<ClipEvent>) {
        use drawer_shell::widgets::{accent_button, button};
        if self.editing.as_ref().is_some_and(|(id, _)| *id == clip.id) {
            let empty = self.editing.as_ref().is_some_and(|(_, t)| t.trim().is_empty());
            if ui.add_enabled_ui(!empty, |ui| accent_button(ui, Some(glyph::SAVE), "Save")).inner.on_hover_text("Replace the clip with this text (Ctrl+S)").clicked() {
                self.save_edit(events);
            }
            if button(ui, None, "Cancel").on_hover_text("Esc").clicked() {
                self.editing = None;
            }
            return;
        }
        if accent_button(ui, Some(glyph::PASTE), "Paste").on_hover_text("Paste into the app you were in (Enter)").clicked() {
            events.push(ClipEvent::Paste { id: clip.id, plain: false });
        }
        let has_text = !clip.text.trim().is_empty();
        if clip.collection.is_some() {
            if button(ui, None, "Paste in order").on_hover_text("Paste this row, then each Ctrl+V pastes the next (Ctrl+Enter)").clicked() {
                events.push(ClipEvent::StartQueue { from: clip.id });
            }
        } else {
            let plain = match clip.kind {
                Kind::Files => Some(("Paths", "Paste the files' paths as text (Shift+Enter)")),
                Kind::Image if has_text => Some(("Text", "Paste the text (Shift+Enter)")),
                Kind::Image => None,
                Kind::Text => Some(("Plain text", "Paste without formatting (Shift+Enter)")),
            };
            if let Some((label, tip)) = plain
                && button(ui, None, label).on_hover_text(tip).clicked()
            {
                events.push(ClipEvent::Paste { id: clip.id, plain: true });
            }
        }
        if clip.kind != Kind::Files {
            let tip = if clip.kind == Kind::Image { "Edit the picture in Cropmark's editor (Ctrl+E)" } else { "Change the text before pasting (Ctrl+E)" };
            if button(ui, Some(glyph::EDIT), "Edit").on_hover_text(tip).clicked() {
                self.start_edit(clip, events);
            }
        }
        if self.snippets && clip.kind == Kind::Text && has_text && button(ui, None, "Save as snippet").on_hover_text("Make a Typemark snippet of this text").clicked() {
            events.push(ClipEvent::SaveAsSnippet(clip.id));
        }
        if clip.collection.is_none() {
            let label = if clip.pinned { "Unpin" } else { "Pin" };
            if button(ui, Some(glyph::PIN), label).on_hover_text("Pinned clips stay at the top and are never deleted (Ctrl+P)").clicked() {
                events.push(ClipEvent::SetPinned(clip.id, !clip.pinned));
            }
        }
        if button(ui, Some(glyph::DELETE), "Delete").on_hover_text("Shift+Delete").clicked() {
            events.push(ClipEvent::Delete(clip.id));
        }
    }

    /// The keys, as keycaps with what they do.
    fn footer(&self, ui: &mut egui::Ui, rect: Rect, clip: &Clip, p: &Palette) {
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let hints: &[(&str, &str)] = if self.editing.is_some() {
                &[("Ctrl S", "Save"), ("Esc", "Cancel")]
            } else if self.in_collection().is_some() {
                &[("Alt ↑ ↓", "Move row"), ("Tab", "Next filter"), ("Esc", "Close")]
            } else if clip.collection.is_some() {
                &[("Ctrl Enter", "Paste in order"), ("Tab", "Next filter"), ("Esc", "Close")]
            } else {
                &[("Ctrl E", "Edit"), ("Ctrl 1–9", "Paste row"), ("Tab", "Next filter"), ("Esc", "Close")]
            };
            for (keys, what) in hints.iter().copied() {
                keycap(ui, keys, 18.0);
                ui.label(egui::RichText::new(what).size(12.0).color(p.text_secondary));
                ui.add_space(8.0);
            }
        });
    }
}

/// "Text · formatted · 80 characters", "Image · 1280 × 720 px", "3 files".
fn what_it_is(clip: &Clip) -> String {
    match clip.kind {
        Kind::Image => format!("Image · {} × {} px", clip.width, clip.height),
        Kind::Files => match clip.files().len() {
            1 => "1 file".into(),
            n => format!("{n} files"),
        },
        Kind::Text => {
            let kind = match clip.text_kind() {
                TextKind::Link => "Link",
                TextKind::Email => "Email address",
                TextKind::Color(_) => "Color",
                TextKind::Path => "Path",
                TextKind::Plain => "Text",
            };
            let n = clip.text.chars().count();
            let formatted = if clip.formatted { " · formatted" } else { "" };
            format!("{kind}{formatted} · {n} character{}", if n == 1 { "" } else { "s" })
        }
    }
}

/// How long ago, short, for the list: "now", "5m", "2h", "3d".
fn short_age(now: i64, then: i64) -> String {
    let s = (now - then).max(0) / 1000;
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{}m", s / 60),
        3600..86_400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86_400),
    }
}

/// "Word" from "WINWORD.EXE": the app a clip came from, for people.
fn source_line(clip: &Clip) -> String {
    let s = clip.source.trim_end_matches(".exe").trim_end_matches(".EXE");
    match s.to_ascii_lowercase().as_str() {
        "winword" => "Word".into(),
        "excel" => "Excel".into(),
        "powerpnt" => "PowerPoint".into(),
        "outlook" | "olk" => "Outlook".into(),
        "onenote" => "OneNote".into(),
        "explorer" => "File Explorer".into(),
        "windowsterminal" => "Terminal".into(),
        "code" => "VS Code".into(),
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "firefox" => "Firefox".into(),
        "notepad" => "Notepad".into(),
        "mspaint" => "Paint".into(),
        "wechat" | "weixin" => "WeChat".into(),
        "teams" | "ms-teams" => "Teams".into(),
        "slack" => "Slack".into(),
        "snippingtool" => "Snipping Tool".into(),
        "drawer" | "cropmark" => "Cropmark".into(),
        _ => s.to_string(),
    }
}

/// Whether text reads like code or a command (monospace suits it): a command line, braces,
/// or indented lines.
fn looks_like_code(text: &str) -> bool {
    let t = text.trim_start();
    let starts = ["git ", "cargo ", "npm ", "cd ", "$ ", "> ", "fn ", "let ", "const ", "import ", "def ", "SELECT ", "#include"];
    starts.iter().any(|s| t.starts_with(s)) || (t.contains('{') && t.contains('}') && t.contains(';')) || text.lines().filter(|l| l.starts_with("    ") || l.starts_with('\t')).count() >= 2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: i64, text: &str, pinned: bool) -> Clip {
        Clip { id, kind: Kind::Text, text: text.into(), width: 0, height: 0, source: String::new(), created: 0, used: 0, uses: 0, pinned, formatted: false, collection: None, position: 0 }
    }

    #[test]
    fn a_reload_keeps_the_selected_clip_and_a_new_search_starts_at_the_top() {
        let mut clips = vec![clip(1, "alpha", false), clip(2, "beta", false), clip(3, "gamma", false)];
        let mut p = Popup::new();
        p.rematch(&clips, 1, false);
        p.move_selection(2, &clips);
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(3));
        // A new clip arrives at the top: still on "gamma".
        clips.insert(0, clip(4, "delta", false));
        p.rematch(&clips, 2, false);
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(3));
        p.query = "a".into();
        p.rematch(&clips, 2, false);
        assert_eq!(p.selected, 0, "typing starts at the best match");
    }

    #[test]
    fn the_list_opens_on_the_newest_unpinned_clip() {
        let clips = vec![clip(1, "pinned one", true), clip(2, "pinned two", true), clip(3, "latest", false), clip(4, "older", false)];
        let mut p = Popup::new();
        p.rematch(&clips, 1, false);
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(3), "pinned clips are listed first but not selected");
        p.query = "pinned".into();
        p.rematch(&clips, 1, false);
        assert_eq!(p.selected, 0, "a search starts at the best match, pinned or not");
        p.query.clear();
        p.filter = Filter::Pinned;
        p.rematch(&clips, 1, false);
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(1), "every clip pinned: the first one");
    }

    #[test]
    fn selection_stays_in_range() {
        let clips = vec![clip(1, "a", false), clip(2, "b", false)];
        let mut p = Popup::new();
        p.rematch(&clips, 1, false);
        p.move_selection(-5, &clips);
        assert_eq!(p.selected, 0);
        p.move_selection(50, &clips);
        assert_eq!(p.selected, 1);
        p.query = "zzz".into();
        p.rematch(&clips, 1, false);
        p.move_selection(1, &clips);
        assert_eq!(p.selected_clip(&clips), None, "no matches: nothing selected");
    }

    #[test]
    fn filters_add_their_term_and_cycle() {
        let mut p = Popup::new();
        p.query = " report ".into();
        p.filter = Filter::Images;
        assert_eq!(p.search_text(), "report type:image");
        p.query.clear();
        p.filter = Filter::All;
        assert_eq!(p.search_text(), "");
        let list = [Filter::ALL.as_slice(), &[Filter::Collection(7)]].concat();
        assert_eq!(Filter::All.step(-1, &list), Filter::Collection(7));
        assert_eq!(Filter::Pinned.step(1, &list), Filter::Collection(7));
        assert_eq!(Filter::Collection(7).step(1, &list), Filter::All);
        assert_eq!(Filter::Text.step(1, &list), Filter::Images);
        let mut clips = vec![clip(1, "words", false), clip(2, "https://example.com", true)];
        clips[0].kind = Kind::Text;
        p.filter = Filter::Links;
        p.rematch(&clips, 1, false);
        assert_eq!(p.matches.len(), 1);
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(2));
    }

    #[test]
    fn clips_are_grouped_by_day_only_without_a_search() {
        let day = 86_400_000;
        let today = 100 * day;
        let mut clips = vec![clip(1, "pinned", true), clip(2, "now", false), clip(3, "last night", false), clip(4, "old", false)];
        clips[1].used = today + 5;
        clips[2].used = today - 10;
        clips[3].used = today - 3 * day;
        assert_eq!(clips.iter().map(|c| group(c, today)).collect::<Vec<_>>(), ["Pinned", "Today", "Yesterday", "Earlier"]);
        let mut p = Popup::new();
        p.matches = vec![0, 1, 2, 3];
        let items = p.lay_out(&clips, today);
        assert_eq!(items.iter().filter(|(i, _, _)| matches!(i, Item::Header(_))).count(), 4);
        assert_eq!(items.last().map(|(_, y, h)| y + h), Some(4.0 * HEADER_H + 4.0 * ROW_H));
        p.query = "o".into();
        assert!(p.lay_out(&clips, today).iter().all(|(i, _, _)| matches!(i, Item::Row(_))), "a search lists by match, ungrouped");
    }

    #[test]
    fn selected_text_is_searched_for_as_it_is() {
        let mut clips = with_collection();
        clips.push(clip(3, "a type:image filter", false));
        let mut p = Popup::new();
        p.search_for("type:image");
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [3], "text, not a filter");
        p.set_filter(Filter::Pinned);
        p.rematch(&clips, 1, false);
        assert!(p.matches.is_empty(), "the chips still filter");
        p.set_filter(Filter::All);
        p.search_for("Invoice 1042");
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [1, 10], "collections too");
        p.query = "type:image ".into();
        p.rematch(&clips, 1, false);
        assert!(ids(&p, &clips).is_empty(), "typed, it's a filter again: no picture in the history itself");
        p.reset();
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [1, 2, 3], "nothing is left of it the next time");
    }

    #[test]
    fn typing_replaces_a_search_made_from_a_selection() {
        let ctx = egui::Context::default();
        let mut p = Popup::new();
        p.search_for("invoice");
        for events in [vec![], vec![], vec![egui::Event::Text("x".into())]] {
            let input = egui::RawInput { events, ..Default::default() };
            ctx.run_ui(input, |ui| p.search_box(ui, palette(ui), 1)).textures_delta.clear();
        }
        assert_eq!(p.query, "x");
    }

    #[test]
    fn the_preview_header_says_what_a_clip_is() {
        let mut c = clip(1, "https://example.com", false);
        assert_eq!(what_it_is(&c), "Link · 19 characters");
        c.formatted = true;
        c.text = "a".into();
        assert_eq!(what_it_is(&c), "Text · formatted · 1 character");
        let img = Clip { kind: Kind::Image, width: 1280, height: 720, ..clip(2, "", false) };
        assert_eq!(what_it_is(&img), "Image · 1280 × 720 px");
        assert_eq!(short_age(10 * 60_000, 0), "10m");
        assert_eq!(short_age(30_000, 0), "now");
        assert_eq!(short_age(3 * 86_400_000, 0), "3d");
    }

    /// The history, then a collection's two rows (positions 0 and 1).
    fn with_collection() -> Vec<Clip> {
        let mut clips = vec![clip(1, "invoice 1042", false), clip(2, "other", false)];
        clips.push(Clip { collection: Some(9), position: 0, kind: Kind::Image, ..clip(10, "invoice 1042\tAcme", false) });
        clips.push(Clip { collection: Some(9), position: 1, kind: Kind::Image, ..clip(11, "invoice 1043\tbolt", false) });
        clips
    }

    fn ids(p: &Popup, clips: &[Clip]) -> Vec<i64> {
        p.matches.iter().map(|i| clips[*i].id).collect()
    }

    /// Presses `key` with `mods` in the popup and returns what it asked for.
    fn press(p: &mut Popup, clips: &[Clip], mods: Modifiers, key: Key) -> Vec<ClipEvent> {
        let ctx = egui::Context::default();
        let mut events = Vec::new();
        let input = egui::RawInput { events: vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: mods }], ..Default::default() };
        ctx.run_ui(input, |ui| p.keys(ui.ctx(), clips, &mut events)).textures_delta.clear();
        events
    }

    #[test]
    fn a_search_in_all_finds_rows_in_collections_ranked_with_the_history() {
        let mut clips = with_collection();
        clips.insert(2, clip(3, "ref 21043", false));
        let mut p = Popup::new();
        p.collections = vec![(9, "Invoices".into(), 2)];
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [1, 2, 3], "with nothing typed, All lists the history only");
        p.query = "invoice".into();
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [1, 10, 11], "an equal match: the history first");
        p.query = "1043".into();
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [11, 3], "a row that matches better comes before a history clip");
        assert!(p.items.iter().all(|(i, _, _)| matches!(i, Item::Row(_))), "with no heading");
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(11), "it starts at the best match");
        p.query = "bolt".into();
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [11], "a row is found when the history has no match");
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(11));

        assert!(press(&mut p, &clips, Modifiers::CTRL, Key::P).is_empty(), "a row found in All can't be pinned");
        assert!(press(&mut p, &clips, Modifiers::ALT, Key::ArrowUp).is_empty(), "nor moved: its neighbours aren't listed");
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(11), "and Alt+Up does nothing");
        assert!(matches!(press(&mut p, &clips, Modifiers::CTRL, Key::Enter).as_slice(), [ClipEvent::StartQueue { from: 11 }]), "but it pastes in order");
        assert!(matches!(press(&mut p, &clips, Modifiers::NONE, Key::Enter).as_slice(), [ClipEvent::Paste { id: 11, plain: false }]), "and pastes");
        assert!(matches!(press(&mut p, &clips, Modifiers::SHIFT, Key::Delete).as_slice(), [ClipEvent::Delete(11)]), "and can be deleted");

        p.query = "invoice".into();
        p.filter = Filter::Text;
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [1], "the other filters search the history only");
        p.filter = Filter::All;
        p.query = "type:image".into();
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), Vec::<i64>::new(), "a filter typed without words lists the history only");
        p.query = "invoice".into();
        p.filter = Filter::Collection(9);
        p.rematch(&clips, 1, false);
        assert_eq!(ids(&p, &clips), [10, 11], "in a collection, a search looks only there");
        assert!(p.items.iter().all(|(i, _, _)| matches!(i, Item::Row(_))), "with no heading");
        assert!(matches!(press(&mut p, &clips, Modifiers::ALT, Key::ArrowDown).as_slice(), [ClipEvent::MoveInCollection { id: 10, by: 1 }]), "rows move in a collection");
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(10), "and Alt+Down doesn't move the selection too");
        p.query.clear();
        p.select(0, &clips);
        p.filter = Filter::All;
        p.rematch(&clips, 1, false);
        assert!(matches!(press(&mut p, &clips, Modifiers::CTRL, Key::P).as_slice(), [ClipEvent::SetPinned(1, true)]), "a history clip still pins");
        assert!(press(&mut p, &clips, Modifiers::CTRL, Key::Enter).is_empty(), "and doesn't paste in order");
    }

    #[test]
    fn editing_text_follows_the_selection() {
        let clips = with_collection();
        let mut p = Popup::new();
        p.collections = vec![(9, "Invoices".into(), 2)];
        p.query = "invoice".into();
        p.filter = Filter::Collection(9);
        p.rematch(&clips, 1, false);
        assert_eq!(p.matches, [2, 3]);
        let mut events = Vec::new();
        p.start_edit(&clips[2].clone(), &mut events);
        assert!(matches!(events.as_slice(), [ClipEvent::EditImage(10)]), "an image opens in Cropmark");
        assert!(p.editing.is_none());
        events.clear();
        p.start_edit(&clips[0].clone(), &mut events);
        p.editing.as_mut().unwrap().1.push_str(" (paid)");
        p.save_edit(&mut events);
        assert!(matches!(events.as_slice(), [ClipEvent::EditText { id: 1, text }] if text == "invoice 1042 (paid)"));
        events.clear();
        p.start_edit(&clips[1].clone(), &mut events);
        p.editing.as_mut().unwrap().1 = "  ".into();
        p.save_edit(&mut events);
        assert!(events.is_empty(), "an empty text isn't saved");
    }

    #[test]
    fn thumbnails_fit_without_growing_and_cover_tiles() {
        assert_eq!(fit(vec2(200.0, 100.0), vec2(36.0, 36.0)), vec2(36.0, 18.0));
        assert_eq!(fit(vec2(10.0, 10.0), vec2(36.0, 36.0)), vec2(10.0, 10.0));
        // A wide image in a square tile shows its middle half.
        let uv = cover_uv(vec2(200.0, 100.0), vec2(36.0, 36.0));
        assert!((uv.min.x - 0.25).abs() < 1e-4 && (uv.max.x - 0.75).abs() < 1e-4 && uv.min.y == 0.0 && uv.max.y == 1.0);
    }

    #[test]
    fn app_names_read_like_people_say_them() {
        let mut c = clip(1, "x", false);
        c.source = "WINWORD.EXE".into();
        assert_eq!(source_line(&c), "Word");
        c.source = "Figma.exe".into();
        assert_eq!(source_line(&c), "Figma");
        assert!(looks_like_code("git commit -m \"x\""));
        assert!(!looks_like_code("Meeting notes:\n- ship it"));
    }
}
