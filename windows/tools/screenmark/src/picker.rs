//! Choosing what to record: every screen frozen and dimmed; drag out an area, or click a window.
//! One of these per monitor.

use crate::events::RecEvent;
use crate::host::{RecCtx, Screenmark, UiWindow};
use drawer_shell::PixelRect;
use drawer_shell::area::OverlayModel;
use drawer_shell::marks::{paint_crop_marks, paint_hud_label};
use drawer_shell::theme::accent;
use egui::{Color32, FontId, Pos2, Rect, Stroke, pos2, vec2};
use image::RgbaImage;
use std::sync::Arc;

/// Anything smaller can't be recorded (`screen::fit`).
const SMALLEST: u32 = 64;

pub struct Picker {
    /// The monitor's place on the virtual screen.
    monitor: PixelRect,
    shot: Arc<RgbaImage>,
    texture: Option<egui::TextureHandle>,
    model: OverlayModel,
    finished: bool,
    too_small: bool,
}

impl Picker {
    pub fn new(monitor: PixelRect, shot: Arc<RgbaImage>, windows: Vec<PixelRect>) -> Picker {
        let model = OverlayModel::new(shot.dimensions(), windows);
        Picker { monitor, shot, texture: None, model, finished: false, too_small: false }
    }

    fn finish(&mut self, area: Option<PixelRect>, app: &mut RecCtx) {
        if !self.finished {
            self.finished = true;
            app.events.push(RecEvent::Picked(area.map(|a| a.translate(self.monitor.x, self.monitor.y))));
        }
    }

    fn release(&mut self, p: Pos2, app: &mut RecCtx) {
        if let Some(area) = self.model.release(p) {
            self.too_small = area.w < SMALLEST || area.h < SMALLEST;
            if !self.too_small {
                self.finish(Some(area), app);
            }
        }
    }
}

impl UiWindow<Screenmark> for Picker {
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut RecCtx) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let (iw, ih) = self.shot.dimensions();
        let to_px = iw as f32 / screen.width().max(1.0);
        let shot = self.shot.clone();
        let texture = self.texture.get_or_insert_with(|| {
            let image = egui::ColorImage::from_rgba_unmultiplied([iw as usize, ih as usize], shot.as_raw());
            ctx.load_texture("picker", image, egui::TextureOptions::LINEAR)
        });
        let painter = ui.painter().clone();
        painter.image(texture.id(), screen, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);

        let to_image = |p: Pos2| ((p - screen.min) * to_px).to_pos2();
        let to_screen = |r: Rect| Rect::from_min_max(screen.min + r.min.to_vec2() / to_px, screen.min + r.max.to_vec2() / to_px);
        let (at, pressed, down, released, cancel) = ctx.input(|i| {
            (
                i.pointer.hover_pos().or(i.pointer.interact_pos()),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.secondary_pressed() || i.key_pressed(egui::Key::Escape),
            )
        });
        if !self.finished {
            if let Some(p) = at.map(to_image) {
                if pressed {
                    self.model.press(p);
                } else if down {
                    self.model.drag(p);
                } else {
                    self.model.pointer_moved(p);
                }
                if released {
                    self.release(p, app);
                }
            }
            if cancel {
                self.finish(None, app);
            }
        }

        let dragging = self.model.dragging();
        let dim = Color32::from_black_alpha(97);
        match self.model.highlight() {
            Some(area) => {
                let h = to_screen(area);
                for r in [
                    Rect::from_min_max(screen.min, pos2(screen.max.x, h.min.y)),
                    Rect::from_min_max(pos2(screen.min.x, h.max.y), screen.max),
                    Rect::from_min_max(pos2(screen.min.x, h.min.y), pos2(h.min.x, h.max.y)),
                    Rect::from_min_max(pos2(h.max.x, h.min.y), pos2(screen.max.x, h.max.y)),
                ] {
                    painter.rect_filled(r, 0.0, dim);
                }
                if !dragging {
                    painter.rect_filled(h, 0.0, accent().gamma_multiply(0.07));
                }
                painter.rect_stroke(h.expand(0.5), 0.0, Stroke::new(1.0, Color32::from_white_alpha(191)), egui::StrokeKind::Middle);
                paint_crop_marks(&painter, h, if dragging { Color32::WHITE } else { accent() }, 2.0, 16.0, 5.0);
                let px = PixelRect::from_rect_rounded(area);
                let below = h.max.y + 30.0;
                let y = if below + 12.0 < screen.max.y { below } else { h.max.y - 24.0 };
                paint_hud_label(&painter, &format!("{} × {}", px.w, px.h), pos2(h.center().x, y), screen);
            }
            None => {
                painter.rect_filled(screen, 0.0, dim);
            }
        }
        if !dragging {
            let text = if self.too_small { "That's too small to record: drag a bigger area" } else { "Drag to record an area, or click a window    ·    Esc cancels" };
            hint(&painter, text, screen);
        }
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    }

    /// Alt+F4 cancels, as Esc does: the app then closes every monitor's picker.
    fn close_requested(&mut self, app: &mut RecCtx) -> bool {
        self.finish(None, app);
        false
    }

    fn gpu_reset(&mut self) {
        self.texture = None;
    }
}

