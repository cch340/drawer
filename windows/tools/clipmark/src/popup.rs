//! The history popup: a search box, the matching clips, and a preview of the selected one.
//!
//! The search box always has the focus, so typing searches at once. Keys:
//! - Up/Down, Page Up/Page Down: move the selection
//! - Enter: paste (with formatting, if it was copied with some); Shift+Enter: paste as plain text
//! - Ctrl+1 to Ctrl+9: paste that row
//! - Ctrl+P: pin or unpin; Shift+Delete: delete
//! - Esc: close
//!
//! Clicking a row selects it; double-clicking pastes it. The popup hides when it loses focus.

use crate::events::ClipEvent;
use crate::host::{ClipCtx, Clipmark, UiWindow};
use drawer_shell::theme::accent;
use crate::model::{Clip, Kind, TextKind, age, now_ms};
use crate::search::{Query, search};
use drawer_shell::theme::ICON_FAMILY;
use egui::{Align2, Color32, FontFamily, FontId, Key, Modifiers, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2, pos2, vec2};
use std::collections::HashMap;
use winit::event::WindowEvent;

/// The popup's size in points.
pub const SIZE: (f32, f32) = (500.0, 580.0);
const ROW_H: f32 = 52.0;
const PREVIEW_H: f32 = 132.0;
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

pub struct Popup {
    query: String,
    /// Indices into `Shared::clips` that match `query`, best first.
    matches: Vec<usize>,
    /// What `matches` was computed for: the query and the list's revision.
    matched: Option<(String, u64)>,
    /// Position in `matches`.
    selected: usize,
    /// The selected clip's id: a reload can reorder the list, so the selection follows the clip.
    selected_id: Option<i64>,
    /// Keep the selected row in view on the next frame.
    reveal: bool,
    scroll_offset: f32,
    view_height: f32,
    thumbs: HashMap<i64, Option<TextureHandle>>,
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
            matches: Vec::new(),
            matched: None,
            selected: 0,
            selected_id: None,
            reveal: true,
            scroll_offset: 0.0,
            view_height: 0.0,
            thumbs: HashMap::new(),
        }
    }

    /// Back to an empty search with the first clip selected (each time it's shown).
    pub fn reset(&mut self) {
        self.query.clear();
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

    fn selected_clip<'c>(&self, clips: &'c [Clip]) -> Option<&'c Clip> {
        self.matches.get(self.selected).and_then(|i| clips.get(*i))
    }

    fn rematch(&mut self, clips: &[Clip], revision: u64) {
        if self.matched.as_ref().is_some_and(|(q, r)| *q == self.query && *r == revision) {
            return;
        }
        let query_changed = self.matched.as_ref().is_none_or(|(q, _)| *q != self.query);
        self.matches = search(clips, &Query::parse(&self.query));
        self.matched = Some((self.query.clone(), revision));
        // A new search starts at the best match; a reload keeps the same clip selected.
        self.selected = match self.selected_id {
            Some(id) if !query_changed => self.matches.iter().position(|i| clips[*i].id == id).unwrap_or(0),
            _ => 0,
        };
        self.selected_id = self.selected_clip(clips).map(|c| c.id);
        self.reveal = true;
    }

    /// Selects row ow of the matches.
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

fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICON_FAMILY.into()))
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

