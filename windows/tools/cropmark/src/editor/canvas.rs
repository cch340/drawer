//! The editor's document and tools: mouse and keys in image pixels, without egui.
//! Port of the Mac `EditorCanvasView` input handling. The window turns egui input into these
//! calls and draws what they leave behind (`visible_annotations`, `selected`, `draft_crop`).
//!
//! Text is typed into a field the window shows over the canvas (`text_field`). A press with the
//! Text tool, or a double-click on text with Select, begins it; the annotation being edited is
//! hidden while it's typed. A tool change, zoom, press elsewhere, undo or export commits it first.

use super::history::{DocState, History};
use super::view::ZoomMode;
use crate::annotations::model::{Annotation, PALETTE, Shape, StrokeSize, Tool, annotation_from_drag, constrained, step_numbers};
use crate::annotations::render::Renderer;
use crate::annotations::text::Fonts;
use crate::{PixelRect, Screenshot};
use egui::{Color32, Pos2, Rect, Vec2, vec2};
use image::RgbaImage;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CanvasKey {
    /// A plain character: a tool's letter.
    Char(char),
    Delete,
    Escape,
    /// Nudge the selection by this many points (1, or 10 with Shift).
    Arrow { dx: f32, dy: f32 },
    /// `[`
    Smaller,
    /// `]`
    Larger,
}

/// What changed on screen since the last `take_dirty`, in image pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dirty {
    None,
    Area(Rect),
    All,
}

/// Text being typed (Mac `textField`, `textOrigin`, `editingIndex`, `textFontSize`).
#[derive(Clone, PartialEq, Debug)]
pub struct TextEditState {
    /// The text annotation being edited, or `None` for new text.
    pub index: Option<usize>,
    /// The line box's top-left, in image pixels.
    pub at: Pos2,
    pub text: String,
    /// The color and size it will have: the annotation's own, changed by the palette while typing.
    pub color: Color32,
    pub font_size: f32,
}

/// A drag-move of the selection in progress (Mac `move`).
struct Move {
    start: Pos2,
    original: DocState,
    index: usize,
    moved: bool,
}

pub struct Canvas {
    pub renderer: Renderer,
    /// The capture's scale (DPI / 96, at least 1): sizes are multiplied by it.
    pub scale: f32,
    pub state: DocState,
    pub history: History,
    pub tool: Tool,
    pub color: Color32,
    pub size: StrokeSize,
    pub selected: Option<usize>,
    pub zoom_mode: ZoomMode,
    /// The annotation being drawn.
    pub draft: Option<Annotation>,
    /// The crop being dragged out.
    pub draft_crop: Option<Rect>,
    /// The ruler's drag box. Drawn by the window, never stored.
    pub measure: Option<Rect>,
    /// Text being typed; an annotation being edited is hidden from drawing meanwhile.
    text: Option<TextEditState>,
    drag_start: Option<Pos2>,
    pen_points: Vec<Pos2>,
    moving: Option<Move>,
    /// What the tiles show: the visible annotations with their step numbers.
    shown: Option<Vec<(Annotation, Option<u32>)>>,
}

impl Canvas {
    pub fn new(shot: Screenshot, size: StrokeSize, tool: Tool) -> Self {
        Canvas {
            renderer: Renderer::new(shot.image),
            scale: shot.scale.max(1.0),
            state: DocState::default(),
            history: History::default(),
            tool,
            color: PALETTE[0].1,
            size,
            selected: None,
            zoom_mode: ZoomMode::Fit,
            draft: None,
            draft_crop: None,
            measure: None,
            text: None,
            drag_start: None,
            pen_points: Vec::new(),
            moving: None,
            shown: None,
        }
    }

