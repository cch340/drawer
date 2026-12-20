//! The history popup: a search box and filter chips, the matching clips (grouped into
//! Pinned, Today, Yesterday and Earlier while nothing is typed), a preview of the selected
//! one, and the keys as keycaps.
//!
//! The search box always has the focus, so typing searches at once. Keys:
//! - Up/Down, Page Up/Page Down: move the selection
//! - Tab, Shift+Tab: the next or previous filter (All, Text, Images, Files, Links, Pinned, then
//!   each collection of table rows from Cropmark)
//! - In a collection: Alt+Up/Alt+Down move the row; Ctrl+Enter pastes in order from it
//! - Enter: paste (with formatting, if it was copied with some); Shift+Enter: paste as plain text
//! - Ctrl+1 to Ctrl+9: paste that row
//! - Ctrl+P: pin or unpin; Shift+Delete: delete
//! - Esc: close
//!
//! Clicking a row selects it; double-clicking pastes it. The popup hides when it loses focus.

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
pub const SIZE: (f32, f32) = (600.0, 700.0);
const ROW_H: f32 = 52.0;
/// Rows under the Images filter: room for a wide thumbnail.
const IMAGE_ROW_H: f32 = 64.0;
const HEADER_H: f32 = 28.0;
const PREVIEW_H: f32 = 140.0;
const FOOTER_H: f32 = 36.0;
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
        }
    }

    /// Back to an empty search, all clips, the first one selected (each time it's shown).
    pub fn reset(&mut self) {
        self.query.clear();
        self.filter = Filter::All;
        self.matched = None;
        self.selected = 0;
        self.selected_id = None;
        self.scroll_offset = 0.0;
        self.reveal = true;
    }

    /// Starts with this search (the harness).
    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_string();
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
        let text = self.search_text();
        let key = format!("{:?}|{fuzzy}|{text}", self.filter);
        if self.matched.as_ref().is_some_and(|(q, r)| *q == key && *r == revision) {
            return;
        }
        let query_changed = self.matched.as_ref().is_none_or(|(q, _)| *q != key);
        let mut matches = search(clips, &Query { fuzzy, ..Query::parse(&text) });
        // A collection lists its rows in order; elsewhere collections show only when searched for.
        let typed = !self.query.trim().is_empty();
        let only = self.in_collection();
        matches.retain(|i| match only {
            Some(id) => clips[*i].collection == Some(id),
            None => typed || clips[*i].collection.is_none(),
        });
        if only.is_some() && !typed {
            matches.sort_by_key(|i| clips[*i].position);
        }
        self.matches = matches;
        let text = key;
        self.matched = Some((text, revision));
        // A new search starts at the best match; a reload keeps the same clip selected.
        self.selected = match self.selected_id {
            Some(id) if !query_changed => self.matches.iter().position(|i| clips[*i].id == id).unwrap_or(0),
            _ => 0,
        };
        self.selected_id = self.selected_clip(clips).map(|c| c.id);
        self.items = self.lay_out(clips, local_day_start(now_ms()));
        self.reveal = true;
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
        if consume(Modifiers::NONE, Key::Escape) {
            events.push(ClipEvent::HidePopup { refocus: true });
            return;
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
        // In a collection: move rows, and paste in order.
        if self.in_collection().is_some()
            && let Some(clip) = self.selected_clip(clips)
        {
            let id = clip.id;
            if consume(Modifiers::ALT, Key::ArrowUp) {
                events.push(ClipEvent::MoveInCollection { id, by: -1 });
            } else if consume(Modifiers::ALT, Key::ArrowDown) {
                events.push(ClipEvent::MoveInCollection { id, by: 1 });
            }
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
        if consume(Modifiers::CTRL, Key::P)
            && let Some(clip) = self.selected_clip(clips)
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
}

fn glyph_for(clip: &Clip) -> char {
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

/// "Chrome · 5 min · pasted 3×", without the parts that are unknown.
fn info_line(clip: &Clip, now: i64) -> String {
    let mut parts = Vec::new();
    if !clip.source.is_empty() {
        parts.push(source_line(clip));
    }
    parts.push(age(now, clip.used));
    if clip.formatted {
        parts.push("formatted".into());
    }
    if clip.uses > 0 {
        parts.push(format!("pasted {}×", clip.uses));
    }
    parts.join(" · ")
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
        if let Filter::Collection(id) = self.filter
            && !self.collections.iter().any(|(c, _, _)| *c == id)
        {
            self.filter = Filter::All;
        }
        self.keys(&ctx, &app.shared.clips, app.events);
        let revision = app.shared.revision;
        self.rematch(&app.shared.clips, revision, app.shared.settings.fuzzy_search);

        let p = palette(ui);
        let frame = egui::Frame::new().fill(p.popup).inner_margin(egui::Margin { left: 12, right: 12, top: 12, bottom: 0 });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            self.search_box(ui, p, app.shared.clips.len());
            self.chips(ui);
            let list_h = (ui.available_height() - PREVIEW_H - FOOTER_H - 20.0).max(ROW_H * 2.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            self.list(ui, app, list_h, p);
            ui.add_space(8.0);
            self.preview(ui, app, p);
            self.footer(ui, p);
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
        let count = match total {
            1 => "1 clip".to_string(),
            n => format!("{n} clips"),
        };
        let count = one_line(painter, &count, FontId::proportional(12.0), p.text_secondary, 120.0);
        let count_w = count.size().x;
        painter.galley(pos2(rect.right() - 12.0 - count_w, rect.center().y - count.size().y / 2.0), count, p.text_secondary);
        let field = Rect::from_min_max(pos2(rect.left() + 38.0, rect.top() + 8.0), pos2(rect.right() - 24.0 - count_w, rect.bottom() - 8.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(field), |ui| {
            let edit = egui::TextEdit::singleline(&mut self.query)
                .id(egui::Id::unique("clipmark search"))
                .hint_text("Search clipboard history")
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(15.0))
                .desired_width(f32::INFINITY);
            let response = ui.add(edit);
            if !response.has_focus() {
                response.request_focus();
            }
        });
    }

    fn chips(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for f in self.filters() {
                let label = match f {
                    Filter::Collection(id) => {
                        let (_, name, rows) = self.collections.iter().find(|(c, _, _)| *c == id).cloned().unwrap_or_default();
                        let name: String = if name.chars().count() > 22 { format!("{}…", name.chars().take(21).collect::<String>()) } else { name };
                        format!("{name} · {rows}")
                    }
                    _ => f.title().to_string(),
                };
                if chip(ui, &label, self.filter == f).clicked() {
                    self.filter = f;
                }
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
                        ui.painter().text(pos2(rect.left() + 10.0, rect.bottom() - 9.0), Align2::LEFT_BOTTOM, title, FontId::new(12.0, egui::FontFamily::Name(drawer_shell::theme::SEMIBOLD_FAMILY.into())), p.text_secondary);
                    }
                    Item::Row(pos) => {
                        let clip = app.shared.clips[self.matches[pos]].clone();
                        let response = ui.interact(rect, ui.scope_id().with(("row", clip.id)), Sense::click());
                        let thumb = if clip.kind == Kind::Image { self.thumb(&ctx, &app.shared.store, clip.id) } else { None };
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
        // The lead: a tile with the kind's icon, the color itself, or the image.
        let wide = self.wide();
        let lead_size = if wide { vec2(80.0, 45.0) } else { vec2(36.0, 36.0) };
        let lead = Rect::from_min_size(pos2(inner.left() + 10.0, inner.center().y - lead_size.y / 2.0), lead_size);
        match (clip.text_kind(), thumb) {
            (_, Some(tex)) => {
                let uv = cover_uv(tex.size_vec2(), lead.size());
                let mesh_rect = lead;
                painter.add(egui::Shape::Rect(egui::epaint::RectShape::filled(mesh_rect, 6.0, Color32::WHITE).with_texture(tex.id(), uv)));
                if selected && wide {
                    painter.rect_stroke(lead.expand(1.0), 7.0, Stroke::new(2.0, a), StrokeKind::Outside);
                }
            }
            (TextKind::Color([r, g, b]), _) => {
                painter.rect(lead, 8.0, Color32::from_rgb(r, g, b), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
            }
            _ => {
                let tile = if selected { accent_soft(a, true) } else { p.tile };
                painter.rect_filled(lead, 8.0, tile);
                painter.text(lead.center(), Align2::CENTER_CENTER, glyph_for(clip).to_string(), icon_font(18.0), if selected { a } else { p.text_secondary });
            }
        }
        // Right side: the pin, and Ctrl+N for the first nine.
        let mut right = inner.right() - 10.0;
        if pos < 9 {
            let text = format!("Ctrl {}", pos + 1);
            let g = one_line(&painter, &text, FontId::proportional(11.0), p.text_secondary, 80.0);
            let cap = Rect::from_min_size(pos2(right - g.size().x - 12.0, inner.center().y - 10.0), vec2(g.size().x + 12.0, 20.0));
            painter.rect(cap, 4.0, p.keycap, Stroke::new(1.0, p.keycap_border), StrokeKind::Inside);
            painter.galley(cap.center() - g.size() / 2.0, g, p.text_secondary);
            right = cap.left() - 8.0;
        }
        if clip.pinned {
            painter.text(pos2(right - 8.0, inner.center().y), Align2::CENTER_CENTER, glyph::PIN.to_string(), icon_font(14.0), a);
            right -= 24.0;
        }
        let x = lead.right() + 12.0;
        let width = (right - x).max(20.0);
        let title_font = if selected { FontId::new(14.0, egui::FontFamily::Name(drawer_shell::theme::SEMIBOLD_FAMILY.into())) } else { FontId::proportional(14.0) };
        let mono = clip.kind == Kind::Text && clip.text_kind() == TextKind::Plain && looks_like_code(&clip.text);
        let title_font = if mono && !selected { FontId::monospace(13.0) } else { title_font };
        let title = one_line(&painter, &clip.title(200), title_font, p.text, width);
        let info = match clip.collection {
            Some(id) => format!("Row {} · {}", clip.position + 1, self.collection_name(id)),
            None => info_line(clip, now),
        };
        let info = one_line(&painter, &info, FontId::proportional(12.0), p.text_secondary, width);
        let block = title.size().y + 2.0 + info.size().y;
        let top = inner.center().y - block / 2.0;
        painter.galley(pos2(x, top), title, p.text);
        painter.galley(pos2(x, top + block - info.size().y), info, p.text_secondary);
    }

    /// The selected clip, larger: its text (and whether it's formatted), its image, its color.
    fn preview(&mut self, ui: &mut egui::Ui, app: &mut ClipCtx<'_>, p: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), PREVIEW_H), Sense::hover());
        let painter = ui.painter_at(rect.expand(1.0));
        painter.rect(rect, 8.0, p.card, Stroke::new(1.0, p.card_border), StrokeKind::Inside);
        let Some(clip) = self.selected_clip(&app.shared.clips).cloned() else { return };
        let inner = rect.shrink2(vec2(14.0, 12.0));
        let a = accent();
        match clip.kind {
            Kind::Image => {
                let ctx = ui.ctx().clone();
                let mut text_left = inner.left();
                if let Some(tex) = self.thumb(&ctx, &app.shared.store, clip.id) {
                    let size = fit(tex.size_vec2(), vec2(inner.width() * 0.55, inner.height()));
                    let r = Rect::from_min_size(inner.left_top(), size);
                    painter.add(egui::Shape::Rect(egui::epaint::RectShape::filled(r, 6.0, Color32::WHITE).with_texture(tex.id(), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)))));
                    text_left = r.right() + 14.0;
                }
                let x = text_left;
                painter.text(pos2(x, inner.top()), Align2::LEFT_TOP, format!("{} × {} px", clip.width, clip.height), FontId::new(14.0, egui::FontFamily::Name(drawer_shell::theme::SEMIBOLD_FAMILY.into())), p.text);
                let mut y = inner.top() + 24.0;
                let row_text = clip.text.split('\t').map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" · ");
                let lines = if clip.collection.is_some() { vec![row_text] } else { vec![source_line(&clip), format!("Copied {}", age(now_ms(), clip.created))] };
                for line in lines {
                    if !line.is_empty() {
                        let g = one_line(&painter, &line, FontId::proportional(12.0), p.text_secondary, inner.right() - x);
                        painter.galley(pos2(x, y), g, p.text_secondary);
                        y += 18.0;
                    }
                }
                let note = if clip.text.trim().is_empty() {
                    "Enter pastes the image"
                } else {
                    match app.shared.settings.rows_as {
                        crate::settings::RowsAs::Image => "Enter pastes the image · Shift+Enter its text",
                        crate::settings::RowsAs::Text => "Enter pastes its text (Settings › Clipmark)",
                        crate::settings::RowsAs::Both => "Enter pastes the image and its text",
                    }
                };
                let note = one_line(&painter, note, FontId::proportional(12.0), p.text_secondary, inner.right() - x);
                painter.galley(pos2(x, inner.bottom() - note.size().y), note, p.text_secondary);
            }
            Kind::Text | Kind::Files => {
                // A header: where it's from and how long, and a Formatted tag.
                let header = match clip.kind {
                    Kind::Files => format!("{} · {} files", source_line(&clip), clip.files().len()),
                    _ => format!("{} · {} characters", source_line(&clip), clip.text.chars().count()),
                };
                let header = header.trim_start_matches(" · ").to_string();
                let mut right = inner.right();
                if clip.formatted {
                    let tag = one_line(&painter, "Formatted", FontId::new(11.0, egui::FontFamily::Name(drawer_shell::theme::SEMIBOLD_FAMILY.into())), p.text, 100.0);
                    let r = Rect::from_min_size(pos2(right - tag.size().x - 16.0, inner.top() - 1.0), vec2(tag.size().x + 16.0, 18.0));
                    painter.rect_filled(r, 9.0, accent_soft(a, self.dark));
                    painter.galley(r.center() - tag.size() / 2.0, tag, p.text);
                    right = r.left() - 8.0;
                }
                let h = one_line(&painter, &header, FontId::proportional(12.0), p.text_secondary, right - inner.left());
                painter.galley(inner.left_top(), h, p.text_secondary);
                let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 24.0), inner.max);
                if let TextKind::Color([r, g, b]) = clip.text_kind() {
                    let swatch = Rect::from_min_size(body.left_top(), vec2(48.0, 48.0));
                    painter.rect(swatch, 8.0, Color32::from_rgb(r, g, b), Stroke::new(1.0, p.card_border), StrokeKind::Inside);
                    painter.text(swatch.right_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, format!("{}   rgb({r}, {g}, {b})", clip.text.trim()), FontId::proportional(13.0), p.text);
                    return;
                }
                // As many lines as fit, each cut to the width.
                let font = if looks_like_code(&clip.text) { FontId::monospace(12.5) } else { FontId::proportional(13.0) };
                let line_h = ui.fonts_mut(|f| f.row_height(&font)) + 2.0;
                let max_lines = ((body.height() / line_h).floor() as usize).max(1);
                let lines: Vec<&str> = clip.text.lines().collect();
                for (i, line) in lines.iter().take(max_lines).enumerate() {
                    let more = i + 1 == max_lines && lines.len() > max_lines;
                    let shown = if more { format!("… {} more lines", lines.len() - i) } else { line.replace('\t', "    ") };
                    let c = if more { p.text_secondary } else { p.text };
                    let g = one_line(&painter, &shown, font.clone(), c, body.width());
                    painter.galley(pos2(body.left(), body.top() + i as f32 * line_h), g, c);
                }
            }
        }
    }

    /// The keys, as keycaps with what they do.
    fn footer(&self, ui: &mut egui::Ui, p: &Palette) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), FOOTER_H), Sense::hover());
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let hints: &[(&str, &str)] = if self.in_collection().is_some() {
                &[("Enter", "Paste"), ("Ctrl Enter", "Paste in order"), ("Alt ↑ ↓", "Move"), ("Shift Del", "Delete"), ("Esc", "Close")]
            } else {
                &[("Enter", "Paste"), ("Shift Enter", "Plain text"), ("Ctrl P", "Pin"), ("Shift Del", "Delete"), ("Esc", "Close")]
            };
            for (keys, what) in hints.iter().copied() {
                keycap(ui, keys, 18.0);
                ui.label(egui::RichText::new(what).size(12.0).color(p.text_secondary));
                ui.add_space(8.0);
            }
        });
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
    fn info_lines_leave_out_what_is_unknown() {
        let mut c = clip(1, "x", false);
        c.used = 0;
        assert_eq!(info_line(&c, 30_000), "just now");
        c.source = "chrome.exe".into();
        c.uses = 3;
        assert_eq!(info_line(&c, 5 * 60_000), "Chrome · 5 min · pasted 3×");
        c.formatted = true;
        assert_eq!(info_line(&c, 5 * 60_000), "Chrome · 5 min · formatted · pasted 3×");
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