/// "chrome.exe · 5 min · pasted 3×", without the parts that are unknown.
fn info_line(clip: &Clip, now: i64) -> String {
    let mut parts = Vec::new();
    if !clip.source.is_empty() {
        parts.push(clip.source.trim_end_matches(".exe").trim_end_matches(".EXE").to_string());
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

impl UiWindow<Clipmark> for Popup {
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut ClipCtx<'_>) {
        let ctx = ui.ctx().clone();
        let revision = app.shared.revision;
        self.rematch(&app.shared.clips, revision);
        self.keys(&ctx, &app.shared.clips, app.events);

        let dark = ui.visuals().dark_mode;
        let fill = if dark { Color32::from_rgb(0x26, 0x26, 0x29) } else { Color32::from_rgb(0xF9, 0xF9, 0xFB) };
        let edge = Color32::from_gray(if dark { 75 } else { 200 });
        let frame = egui::Frame::new().fill(fill).stroke(Stroke::new(1.0, edge)).inner_margin(egui::Margin::same(10));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            self.search_box(ui);
            ui.add_space(6.0);
            let list_h = (ui.available_height() - PREVIEW_H - 28.0).max(ROW_H * 2.0);
            self.list(ui, app, list_h, dark);
            ui.separator();
            self.preview(ui, app);
            self.footer(ui);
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
        [0.15, 0.15, 0.16, 1.0]
    }

    fn gpu_reset(&mut self) {
        self.thumbs.clear();
    }
}

impl Popup {
    fn search_box(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(glyph::SEARCH.to_string()).font(icon_font(16.0)).color(ui.visuals().weak_text_color()));
            let edit = egui::TextEdit::singleline(&mut self.query)
                .id(egui::Id::unique("clipmark search"))
                .hint_text("Search, or type:image  app:code  is:pinned")
                .frame(egui::Frame::NONE)
                .font(FontId::proportional(16.0))
                .desired_width(f32::INFINITY);
            let response = ui.add(edit);
            if !response.has_focus() {
                response.request_focus();
            }
        });
    }

    fn list(&mut self, ui: &mut egui::Ui, app: &mut ClipCtx<'_>, height: f32, dark: bool) {
        let clips_total = app.shared.clips.len();
        if self.matches.is_empty() {
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            let text = if clips_total == 0 { "Nothing copied yet.\nCopy something and it shows up here." } else { "No clips match" };
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, FontId::proportional(14.0), ui.visuals().weak_text_color());
            return;
        }
        // Keep the selection in view: work out the offset before the area is built.
        if self.reveal && self.view_height > 0.0 {
            let top = self.selected as f32 * ROW_H;
            if top < self.scroll_offset {
                self.scroll_offset = top;
            } else if top + ROW_H > self.scroll_offset + self.view_height {
                self.scroll_offset = top + ROW_H - self.view_height;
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
        let output = ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            area.show_rows(ui, ROW_H, self.matches.len(), |ui, rows| {
                for row in rows {
                    let index = self.matches[row];
                    let clip = app.shared.clips[index].clone();
                    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let thumb = if clip.kind == Kind::Image { self.thumb(&ctx, &app.shared.store, clip.id) } else { None };
                    self.paint_row(ui, rect, &clip, row, now, response.hovered(), dark, thumb.as_ref());
                    if response.double_clicked() {
                        pasted = Some(clip.id);
                    } else if response.clicked() {
                        clicked = Some(row);
                    }
                }
            })
        });
        let state = output.inner;
        self.scroll_offset = state.state.clamped_offset().y;
        self.view_height = state.inner_rect.height();
        if let Some(row) = clicked {
            self.select(row, &app.shared.clips);
        }
        if let Some(id) = pasted {
            app.events.push(ClipEvent::Paste { id, plain: false });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_row(&self, ui: &egui::Ui, rect: Rect, clip: &Clip, row: usize, now: i64, hovered: bool, dark: bool, thumb: Option<&TextureHandle>) {
        let p = ui.painter_at(rect);
        let visuals = ui.visuals();
        let selected = row == self.selected;
        let inner = rect.shrink2(vec2(2.0, 2.0));
        if selected {
            p.rect(inner, 6.0, accent().linear_multiply(if dark { 0.35 } else { 0.18 }), Stroke::new(1.0, accent()), egui::StrokeKind::Inside);
        } else if hovered {
            p.rect_filled(inner, 6.0, visuals.widgets.hovered.weak_bg_fill);
        }
        let text_color = visuals.text_color();
        let weak = visuals.weak_text_color();
        let mut x = inner.left() + 8.0;
        // Ctrl+N for the first nine rows.
        if row < 9 {
            p.text(pos2(x + 6.0, inner.center().y), Align2::CENTER_CENTER, format!("{}", row + 1), FontId::proportional(12.0), weak);
        }
        x += 20.0;
        // The kind's icon, or the color itself, or the thumbnail.
        let lead = Rect::from_center_size(pos2(x + 18.0, inner.center().y), vec2(36.0, 36.0));
        match (clip.text_kind(), thumb) {
            (_, Some(tex)) => {
                let size = fit(tex.size_vec2(), lead.size());
                let r = Rect::from_center_size(lead.center(), size);
                p.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            }
            (TextKind::Color([r, g, b]), _) => {
                let swatch = Rect::from_center_size(lead.center(), vec2(26.0, 26.0));
                p.rect(swatch, 6.0, Color32::from_rgb(r, g, b), Stroke::new(1.0, weak), egui::StrokeKind::Inside);
            }
            _ => {
                p.text(lead.center(), Align2::CENTER_CENTER, glyph_for(clip).to_string(), icon_font(18.0), if selected { accent() } else { weak });
            }
        }
        x = lead.right() + 10.0;
        let right = inner.right() - if clip.pinned { 30.0 } else { 10.0 };
        let width = (right - x).max(20.0);
        let title = one_line(&p, &clip.title(200), FontId::proportional(14.0), text_color, width);
        p.galley(pos2(x, inner.top() + 7.0), title, text_color);
        let info = one_line(&p, &info_line(clip, now), FontId::proportional(11.5), weak, width);
        p.galley(pos2(x, inner.top() + 27.0), info, weak);
        if clip.pinned {
            p.text(pos2(inner.right() - 16.0, inner.center().y), Align2::CENTER_CENTER, glyph::PIN.to_string(), icon_font(14.0), accent());
        }
    }

    fn preview(&mut self, ui: &mut egui::Ui, app: &mut ClipCtx<'_>) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), PREVIEW_H - 16.0), Sense::hover());
        let Some(clip) = self.selected_clip(&app.shared.clips).cloned() else { return };
        let p = ui.painter_at(rect);
        let color = ui.visuals().text_color();
        let weak = ui.visuals().weak_text_color();
        match clip.kind {
            Kind::Image => {
                let ctx = ui.ctx().clone();
                if let Some(tex) = self.thumb(&ctx, &app.shared.store, clip.id) {
                    let size = fit(tex.size_vec2(), rect.size() - vec2(0.0, 4.0));
                    let r = Rect::from_min_size(rect.left_top() + vec2(0.0, 2.0), size);
                    p.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
                }
            }
            Kind::Text | Kind::Files => {
                if let TextKind::Color([r, g, b]) = clip.text_kind() {
                    let swatch = Rect::from_min_size(rect.left_top() + vec2(0.0, 4.0), vec2(48.0, 48.0));
                    p.rect(swatch, 8.0, Color32::from_rgb(r, g, b), Stroke::new(1.0, weak), egui::StrokeKind::Inside);
                    p.text(swatch.right_center() + vec2(12.0, 0.0), Align2::LEFT_CENTER, format!("rgb({r}, {g}, {b})"), FontId::proportional(13.0), color);
                    return;
                }
                // As many lines as fit, each cut to the width.
                let font = FontId::monospace(12.5);
                let line_h = ui.fonts_mut(|f| f.row_height(&font)) + 1.0;
                let max_lines = ((rect.height() / line_h).floor() as usize).max(1);
                let lines: Vec<&str> = clip.text.lines().collect();
                for (i, line) in lines.iter().take(max_lines).enumerate() {
                    let shown = if i + 1 == max_lines && lines.len() > max_lines { format!("… {} more lines", lines.len() - i) } else { line.replace('\t', "    ") };
                    let c = if shown.starts_with("… ") && i + 1 == max_lines { weak } else { color };
                    let g = one_line(&p, &shown, font.clone(), c, rect.width());
                    p.galley(pos2(rect.left(), rect.top() + i as f32 * line_h), g, c);
                }
            }
        }
    }

    fn footer(&self, ui: &mut egui::Ui) {
        let hint = "Enter paste · Shift+Enter plain text · Ctrl+1–9 quick paste · Ctrl+P pin · Shift+Del delete";
        let font = FontId::proportional(11.0);
        let weak = ui.visuals().weak_text_color();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        let g = one_line(ui.painter(), hint, font, weak, rect.width());
        ui.painter().galley(rect.left_top(), g, weak);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: i64, text: &str, pinned: bool) -> Clip {
        Clip { id, kind: Kind::Text, text: text.into(), width: 0, height: 0, source: String::new(), created: 0, used: 0, uses: 0, pinned, formatted: false }
    }

    #[test]
    fn a_reload_keeps_the_selected_clip_and_a_new_search_starts_at_the_top() {
        let mut clips = vec![clip(1, "alpha", false), clip(2, "beta", false), clip(3, "gamma", false)];
        let mut p = Popup::new();
        p.rematch(&clips, 1);
        p.move_selection(2, &clips);
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(3));
        // A new clip arrives at the top: still on "gamma".
        clips.insert(0, clip(4, "delta", false));
        p.rematch(&clips, 2);
        assert_eq!(p.selected_clip(&clips).map(|c| c.id), Some(3));
        p.query = "a".into();
        p.rematch(&clips, 2);
        assert_eq!(p.selected, 0, "typing starts at the best match");
    }

    #[test]
    fn selection_stays_in_range() {
        let clips = vec![clip(1, "a", false), clip(2, "b", false)];
        let mut p = Popup::new();
        p.rematch(&clips, 1);
        p.move_selection(-5, &clips);
        assert_eq!(p.selected, 0);
        p.move_selection(50, &clips);
        assert_eq!(p.selected, 1);
        p.query = "zzz".into();
        p.rematch(&clips, 1);
        p.move_selection(1, &clips);
        assert_eq!(p.selected_clip(&clips), None, "no matches: nothing selected");
    }

    #[test]
    fn info_lines_leave_out_what_is_unknown() {
        let mut c = clip(1, "x", false);
        c.used = 0;
        assert_eq!(info_line(&c, 30_000), "just now");
        c.source = "chrome.exe".into();
        c.uses = 3;
        assert_eq!(info_line(&c, 5 * 60_000), "chrome · 5 min · pasted 3×");
        c.formatted = true;
        assert_eq!(info_line(&c, 5 * 60_000), "chrome · 5 min · formatted · pasted 3×");
    }

    #[test]
    fn thumbnails_fit_without_growing() {
        assert_eq!(fit(vec2(200.0, 100.0), vec2(36.0, 36.0)), vec2(36.0, 18.0));
        assert_eq!(fit(vec2(10.0, 10.0), vec2(36.0, 36.0)), vec2(10.0, 10.0));
    }
}
