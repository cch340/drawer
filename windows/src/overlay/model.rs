//! What the selection overlay tracks for one monitor, in that monitor's image pixels:
//! the pointer, a drag in progress, and the windows that can be clicked.
//! Port of the Mac `SelectionView` mouse handling.

use crate::PixelRect;
use egui::{Pos2, Rect};

pub struct OverlayModel {
    pub size: (u32, u32),
    /// Monitor-local window rects, front to back.
    pub windows: Vec<PixelRect>,
    pub pointer: Option<Pos2>,
    press: Option<Pos2>,
    current: Option<Pos2>,
    pressed_window: Option<PixelRect>,
}

impl OverlayModel {
    pub fn new(size: (u32, u32), windows: Vec<PixelRect>) -> Self {
        OverlayModel { size, windows, pointer: None, press: None, current: None, pressed_window: None }
    }

    pub fn pointer_moved(&mut self, p: Pos2) {
        self.pointer = Some(p);
    }

    pub fn press(&mut self, p: Pos2) {
        self.press = Some(p);
        self.current = Some(p);
        self.pointer = Some(p);
        self.pressed_window = self.window_at(p);
    }

    pub fn drag(&mut self, p: Pos2) {
        if self.press.is_some() {
            self.current = Some(p);
        }
        self.pointer = Some(p);
    }

    /// A drag at least 3 px wide and high selects that area; anything smaller is a click,
    /// which picks the window that was under the press. `None` keeps the overlay open.
    pub fn release(&mut self, p: Pos2) -> Option<PixelRect> {
        let start = self.press.take()?;
        self.current = None;
        let window = self.pressed_window.take();
        let area = self.clipped(Rect::from_two_pos(start, p));
        match area {
            Some(a) if a.width() >= 3.0 && a.height() >= 3.0 => {
                let bounds = PixelRect { x: 0, y: 0, w: self.size.0, h: self.size.1 };
                PixelRect::from_rect_rounded(a).intersect(&bounds)
            }
            _ => window,
        }
    }

    pub fn hovered_window(&self) -> Option<PixelRect> {
        self.pointer.and_then(|p| self.window_at(p))
    }

    /// Whether an area is being dragged out (rather than a click in progress).
    pub fn dragging(&self) -> bool {
        self.drag_rect().is_some_and(|r| r.width() >= 3.0 || r.height() >= 3.0)
    }

    /// The area being dragged, or else the window under the pointer.
    pub fn highlight(&self) -> Option<Rect> {
        if self.dragging() { self.drag_rect() } else { self.hovered_window().map(|w| w.to_rect()) }
    }

    fn drag_rect(&self) -> Option<Rect> {
        self.clipped(Rect::from_two_pos(self.press?, self.current?))
    }

    /// `r` cut to the monitor; `None` when it lies entirely outside.
    fn clipped(&self, r: Rect) -> Option<Rect> {
        let bounds = Rect::from_min_size(Pos2::ZERO, egui::vec2(self.size.0 as f32, self.size.1 as f32));
        let c = r.intersect(bounds);
        (c.width() >= 0.0 && c.height() >= 0.0).then_some(c)
    }

    fn window_at(&self, p: Pos2) -> Option<PixelRect> {
        self.windows.iter().copied().find(|w| w.to_rect().contains(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    fn r(x: i32, y: i32, w: u32, h: u32) -> PixelRect {
        PixelRect { x, y, w, h }
    }

    #[test]
    fn short_drag_picks_window_under_press() {
        let mut m = OverlayModel::new((1000, 800), vec![r(100, 100, 300, 200)]);
        m.press(pos2(150., 150.));
        m.drag(pos2(152., 151.));
        assert_eq!(m.release(pos2(152., 151.)), Some(r(100, 100, 300, 200)));
    }

    #[test]
    fn three_px_drag_selects_area() {
        let mut m = OverlayModel::new((1000, 800), vec![]);
        m.press(pos2(10., 10.));
        m.drag(pos2(13., 13.));
        assert!(m.dragging());
        assert_eq!(m.release(pos2(13.5, 20.2)), Some(r(10, 10, 4, 11)));
    }

    #[test]
    fn thin_drag_is_a_click() {
        let mut m = OverlayModel::new((1000, 800), vec![r(0, 0, 500, 500)]);
        m.press(pos2(10., 10.));
        m.drag(pos2(200., 11.));
        assert_eq!(m.release(pos2(200., 11.)), Some(r(0, 0, 500, 500)));
    }

    #[test]
    fn click_on_nothing_keeps_overlay_open() {
        let mut m = OverlayModel::new((1000, 800), vec![]);
        m.press(pos2(5., 5.));
        assert_eq!(m.release(pos2(5., 5.)), None);
    }

    #[test]
    fn topmost_window_wins() {
        let mut m = OverlayModel::new((1000, 800), vec![r(0, 0, 500, 500), r(0, 0, 900, 700)]);
        m.pointer_moved(pos2(100., 100.));
        assert_eq!(m.hovered_window(), Some(r(0, 0, 500, 500)));
        assert_eq!(m.highlight(), Some(r(0, 0, 500, 500).to_rect()));
    }

    #[test]
    fn release_returns_physical_pixel_rect() {
        let mut m = OverlayModel::new((3200, 1800), vec![]);
        m.press(pos2(100., 100.));
        m.drag(pos2(1350., 850.));
        assert_eq!(m.release(pos2(1350., 850.)), Some(r(100, 100, 1250, 750)));
    }

    #[test]
    fn drag_is_clipped_to_monitor() {
        let mut m = OverlayModel::new((1000, 800), vec![]);
        m.press(pos2(900., 700.));
        m.drag(pos2(1200., 900.));
        assert_eq!(m.release(pos2(1200., 900.)), Some(r(900, 700, 100, 100)));
    }

    #[test]
    fn highlight_follows_the_drag() {
        let mut m = OverlayModel::new((1000, 800), vec![r(0, 0, 900, 700)]);
        m.press(pos2(10., 10.));
        m.drag(pos2(60., 40.));
        assert_eq!(m.highlight(), Some(Rect::from_min_max(pos2(10., 10.), pos2(60., 40.))));
    }
}