    /// The part of the image being shown: the crop, or the whole image.
    pub fn region(&self) -> Rect {
        let (w, h) = self.renderer.size();
        self.state.crop.unwrap_or(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32)))
    }

    // Sizes in image pixels, so they look the same at any capture scale.
    fn line_width(&self) -> f32 {
        self.size.line_width() * self.scale
    }
    fn font_size(&self) -> f32 {
        self.size.font_size() * self.scale
    }

    fn make(&self, shape: Shape) -> Annotation {
        Annotation { shape, color: self.color, line_width: self.line_width(), font_size: self.font_size() }
    }

    fn drag_annotation(&self, a: Pos2, b: Pos2) -> Annotation {
        annotation_from_drag(self.tool, a, b, self.color, self.size, self.scale)
    }

    /// The topmost annotation within 6 screen pixels of `p`.
    fn hit(&self, p: Pos2, zoom_px: f32) -> Option<usize> {
        let tolerance = 6.0 / zoom_px.max(1e-3);
        (0..self.state.annotations.len()).rev().find(|&i| self.state.annotations[i].contains(p, tolerance, Fonts::shared()))
    }

    /// Mac `mouseDown`. `p` is in image pixels and may be outside the region.
    pub fn press(&mut self, p: Pos2, clicks: u32, zoom_px: f32) {
        // Clicking away finishes the text being typed, and does nothing else.
        if self.text.is_some() {
            self.commit_text();
            return;
        }
        let region = self.region();
        let inside = p.x >= region.min.x && p.x < region.max.x && p.y >= region.min.y && p.y < region.max.y;
        let p = region.clamp(p);
        match self.tool {
            Tool::Select => match self.hit(p, zoom_px).filter(|_| inside) {
                Some(hit) => {
                    self.selected = Some(hit);
                    // A double-click on text edits it.
                    if clicks == 2 && matches!(self.state.annotations[hit].shape, Shape::Text { .. }) {
                        self.begin_text(p, Some(hit));
                        return;
                    }
                    self.moving = Some(Move { start: p, original: self.state.clone(), index: hit, moved: false });
                }
                None => self.selected = None,
            },
            // Edits the text under the press, or begins new text there.
            Tool::Text => {
                if inside {
                    let on_text = self.hit(p, zoom_px).filter(|&i| matches!(self.state.annotations[i].shape, Shape::Text { .. }));
                    self.begin_text(p, on_text);
                }
            }
            Tool::Step => {
                if inside {
                    self.add(self.make(Shape::Step { at: p }));
                }
            }
            Tool::Ruler => {
                self.drag_start = Some(p);
                self.measure = None;
            }
            Tool::Crop => {
                if inside {
                    self.drag_start = Some(p);
                    self.draft_crop = Some(Rect::from_two_pos(p, p));
                }
            }
            Tool::Pen => {
                if inside {
                    self.drag_start = Some(p);
                    self.pen_points = vec![p];
                    self.draft = Some(self.make(Shape::Pen(self.pen_points.clone())));
                }
            }
            _ => {
                if inside {
                    self.drag_start = Some(p);
                    self.draft = Some(self.drag_annotation(p, p));
                }
            }
        }
    }

    /// Mac `mouseDragged`. Shift snaps lines to 45° and makes squares.
    pub fn drag_to(&mut self, p: Pos2, shift: bool, zoom_px: f32) {
        let p = self.region().clamp(p);
        if self.tool == Tool::Select {
            if let Some(m) = &mut self.moving {
                let mut moved = m.original.clone();
                moved.annotations[m.index] = m.original.annotations[m.index].offset(p - m.start);
                self.state = moved;
                m.moved = true;
            }
            return;
        }
        let Some(start) = self.drag_start else { return };
        let end = if shift { constrained(self.tool, start, p) } else { p };
        match self.tool {
            Tool::Ruler => self.measure = Some(Rect::from_two_pos(start, end)),
            Tool::Crop => self.draft_crop = Some(Rect::from_two_pos(start, end)),
            Tool::Pen => {
                // A point whenever the pointer has moved at least one screen pixel.
                if self.pen_points.last().is_some_and(|last| last.distance(p) * zoom_px >= 1.0) {
                    self.pen_points.push(p);
                    self.draft = Some(self.make(Shape::Pen(self.pen_points.clone())));
                }
            }
            Tool::Select | Tool::Text | Tool::Step => {}
            _ => self.draft = Some(self.drag_annotation(start, end)),
        }
    }

    /// Mac `mouseUp`.
    pub fn release(&mut self, _p: Pos2) {
        self.finish_move();
        match self.tool {
            Tool::Select => {}
            Tool::Ruler => {
                if self.measure.is_some_and(|m| m.width() < 2.0 || m.height() < 2.0) {
                    self.measure = None;
                }
            }
            Tool::Crop => {
                if let Some(crop) = self.draft_crop.take() {
                    let inside = crop.intersect(self.region());
                    let clipped = PixelRect::from_rect_rounded(inside).to_rect();
                    if inside.is_positive() && clipped.width() >= 8.0 && clipped.height() >= 8.0 {
                        let mut next = self.state.clone();
                        next.crop = Some(clipped);
                        self.commit(next, "Crop", None);
                        self.set_tool(Tool::Select);
                    }
                }
            }
            _ => {
                if let Some(draft) = self.draft.take()
                    && !draft.is_tiny()
                {
                    self.add(draft);
                }
            }
        }
        self.drag_start = None;
        self.draft = None;
        self.pen_points.clear();
    }

    /// Mac `keyDown`. False means not handled: Escape with nothing selected closes the window.
    pub fn key(&mut self, k: CanvasKey) -> bool {
        // The window sends keys to the text field while text is typed; anything else (a
        // script) commits it first, so a delete or nudge can't leave it pointing at the wrong
        // annotation.
        self.commit_text();
        match k {
            CanvasKey::Escape => self.selected.take().is_some(),
            CanvasKey::Delete => {
                self.delete_selection();
                true
            }
            CanvasKey::Arrow { dx, dy } => match self.finish_move().selected_index() {
                Some(i) => {
                    let mut next = self.state.clone();
                    next.annotations[i] = next.annotations[i].offset(Vec2::new(dx, dy) * self.scale);
                    self.commit(next, "Move", Some(i));
                    true
                }
                None => false,
            },
            CanvasKey::Smaller => {
                self.set_size(self.size.smaller());
                true
            }
            CanvasKey::Larger => {
                self.set_size(self.size.larger());
                true
            }
            CanvasKey::Char(c) => match Tool::from_key(c) {
                Some(tool) => {
                    self.set_tool(tool);
                    true
                }
                None => false,
            },
        }
    }

    fn selected_index(&self) -> Option<usize> {
        self.selected.filter(|i| *i < self.state.annotations.len())
    }

    /// Mac `toolDidChange`.
    pub fn set_tool(&mut self, t: Tool) {
        if t == self.tool {
            return;
        }
        self.commit_text();
        // A move in progress is kept; a shape or crop being drawn is dropped, so the rest of
        // the drag doesn't carry on with the new tool.
        self.finish_move().cancel_drag();
        self.tool = t;
        if t != Tool::Select {
            self.selected = None;
        }
        self.measure = None;
        self.draft_crop = None;
    }

    /// Mac `colorDidChange`: also recolors the selection, as one undoable change.
    pub fn set_color(&mut self, c: Color32) {
        self.color = c;
        self.finish_move();
        // The text being typed takes the color instead.
        if let Some(t) = &mut self.text {
            t.color = c;
            return;
        }
        if let Some(i) = self.selected_index()
            && self.state.annotations[i].color != c
        {
            let mut next = self.state.clone();
            next.annotations[i].color = c;
            self.commit(next, "Color", Some(i));
        }
    }

    /// Mac `sizeDidChange`: also resizes the selection, as one undoable change.
    pub fn set_size(&mut self, s: StrokeSize) {
        if s == self.size {
            return;
        }
        self.size = s;
        self.finish_move();
        let (line_width, font_size) = (self.line_width(), self.font_size());
        // The text being typed takes the size instead.
        if let Some(t) = &mut self.text {
            t.font_size = font_size;
            return;
        }
        if let Some(i) = self.selected_index() {
            let a = &self.state.annotations[i];
            if a.line_width != line_width || a.font_size != font_size {
                let mut next = self.state.clone();
                next.annotations[i].line_width = line_width;
                next.annotations[i].font_size = font_size;
                self.commit(next, "Size", Some(i));
            }
        }
    }

    /// Every change goes through here (Mac `commit(_:actionName:select:)`).
    fn commit(&mut self, next: DocState, action: &str, select: Option<usize>) {
        let crop_changed = next.crop != self.state.crop;
        self.history.commit(&mut self.state, next, action);
        self.after_change(crop_changed, select);
    }

    fn after_change(&mut self, crop_changed: bool, select: Option<usize>) {
        self.selected = select.filter(|i| *i < self.state.annotations.len());
        if crop_changed {
            self.zoom_mode = ZoomMode::Fit;
        }
    }

    fn add(&mut self, annotation: Annotation) {
        let mut next = self.state.clone();
        let name = annotation.action_name();
        next.annotations.push(annotation);
        self.commit(next, name, None);
    }

    fn delete_selection(&mut self) {
        if let Some(i) = self.finish_move().selected_index() {
            let mut next = self.state.clone();
            next.annotations.remove(i);
            self.commit(next, "Delete", None);
        }
    }

    /// Ends a drag-move by committing it, so the history knows the moved state before
    /// anything else changes it. Edits made mid-drag (keys arrive while the button is held)
    /// call this first; the drag then stops moving the annotation. Returns `self` for chaining.
    fn finish_move(&mut self) -> &mut Self {
        if let Some(m) = self.moving.take()
            && m.moved
        {
            let moved = std::mem::replace(&mut self.state, m.original);
            self.commit(moved, "Move", Some(m.index));
        }
        self
    }

    /// Drops a gesture in progress, putting back the state from before a move. Returns
    /// whether one was showing (a moved annotation, a draft, or a crop being dragged).
    fn cancel_drag(&mut self) -> bool {
        let mut cancelled = self.draft.take().is_some() | self.draft_crop.take().is_some();
        if let Some(m) = self.moving.take()
            && m.moved
        {
            self.state = m.original;
            cancelled = true;
        }
        self.drag_start = None;
        self.pen_points.clear();
        cancelled
    }

    /// Undoes the last change, or, in the middle of a drag, just cancels the drag.
    pub fn undo(&mut self) {
        // The text being typed is committed first, so this undoes it (Mac `undoClicked`).
        self.commit_text();
        if self.cancel_drag() {
            return;
        }
        let crop = self.state.crop;
        if self.history.undo(&mut self.state).is_some() {
            self.after_change(crop != self.state.crop, None);
        }
    }

    pub fn redo(&mut self) {
        self.commit_text();
        self.cancel_drag();
        let crop = self.state.crop;
        if self.history.redo(&mut self.state).is_some() {
            self.after_change(crop != self.state.crop, None);
        }
    }

    /// The text being typed, if any.
    pub fn text_edit(&self) -> Option<&TextEditState> {
        self.text.as_ref()
    }

    /// The annotation hidden while its text is edited.
    pub fn editing(&self) -> Option<usize> {
        self.text.as_ref().and_then(|t| t.index)
    }

    /// Mac `beginText`: starts typing new text with its line box at `at`, or, when `index` is a
    /// text annotation, edits that one where it is, in its own color and size. Text already
    /// being typed is committed first.
    pub fn begin_text(&mut self, at: Pos2, index: Option<usize>) {
        self.commit_text();
        let existing = index.and_then(|i| match self.state.annotations.get(i) {
            Some(a @ Annotation { shape: Shape::Text { text, at }, .. }) => Some((i, text.clone(), *at, a.color, a.font_size)),
            _ => None,
        });
        self.text = Some(match existing {
            Some((i, text, at, color, font_size)) => TextEditState { index: Some(i), at, text, color, font_size },
            None => TextEditState { index: None, at, text: String::new(), color: self.color, font_size: self.font_size() },
        });
    }

    /// Replaces what's being typed (the field's contents).
    pub fn set_text(&mut self, s: &str) {
        if let Some(t) = &mut self.text {
            t.text = s.to_string();
        }
    }

    /// Mac `commitText`: turns the text being typed (if any) into an annotation. An emptied
    /// existing one is deleted ("Delete"), new text is added, and changed text is one "Text" step.
    pub fn commit_text(&mut self) {
        let Some(t) = self.text.take() else { return };
        let blank = t.text.trim().is_empty();
        match t.index.filter(|i| *i < self.state.annotations.len()) {
            Some(i) if blank => {
                let mut next = self.state.clone();
                next.annotations.remove(i);
                self.commit(next, "Delete", None);
            }
            Some(i) => {
                let a = &self.state.annotations[i];
                let shape = Shape::Text { text: t.text, at: t.at };
                if a.shape != shape || a.color != t.color || a.font_size != t.font_size {
                    let mut next = self.state.clone();
                    let a = &mut next.annotations[i];
                    (a.shape, a.color, a.font_size) = (shape, t.color, t.font_size);
                    self.commit(next, "Text", Some(i));
                }
            }
            None if !blank => {
                let shape = Shape::Text { text: t.text, at: t.at };
                self.add(Annotation { shape, color: t.color, line_width: self.line_width(), font_size: t.font_size });
            }
            None => {}
        }
    }

    /// Mac `discardText` (Esc): drops the text being typed; an edited annotation stays as it was.
    pub fn discard_text(&mut self) {
        self.text = None;
    }

    /// Fit or a fixed zoom. Commits the text being typed first (its field would move).
    pub fn set_zoom(&mut self, mode: ZoomMode) {
        self.commit_text();
        self.zoom_mode = mode;
    }

    /// What to draw: the document's annotations (minus text being edited) and the draft.
    pub fn visible_annotations(&self) -> Vec<Annotation> {
        let editing = self.editing();
        let mut out: Vec<Annotation> =
            self.state.annotations.iter().enumerate().filter(|(i, _)| Some(*i) != editing).map(|(_, a)| a.clone()).collect();
        out.extend(self.draft.clone());
        out
    }

    /// What changed on screen since the last call: everything the first time, then the area of
    /// the annotations that differ from what was drawn (a draft or a move covers its old and new
    /// bounds; an undo covers what it removed or brought back). The crop needs no redraw: it
    /// only changes which part of the image is shown.
    pub fn take_dirty(&mut self) -> Dirty {
        let annotations = self.visible_annotations();
        let numbers = step_numbers(&annotations);
        let now: Vec<(Annotation, Option<u32>)> = annotations.into_iter().zip(numbers).collect();
        let dirty = match &self.shown {
            None => Dirty::All,
            Some(before) => changed_area(before, &now, Fonts::shared()).map_or(Dirty::None, Dirty::Area),
        };
        self.shown = Some(now);
        dirty
    }

    /// The finished image: every annotation, at full resolution, cut to the crop.
    pub fn render_final(&mut self, fonts: &Fonts) -> RgbaImage {
        self.commit_text();
        self.renderer.export(&self.state.annotations, self.state.crop, fonts)
    }

    /// The shown region without annotations, for Copy Text (Mac `plainImage`).
    pub fn plain_image(&self) -> RgbaImage {
        let base = self.renderer.base();
        let full = PixelRect { x: 0, y: 0, w: base.width(), h: base.height() };
        let r = PixelRect::from_rect_rounded(self.region()).intersect(&full).unwrap_or(full);
        image::imageops::crop_imm(base, r.x as u32, r.y as u32, r.w, r.h).to_image()
    }
}