fn hint(painter: &egui::Painter, text: &str, screen: Rect) {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(13.0), Color32::WHITE);
    let bar = Rect::from_center_size(pos2(screen.center().x, screen.max.y - 31.0), vec2(galley.size().x + 36.0, 38.0));
    painter.rect_filled(bar, 19.0, Color32::from_rgba_unmultiplied(28, 28, 30, 225));
    painter.rect_stroke(bar, 19.0, Stroke::new(1.0, Color32::from_white_alpha(30)), egui::StrokeKind::Inside);
    painter.galley(bar.center() - galley.size() / 2.0, galley, Color32::WHITE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{Shared, Stage};
    use crate::settings::Settings;
    use winit::window::WindowId;

    fn with(picker: &mut Picker, f: impl FnOnce(&mut Picker, &mut RecCtx)) -> Vec<Option<PixelRect>> {
        let mut shared = Shared { settings: Settings::default(), stage: Stage::Ready, timeline: None, stop_keys: None, compressing: Vec::new() };
        let mut events = Vec::new();
        f(picker, &mut RecCtx { window: WindowId::dummy(), shared: &mut shared, events: &mut events });
        events.into_iter().map(|e| if let RecEvent::Picked(a) = e { a } else { panic!("{e:?}") }).collect()
    }

    fn picker() -> Picker {
        let window = PixelRect { x: 200, y: 200, w: 100, h: 100 };
        Picker::new(PixelRect { x: -400, y: 50, w: 400, h: 400 }, Arc::new(RgbaImage::new(400, 400)), vec![window])
    }

    #[test]
    fn an_area_is_given_on_the_virtual_screen_and_once() {
        let mut p = picker();
        let got = with(&mut p, |p, app| {
            p.model.press(pos2(10.0, 20.0));
            p.model.drag(pos2(110.0, 120.0));
            p.release(pos2(110.0, 120.0), app);
            p.finish(None, app);
        });
        assert_eq!(got, [Some(PixelRect { x: -390, y: 70, w: 100, h: 100 })]);
    }

    #[test]
    fn a_click_takes_the_window_and_a_tiny_drag_nothing() {
        let mut p = picker();
        let got = with(&mut p, |p, app| {
            p.model.press(pos2(10.0, 10.0));
            p.release(pos2(30.0, 30.0), app);
        });
        assert!(got.is_empty() && p.too_small, "20 pixels can't be recorded; the picker stays open");
        let got = with(&mut p, |p, app| {
            p.model.press(pos2(250.0, 250.0));
            p.release(pos2(250.0, 250.0), app);
        });
        assert_eq!(got, [Some(PixelRect { x: -200, y: 250, w: 100, h: 100 })]);
    }

    #[test]
    fn closing_one_cancels() {
        let mut p = picker();
        assert_eq!(with(&mut p, |p, app| assert!(!p.close_requested(app))), [None]);
    }
}