/// The bounds (padded by 2 × line width + 2) of the annotations that differ between two lists:
/// everything between their common start and common end.
fn changed_area(before: &[(Annotation, Option<u32>)], now: &[(Annotation, Option<u32>)], fonts: &Fonts) -> Option<Rect> {
    let start = before.iter().zip(now).take_while(|(a, b)| a == b).count();
    let most = before.len().min(now.len()) - start;
    let end = before.iter().rev().zip(now.iter().rev()).take(most).take_while(|(a, b)| a == b).count();
    before[start..before.len() - end]
        .iter()
        .chain(&now[start..now.len() - end])
        .map(|(a, _)| a.bounds(fonts).expand(a.line_width * 2.0 + 2.0))
        .reduce(|a, b| a.union(b))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::annotations::model::{PALETTE, Shape};
    use egui::{pos2, vec2};

    pub(crate) fn canvas_sized(w: u32, h: u32, scale: f32) -> Canvas {
        let image = RgbaImage::from_pixel(w, h, image::Rgba([255, 255, 255, 255]));
        Canvas::new(Screenshot { image, scale }, StrokeSize::Medium, Tool::Arrow)
    }
    pub(crate) fn canvas(scale: f32) -> Canvas {
        canvas_sized(200, 200, scale)
    }
    fn a_box() -> Annotation {
        Annotation { shape: Shape::Box(Rect::from_min_max(pos2(10., 10.), pos2(50., 50.))), color: PALETTE[0].1, line_width: 3., font_size: 20. }
    }
    fn canvas_with_box() -> Canvas {
        let mut c = canvas(1.);
        c.state = DocState { annotations: vec![a_box()], crop: None };
        c
    }
    fn canvas_with_box_selected() -> Canvas {
        let mut c = canvas_with_box();
        c.set_tool(Tool::Select);
        c.selected = Some(0);
        c
    }
    fn pen_points(c: &Canvas) -> usize {
        match &c.state.annotations[0].shape {
            Shape::Pen(points) => points.len(),
            other => panic!("not a pen: {other:?}"),
        }
    }

    #[test]
    fn drag_creates_arrow_at_capture_scale() {
        let mut c = canvas(1.25);
        c.set_tool(Tool::Arrow);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(100., 10.), false, 1.);
        c.release(pos2(100., 10.));
        assert_eq!(c.state.annotations.len(), 1);
        assert_eq!(c.state.annotations[0].line_width, 3.75);
    }
    #[test]
    fn click_without_drag_adds_nothing() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Box);
        c.press(pos2(10., 10.), 1, 1.);
        c.release(pos2(11., 11.));
        assert!(c.state.annotations.is_empty());
    }
    #[test]
    fn move_is_one_undo_step() {
        let mut c = canvas_with_box();
        c.set_tool(Tool::Select);
        c.press(pos2(15., 15.), 1, 1.);
        c.drag_to(pos2(25., 25.), false, 1.);
        c.drag_to(pos2(35., 35.), false, 1.);
        c.release(pos2(35., 35.));
        assert_eq!(c.history.undo_name(), Some("Move"));
        c.undo();
        assert_eq!(c.state, canvas_with_box().state);
    }
    #[test]
    fn nudge_and_delete() {
        let mut c = canvas_with_box_selected();
        c.key(CanvasKey::Arrow { dx: 1., dy: 0. });
        c.key(CanvasKey::Delete);
        assert!(c.state.annotations.is_empty());
    }
    #[test]
    fn letter_keys_pick_tools_and_brackets_resize() {
        let mut c = canvas(1.);
        c.key(CanvasKey::Char('r'));
        assert_eq!(c.tool, Tool::Box);
        c.key(CanvasKey::Larger);
        assert_eq!(c.size, StrokeSize::Large);
    }
    #[test]
    fn color_change_restyles_selection_once() {
        let mut c = canvas_with_box_selected();
        let n = c.history.change_count();
        c.set_color(PALETTE[4].1);
        assert_eq!(c.state.annotations[0].color, PALETTE[4].1);
        assert_eq!(c.history.change_count(), n + 1);
    }
    #[test]
    fn crop_commits_and_returns_to_select() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Crop);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(60., 60.), false, 1.);
        c.release(pos2(60., 60.));
        assert_eq!(c.state.crop, Some(Rect::from_min_max(pos2(10., 10.), pos2(60., 60.))));
        assert_eq!(c.tool, Tool::Select);
        assert_eq!(c.zoom_mode, ZoomMode::Fit);
    }
    #[test]
    fn escape_deselects_first() {
        let mut c = canvas_with_box_selected();
        assert!(c.key(CanvasKey::Escape));
        assert!(!c.key(CanvasKey::Escape));
    }
    #[test]
    fn pen_skips_points_closer_than_one_screen_pixel() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Pen);
        c.press(pos2(0., 0.), 1, 0.5);
        c.drag_to(pos2(1., 0.), false, 0.5);
        c.drag_to(pos2(3., 0.), false, 0.5);
        c.release(pos2(3., 0.));
        assert_eq!(pen_points(&c), 2);
    }

    // Beyond the brief's list.

    #[test]
    fn size_change_restyles_selection_at_capture_scale() {
        let mut c = canvas_with_box_selected();
        c.scale = 2.0;
        c.set_size(StrokeSize::Large);
        assert_eq!(c.state.annotations[0].line_width, 10.0);
        assert_eq!(c.state.annotations[0].font_size, 56.0);
        assert_eq!(c.history.undo_name(), Some("Size"));
        assert_eq!(c.selected, Some(0));
    }
    #[test]
    fn same_color_is_not_a_change() {
        let mut c = canvas_with_box_selected();
        let n = c.history.change_count();
        c.set_color(PALETTE[0].1);
        assert_eq!(c.history.change_count(), n);
    }
    #[test]
    fn nudge_uses_capture_scale_and_keeps_selection() {
        let mut c = canvas_with_box_selected();
        c.scale = 1.5;
        assert!(c.key(CanvasKey::Arrow { dx: 10., dy: 0. }));
        assert_eq!(c.state.annotations[0].shape, Shape::Box(Rect::from_min_max(pos2(25., 10.), pos2(65., 50.))));
        assert_eq!(c.selected, Some(0));
        assert_eq!(c.history.undo_name(), Some("Move"));
    }
    #[test]
    fn arrows_without_selection_are_not_handled() {
        let mut c = canvas_with_box();
        assert!(!c.key(CanvasKey::Arrow { dx: 1., dy: 0. }));
    }
    #[test]
    fn step_is_added_on_press_inside_only() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Step);
        c.press(pos2(300., 300.), 1, 1.);
        c.release(pos2(300., 300.));
        assert!(c.state.annotations.is_empty());
        c.press(pos2(40., 40.), 1, 1.);
        c.release(pos2(40., 40.));
        assert_eq!(c.state.annotations[0].shape, Shape::Step { at: pos2(40., 40.) });
    }
    #[test]
    fn drag_points_are_clamped_to_the_region() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Line);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(500., -40.), false, 1.);
        c.release(pos2(500., -40.));
        assert_eq!(c.state.annotations[0].shape, Shape::Line { from: pos2(10., 10.), to: pos2(200., 0.) });
    }
    #[test]
    fn shift_drag_makes_a_square() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Box);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(50., 30.), true, 1.);
        c.release(pos2(50., 30.));
        assert_eq!(c.state.annotations[0].shape, Shape::Box(Rect::from_min_max(pos2(10., 10.), pos2(50., 50.))));
    }
    #[test]
    fn hit_tolerance_is_six_screen_pixels() {
        let mut c = canvas(1.);
        c.state.annotations.push(Annotation {
            shape: Shape::Line { from: pos2(10., 100.), to: pos2(190., 100.) },
            color: PALETTE[0].1,
            line_width: 2.,
            font_size: 20.,
        });
        c.set_tool(Tool::Select);
        c.press(pos2(50., 113.), 1, 0.5); // 13 px away: inside 1 + 6 / 0.5
        assert_eq!(c.selected, Some(0));
        c.release(pos2(50., 113.));
        c.press(pos2(50., 113.), 1, 1.0); // outside 1 + 6
        assert_eq!(c.selected, None);
    }
    #[test]
    fn crop_smaller_than_8_px_is_ignored() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Crop);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(17., 60.), false, 1.);
        c.release(pos2(17., 60.));
        assert_eq!(c.state.crop, None);
        assert_eq!(c.tool, Tool::Crop);
    }
    #[test]
    fn undoing_a_crop_refits() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Crop);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(60., 60.), false, 1.);
        c.release(pos2(60., 60.));
        c.zoom_mode = ZoomMode::Percent(200.);
        c.undo();
        assert_eq!(c.state.crop, None);
        assert_eq!(c.zoom_mode, ZoomMode::Fit);
        assert_eq!(c.region(), Rect::from_min_size(pos2(0., 0.), vec2(200., 200.)));
    }
    #[test]
    fn region_is_the_crop() {
        let mut c = canvas(1.);
        c.state.crop = Some(Rect::from_min_max(pos2(10., 20.), pos2(60., 80.)));
        assert_eq!(c.region(), Rect::from_min_max(pos2(10., 20.), pos2(60., 80.)));
    }
    #[test]
    fn dirty_is_all_first_then_only_what_changed() {
        let mut c = canvas(1.);
        assert_eq!(c.take_dirty(), Dirty::All);
        assert_eq!(c.take_dirty(), Dirty::None);
        c.set_tool(Tool::Box);
        c.press(pos2(20., 20.), 1, 1.);
        c.drag_to(pos2(60., 50.), false, 1.);
        // The draft's bounds, padded by 2 × line width + 2.
        assert_eq!(c.take_dirty(), Dirty::Area(Rect::from_min_max(pos2(12., 12.), pos2(68., 58.))));
        c.drag_to(pos2(80., 50.), false, 1.);
        assert_eq!(c.take_dirty(), Dirty::Area(Rect::from_min_max(pos2(12., 12.), pos2(88., 58.))));
        // Committing what's already drawn changes nothing on screen.
        c.release(pos2(80., 50.));
        assert_eq!(c.take_dirty(), Dirty::None);
        c.undo();
        assert_eq!(c.take_dirty(), Dirty::Area(Rect::from_min_max(pos2(12., 12.), pos2(88., 58.))));
    }
    #[test]
    fn deleting_a_step_redraws_the_renumbered_ones() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Step);
        for p in [pos2(20., 20.), pos2(100., 100.), pos2(150., 150.)] {
            c.press(p, 1, 1.);
            c.release(p);
        }
        c.take_dirty();
        c.set_tool(Tool::Select);
        c.selected = Some(0);
        c.key(CanvasKey::Delete);
        let Dirty::Area(r) = c.take_dirty() else { panic!("expected an area") };
        assert!(r.contains(pos2(20., 20.)) && r.contains(pos2(100., 100.)) && r.contains(pos2(150., 150.)), "{r:?}");
    }
    #[test]
    fn render_final_cuts_to_the_crop() {
        let mut c = canvas(1.);
        c.state.crop = Some(Rect::from_min_max(pos2(10., 20.), pos2(60., 80.)));
        assert_eq!(c.render_final(Fonts::shared()).dimensions(), (50, 60));
    }
    #[test]
    fn tool_change_away_from_select_deselects() {
        let mut c = canvas_with_box_selected();
        c.set_tool(Tool::Arrow);
        assert_eq!(c.selected, None);
    }

    // Review I1: keys arrive while the mouse button is held, in the middle of a move.

    /// A box drawn with the tool (so history has a "Box" step), then a Select drag moving it
    /// by (10, 10) that hasn't been released.
    fn canvas_mid_move() -> Canvas {
        let mut c = canvas(1.);
        c.set_tool(Tool::Box);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(50., 50.), false, 1.);
        c.release(pos2(50., 50.));
        c.set_tool(Tool::Select);
        c.press(pos2(15., 15.), 1, 1.);
        c.drag_to(pos2(25., 25.), false, 1.);
        c
    }
    fn box_at(x: f32, y: f32) -> Shape {
        Shape::Box(Rect::from_min_max(pos2(x, y), pos2(x + 40., y + 40.)))
    }

    #[test]
    fn undo_during_a_move_only_cancels_the_move() {
        let mut c = canvas_mid_move();
        c.undo();
        assert_eq!(c.state.annotations.len(), 1);
        assert_eq!(c.state.annotations[0].shape, box_at(10., 10.));
        assert_eq!(c.history.undo_name(), Some("Box"));
        assert!(!c.history.can_redo());
        // Dragging on after the undo moves nothing, and the release commits nothing.
        c.drag_to(pos2(40., 40.), false, 1.);
        c.release(pos2(40., 40.));
        assert_eq!(c.state.annotations[0].shape, box_at(10., 10.));
        assert_eq!(c.history.undo_name(), Some("Box"));
    }
    #[test]
    fn delete_during_a_move_sticks_and_history_holds_only_committed_states() {
        let mut c = canvas_mid_move();
        assert!(c.key(CanvasKey::Delete));
        c.drag_to(pos2(35., 35.), false, 1.);
        c.release(pos2(35., 35.));
        assert!(c.state.annotations.is_empty());
        assert_eq!(c.history.undo_name(), Some("Delete"));
        c.undo();
        assert_eq!(c.state.annotations[0].shape, box_at(20., 20.)); // the move, committed first
        c.undo();
        assert_eq!(c.state.annotations[0].shape, box_at(10., 10.));
        c.undo();
        assert!(c.state.annotations.is_empty());
        assert!(!c.history.can_undo());
    }
    #[test]
    fn nudge_during_a_move_keeps_both() {
        let mut c = canvas_mid_move();
        assert!(c.key(CanvasKey::Arrow { dx: 1., dy: 0. }));
        c.drag_to(pos2(35., 35.), false, 1.);
        c.release(pos2(35., 35.));
        assert_eq!(c.state.annotations[0].shape, box_at(21., 20.));
        c.undo();
        assert_eq!(c.state.annotations[0].shape, box_at(20., 20.));
    }
    #[test]
    fn tool_change_during_a_move_commits_the_move() {
        let mut c = canvas_mid_move();
        let n = c.history.change_count();
        c.key(CanvasKey::Char('a'));
        c.release(pos2(25., 25.));
        assert_eq!(c.state.annotations[0].shape, box_at(20., 20.));
        assert_eq!(c.history.undo_name(), Some("Move"));
        assert_eq!(c.history.change_count(), n + 1);
        // A later Select click on empty space commits nothing stale.
        c.set_tool(Tool::Select);
        c.press(pos2(150., 150.), 1, 1.);
        c.release(pos2(150., 150.));
        assert_eq!(c.history.change_count(), n + 1);
    }
    #[test]
    fn restyling_during_a_move_keeps_the_move() {
        let mut c = canvas_mid_move();
        c.set_color(PALETTE[4].1);
        c.set_size(StrokeSize::Large);
        c.drag_to(pos2(35., 35.), false, 1.);
        c.release(pos2(35., 35.));
        let a = &c.state.annotations[0];
        assert_eq!((a.shape.clone(), a.color, a.line_width), (box_at(20., 20.), PALETTE[4].1, 5.0));
        assert_eq!(c.history.undo_name(), Some("Size"));
    }
    #[test]
    fn redo_during_a_move_restores_the_committed_state_first() {
        let mut c = canvas_mid_move();
        c.release(pos2(25., 25.));
        c.undo(); // undoes the move: the box is back at 10,10
        c.press(pos2(15., 15.), 1, 1.);
        c.drag_to(pos2(18., 30.), false, 1.);
        c.redo();
        assert_eq!(c.state.annotations[0].shape, box_at(20., 20.));
        assert!(!c.history.can_redo());
        c.undo();
        assert_eq!(c.state.annotations[0].shape, box_at(10., 10.));
    }

    // Task 15: text.

    /// A blue "hi" with its line box at (20, 20).
    fn canvas_with_text(s: &str) -> Canvas {
        let mut c = canvas(1.);
        let shape = Shape::Text { text: s.into(), at: pos2(20., 20.) };
        c.state = DocState { annotations: vec![Annotation { shape, color: PALETTE[4].1, line_width: 3., font_size: 20. }], crop: None };
        c
    }
    fn text_of(c: &Canvas, i: usize) -> &str {
        match &c.state.annotations[i].shape {
            Shape::Text { text, .. } => text,
            other => panic!("not text: {other:?}"),
        }
    }
    /// Text tool, a press at (20, 20), then `s` typed.
    fn typing(s: &str) -> Canvas {
        let mut c = canvas(1.);
        c.set_tool(Tool::Text);
        c.press(pos2(20., 20.), 1, 1.);
        c.set_text(s);
        c
    }

    #[test]
    fn typing_then_commit_adds_text() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Text);
        c.press(pos2(20., 20.), 1, 1.);
        c.set_text("你好 Cropmark");
        c.commit_text();
        assert!(matches!(&c.state.annotations[0].shape, Shape::Text{text, ..} if text == "你好 Cropmark"));
    }
    #[test]
    fn emptied_text_is_deleted() {
        let mut c = canvas_with_text("hi");
        c.set_tool(Tool::Text);
        c.press(pos2(21., 21.), 1, 1.);
        c.set_text("");
        c.commit_text();
        assert!(c.state.annotations.is_empty());
        assert_eq!(c.history.undo_name(), Some("Delete"));
    }
    #[test]
    fn editing_text_hides_it_from_drawing() {
        let mut c = canvas_with_text("hi");
        c.set_tool(Tool::Select);
        c.press(pos2(21., 21.), 2, 1.);
        assert!(c.visible_annotations().is_empty());
    }
    #[test]
    fn tool_change_commits_pending_text() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Text);
        c.press(pos2(20., 20.), 1, 1.);
        c.set_text("x");
        c.set_tool(Tool::Arrow);
        assert_eq!(c.state.annotations.len(), 1);
    }

    // Beyond the brief's list.

    #[test]
    fn new_text_starts_at_the_press_in_the_current_style() {
        let mut c = canvas(2.);
        c.set_color(PALETTE[3].1);
        let t = typing("").text_edit().cloned();
        assert_eq!(t.map(|t| (t.index, t.at, t.text)), Some((None, pos2(20., 20.), String::new())));
        c.set_tool(Tool::Text);
        c.press(pos2(30., 40.), 1, 1.);
        let t = c.text_edit().unwrap();
        assert_eq!((t.color, t.font_size), (PALETTE[3].1, 40.0));
        c.set_text("x");
        c.commit_text();
        let a = &c.state.annotations[0];
        assert_eq!((a.shape.clone(), a.color, a.font_size, a.line_width), (Shape::Text { text: "x".into(), at: pos2(30., 40.) }, PALETTE[3].1, 40.0, 6.0));
        assert_eq!(c.history.undo_name(), Some("Text"));
        assert_eq!(c.text_edit(), None);
    }
    #[test]
    fn double_click_edits_text_in_place_and_commits_one_text_step() {
        let mut c = canvas_with_text("hi");
        c.set_tool(Tool::Select);
        c.press(pos2(21., 21.), 1, 1.);
        assert_eq!(c.text_edit(), None, "a single click only selects");
        c.release(pos2(21., 21.));
        c.press(pos2(21., 21.), 2, 1.);
        let t = c.text_edit().unwrap();
        assert_eq!((t.index, t.at, t.text.as_str(), t.color, t.font_size), (Some(0), pos2(20., 20.), "hi", PALETTE[4].1, 20.0));
        assert_eq!(c.editing(), Some(0));
        c.drag_to(pos2(60., 60.), false, 1.);
        c.release(pos2(60., 60.));
        assert_eq!(c.state.annotations[0].shape, Shape::Text { text: "hi".into(), at: pos2(20., 20.) }, "a double-click doesn't move it");
        c.set_text("hello");
        c.commit_text();
        assert_eq!(text_of(&c, 0), "hello");
        assert_eq!(c.history.undo_name(), Some("Text"));
        assert_eq!(c.history.change_count(), 1);
        assert_eq!(c.selected, Some(0));
        assert_eq!(c.editing(), None);
        assert_eq!(c.visible_annotations().len(), 1);
    }
    #[test]
    fn text_tool_on_text_edits_it_and_elsewhere_starts_new() {
        let mut c = canvas_with_text("hi");
        c.set_tool(Tool::Text);
        c.press(pos2(21., 21.), 1, 1.);
        assert_eq!(c.text_edit().map(|t| t.index), Some(Some(0)));
        c.commit_text();
        c.press(pos2(150., 150.), 1, 1.);
        assert_eq!(c.text_edit().map(|t| (t.index, t.at)), Some((None, pos2(150., 150.))));
    }
    #[test]
    fn text_tool_outside_the_image_does_nothing() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Text);
        c.press(pos2(250., 20.), 1, 1.);
        assert_eq!(c.text_edit(), None);
    }
    #[test]
    fn unchanged_or_blank_text_commits_nothing() {
        let mut c = canvas_with_text("hi");
        c.set_tool(Tool::Text);
        c.press(pos2(21., 21.), 1, 1.);
        c.commit_text();
        assert_eq!(c.history.change_count(), 0);
        let mut c = typing("   ");
        c.commit_text();
        assert!(c.state.annotations.is_empty());
        assert_eq!(c.history.change_count(), 0);
    }
    #[test]
    fn discarding_keeps_the_original() {
        let mut c = typing("x");
        c.discard_text();
        assert!(c.state.annotations.is_empty());
        assert_eq!(c.text_edit(), None);
        let mut c = canvas_with_text("hi");
        c.set_tool(Tool::Select);
        c.press(pos2(21., 21.), 2, 1.);
        c.set_text("");
        c.discard_text();
        assert_eq!(text_of(&c, 0), "hi");
        assert_eq!(c.visible_annotations().len(), 1);
        assert_eq!(c.history.change_count(), 0);
    }
    #[test]
    fn a_press_while_typing_commits_and_does_nothing_else() {
        let mut c = typing("a");
        c.press(pos2(100., 100.), 1, 1.);
        assert_eq!(c.state.annotations.len(), 1);
        assert_eq!(c.text_edit(), None, "no new text starts");
        c.release(pos2(100., 100.));
        assert_eq!(c.state.annotations.len(), 1);
    }
    #[test]
    fn color_and_size_apply_to_the_text_being_typed() {
        let mut c = typing("x");
        c.set_color(PALETTE[4].1);
        c.set_size(StrokeSize::Large);
        assert_eq!(c.history.change_count(), 0);
        c.commit_text();
        let a = &c.state.annotations[0];
        assert_eq!((a.color, a.font_size), (PALETTE[4].1, 28.0));
        assert_eq!(c.history.change_count(), 1);
    }
    #[test]
    fn restyling_edited_text_is_one_text_step_and_leaves_the_selection_alone() {
        let mut c = canvas_with_text("hi");
        let other = a_box().offset(vec2(100., 100.));
        c.state.annotations.push(other.clone());
        c.set_tool(Tool::Select);
        c.press(pos2(21., 21.), 2, 1.);
        c.set_color(PALETTE[0].1);
        c.commit_text();
        assert_eq!(c.state.annotations[0].color, PALETTE[0].1);
        assert_eq!(c.state.annotations[1], other);
        assert_eq!((c.history.change_count(), c.history.undo_name()), (1, Some("Text")));
    }
    #[test]
    fn export_zoom_and_undo_commit_pending_text_first() {
        let mut c = typing("x");
        c.render_final(Fonts::shared());
        assert_eq!(c.state.annotations.len(), 1);
        let mut c = typing("x");
        c.set_zoom(ZoomMode::Percent(200.));
        assert_eq!((c.state.annotations.len(), c.zoom_mode), (1, ZoomMode::Percent(200.)));
        let mut c = typing("x");
        c.undo();
        assert!(c.state.annotations.is_empty());
        assert_eq!(c.history.redo_name(), Some("Text"));
    }
    #[test]
    fn keys_commit_pending_text_before_changing_anything() {
        let mut c = canvas_with_text("hi");
        let other = a_box().offset(vec2(100., 100.));
        c.state.annotations.push(other.clone());
        c.set_tool(Tool::Select);
        c.press(pos2(21., 21.), 2, 1.);
        c.set_text("changed");
        c.key(CanvasKey::Delete);
        assert_eq!(c.text_edit(), None);
        assert_eq!(c.state.annotations, vec![other], "the edited text was committed, then deleted");
        c.undo();
        assert_eq!(text_of(&c, 0), "changed");
    }
    #[test]
    fn beginning_new_text_commits_the_old() {
        let mut c = typing("first");
        c.begin_text(pos2(100., 100.), None);
        assert_eq!(text_of(&c, 0), "first");
        assert_eq!(c.text_edit().map(|t| t.at), Some(pos2(100., 100.)));
    }
    #[test]
    fn editing_text_redraws_where_it_was() {
        let mut c = canvas_with_text("hi");
        c.take_dirty();
        let bounds = c.state.annotations[0].bounds(Fonts::shared());
        c.set_tool(Tool::Select);
        c.press(pos2(21., 21.), 2, 1.);
        let Dirty::Area(r) = c.take_dirty() else { panic!("expected an area") };
        assert!(r.contains_rect(bounds), "{r:?} {bounds:?}");
    }
    #[test]
    fn tool_change_mid_draw_drops_the_draft() {
        let mut c = canvas(1.);
        c.set_tool(Tool::Box);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(60., 60.), false, 1.);
        c.set_tool(Tool::Arrow);
        assert_eq!(c.draft, None);
        c.drag_to(pos2(90., 90.), false, 1.);
        assert_eq!(c.draft, None, "the drag no longer draws");
        c.release(pos2(90., 90.));
        assert!(c.state.annotations.is_empty());
        assert_eq!(c.history.change_count(), 0);
        c.set_tool(Tool::Crop);
        c.press(pos2(10., 10.), 1, 1.);
        c.drag_to(pos2(60., 60.), false, 1.);
        c.set_tool(Tool::Select);
        c.release(pos2(60., 60.));
        assert_eq!(c.state.crop, None);
    }
}
