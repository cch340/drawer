//! One monitor's overlay window: the frozen capture, dimming with a hole for the selection or
//! the window under the pointer, crop marks, the size label, the magnifier and the hint bar.
//! Port of the Mac `SelectionView` drawing.

use super::model::OverlayModel;
use crate::PixelRect;
use crate::annotations::pixels::color_at;
use crate::app::events::AppEvent;
use crate::app::host::{AppCtx, Cropmark, UiWindow};
use crate::ui::brand::{accent, paint_crop_marks, paint_hud_label};
use egui::{Color32, FontId, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use image::RgbaImage;
use std::sync::Arc;

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum OverlayOutcome {
    /// A rect in the monitor's pixels.
    Selected(PixelRect),
    Cancelled,
    /// "#RRGGBB" of the pixel under the pointer.
    ColorPicked(String),
}

/// Magnifier: 15 × 15 pixels, each drawn 8 points wide, in a circle.
const LOUPE_CELLS: i32 = 15;
const LOUPE_CELL: f32 = 8.0;

pub struct OverlayWindow {
    monitor: usize,
    shot: Arc<RgbaImage>,
    texture: Option<egui::TextureHandle>,
    model: OverlayModel,
    hint: String,
    finished: bool,
}

impl OverlayWindow {
    pub fn new(monitor: usize, shot: Arc<RgbaImage>, model: OverlayModel, hint: impl Into<String>) -> Self {
        OverlayWindow { monitor, shot, texture: None, model, hint: hint.into(), finished: false }
    }

    fn finish(&mut self, outcome: OverlayOutcome, app: &mut AppCtx) {
        if !self.finished {
            self.finished = true;
            app.events.push(AppEvent::OverlayDone { monitor: self.monitor, outcome });
        }
    }
}

impl UiWindow<Cropmark> for OverlayWindow {
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut AppCtx) {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let (iw, ih) = self.shot.dimensions();
        // Image pixels per point: the monitor's scale for real captures.
        let to_px = iw as f32 / screen.width().max(1.0);
        let shot = self.shot.clone();
        let texture = self
            .texture
            .get_or_insert_with(|| {
                let image = egui::ColorImage::from_rgba_unmultiplied([iw as usize, ih as usize], shot.as_raw());
                let options = egui::TextureOptions {
                    magnification: egui::TextureFilter::Nearest,
                    minification: egui::TextureFilter::Linear,
                    ..egui::TextureOptions::LINEAR
                };
                ctx.load_texture("overlay", image, options)
            })
            .clone();
        let painter = ui.painter().clone();
        painter.image(texture.id(), screen, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);

        // Input, in image pixels.
        let to_image = |p: Pos2| ((p - screen.min) * to_px).to_pos2();
        let to_screen = |r: Rect| Rect::from_min_max(screen.min + r.min.to_vec2() / to_px, screen.min + r.max.to_vec2() / to_px);
        let (hover, interact, pressed, down, released, right, escape, c) = ctx.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.interact_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.primary_released(),
                i.pointer.secondary_pressed(),
                i.key_pressed(egui::Key::Escape),
                i.key_pressed(egui::Key::C),
            )
        });
        if !self.finished {
            if let Some(p) = hover.or(interact) {
                let ip = to_image(p);
                if pressed {
                    self.model.press(ip);
                } else if down {
                    self.model.drag(ip);
                } else {
                    self.model.pointer_moved(ip);
                }
            }
            if released
                && let Some(p) = interact.or(hover)
                && let Some(rect) = self.model.release(to_image(p))
            {
                self.finish(OverlayOutcome::Selected(rect), app);
            }
            if right || escape {
                self.finish(OverlayOutcome::Cancelled, app);
            }
            if c && let Some(p) = self.model.pointer {
                let hex = color_at(&self.shot, p.x as i64, p.y as i64).hex();
                self.finish(OverlayOutcome::ColorPicked(hex), app);
            }
        }

        // Dimming, with a hole for the selection or the hovered window.
        let dragging = self.model.dragging();
        let hole = self.model.highlight().map(to_screen);
        let dim = Color32::from_black_alpha(97); // 0.38
        match hole {
            Some(h) => {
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
                let px = PixelRect::from_rect_rounded(self.model.highlight().expect("hole has a rect"));
                let below = h.max.y + 30.0;
                let y = if below + 12.0 < screen.max.y { below } else { h.max.y - 24.0 };
                paint_hud_label(&painter, &format!("{} × {}", px.w, px.h), pos2(h.center().x, y), screen);
            }
            None => {
                painter.rect_filled(screen, 0.0, dim);
            }
        }

        if let Some(p) = self.model.pointer {
            let pointer = screen.min + p.to_vec2() / to_px;
            draw_loupe(&painter, &texture, &self.shot, p, pointer, screen);
        }
        if !dragging {
            draw_hint(&painter, &self.hint, screen);
        }
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
    }

    /// Alt+F4 or Alt+Space › Close cancels the capture, as Esc does: the App then closes every
    /// monitor's overlay and stops being busy. Closing only this window would leave the capture
    /// running, and every later capture ignored.
    fn close_requested(&mut self, app: &mut AppCtx) -> bool {
        self.finish(OverlayOutcome::Cancelled, app);
        false
    }

    fn gpu_reset(&mut self) {
        self.texture = None;
    }
}

/// The magnifier near the pointer: a circle of 15 × 15 sharp pixels with a grid, the center
/// pixel outlined, and a capsule with its color, hex code and position.
fn draw_loupe(painter: &egui::Painter, texture: &egui::TextureHandle, shot: &RgbaImage, image_p: Pos2, pointer: Pos2, screen: Rect) {
    let d = LOUPE_CELLS as f32 * LOUPE_CELL;
    let label_h = 34.0;
    let mut origin = pointer + vec2(28.0, 28.0);
    if origin.x + d > screen.max.x - 8.0 {
        origin.x = pointer.x - 28.0 - d;
    }
    if origin.y + d + label_h > screen.max.y - 8.0 {
        origin.y = pointer.y - 28.0 - d - label_h;
    }
    let bounds = Rect::from_min_size(origin, Vec2::splat(d));
    let c = bounds.center();
    let r = d / 2.0;
    let (iw, ih) = (shot.width() as f32, shot.height() as f32);
    let (px, py) = (image_p.x.floor(), image_p.y.floor());
    let uv_center = pos2((px + 0.5) / iw, (py + 0.5) / ih);
    let half = LOUPE_CELLS as f32 / 2.0;
    let uv_radius = vec2(half / iw, half / ih);

    painter.circle_filled(c + vec2(0.0, 2.0), r + 3.0, Color32::from_black_alpha(70));
    let mut mesh = egui::Mesh::with_texture(texture.id());
    let segments = 72;
    mesh.vertices.push(egui::epaint::Vertex { pos: c, uv: uv_center, color: Color32::WHITE });
    for i in 0..=segments {
        let a = i as f32 / segments as f32 * std::f32::consts::TAU;
        let dir = vec2(a.cos(), a.sin());
        let uv = pos2(uv_center.x + dir.x * uv_radius.x, uv_center.y + dir.y * uv_radius.y);
        mesh.vertices.push(egui::epaint::Vertex { pos: c + dir * r, uv, color: Color32::WHITE });
        if i > 0 {
            mesh.indices.extend_from_slice(&[0, i, i + 1]);
        }
    }
    painter.add(egui::Shape::mesh(mesh));

    // Grid lines, clipped to the circle by chord length.
    let grid = Stroke::new(0.5, Color32::from_white_alpha(20));
    for j in -7..=8 {
        let offset = (j as f32 - 0.5) * LOUPE_CELL;
        let chord = (r * r - offset * offset).max(0.0).sqrt();
        painter.line_segment([pos2(c.x + offset, c.y - chord), pos2(c.x + offset, c.y + chord)], grid);
        painter.line_segment([pos2(c.x - chord, c.y + offset), pos2(c.x + chord, c.y + offset)], grid);
    }
    let center_cell = Rect::from_center_size(c, Vec2::splat(LOUPE_CELL));
    painter.rect_stroke(center_cell.expand(1.0), 0.0, Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Middle);
    painter.rect_stroke(center_cell, 0.0, Stroke::new(1.0, Color32::WHITE), egui::StrokeKind::Middle);
    painter.circle_stroke(c, r - 1.5, Stroke::new(3.0, Color32::WHITE));

    // Label: color swatch, hex, position.
    let rgb = color_at(shot, px as i64, py as i64);
    let hex = painter.layout_no_wrap(rgb.hex(), FontId::monospace(12.0), Color32::WHITE);
    let position = painter.layout_no_wrap(format!("{}, {}", px as i64, py as i64), FontId::monospace(11.0), Color32::from_white_alpha(153));
    let width = 12.0 + 12.0 + 8.0 + hex.size().x + 10.0 + position.size().x + 12.0;
    let pill = Rect::from_min_size(pos2(c.x - width / 2.0, bounds.max.y + 8.0), vec2(width, 26.0));
    painter.rect_filled(pill, 13.0, Color32::from_black_alpha(199));
    let swatch = pos2(pill.min.x + 18.0, pill.center().y);
    painter.circle_filled(swatch, 6.0, Color32::from_rgb(rgb.r, rgb.g, rgb.b));
    painter.circle_stroke(swatch, 6.0, Stroke::new(1.0, Color32::from_white_alpha(178)));
    let hex_x = pill.min.x + 32.0;
    painter.galley(pos2(hex_x, pill.center().y - hex.size().y / 2.0), hex.clone(), Color32::WHITE);
    painter.galley(pos2(hex_x + hex.size().x + 10.0, pill.center().y - position.size().y / 2.0), position, Color32::WHITE);
}

/// The hint along the bottom: what to do, then the keys that matter.
fn draw_hint(painter: &egui::Painter, action: &str, screen: Rect) {
    let white = Color32::WHITE;
    let action = painter.layout_no_wrap(action.to_string(), FontId::proportional(13.0), white);
    let parts: Vec<(std::sync::Arc<egui::Galley>, std::sync::Arc<egui::Galley>)> = [("Click", "Window"), ("C", "Copy color"), ("Esc", "Cancel")]
        .into_iter()
        .map(|(key, text)| {
            (
                painter.layout_no_wrap(key.to_string(), FontId::proportional(11.0), white),
                painter.layout_no_wrap(text.to_string(), FontId::proportional(12.0), Color32::from_white_alpha(220)),
            )
        })
        .collect();
    let keycap_w = |g: &egui::Galley| g.size().x + 12.0;
    let content_w = action.size().x
        + 14.0 * 2.0
        + 1.0
        + parts.iter().map(|(k, t)| keycap_w(k) + 6.0 + t.size().x).sum::<f32>()
        + 14.0 * (parts.len() as f32 - 1.0);
    let height = 38.0;
    let bar = Rect::from_center_size(pos2(screen.center().x, screen.max.y - 12.0 - height / 2.0), vec2(content_w + 36.0, height));
    painter.rect_filled(bar, height / 2.0, Color32::from_rgba_unmultiplied(28, 28, 30, 225));
    painter.rect_stroke(bar, height / 2.0, Stroke::new(1.0, Color32::from_white_alpha(30)), egui::StrokeKind::Inside);
    let mut x = bar.min.x + 18.0;
    let cy = bar.center().y;
    painter.galley(pos2(x, cy - action.size().y / 2.0), action.clone(), white);
    x += action.size().x + 14.0;
    painter.line_segment([pos2(x, cy - 7.0), pos2(x, cy + 7.0)], Stroke::new(1.0, Color32::from_white_alpha(60)));
    x += 15.0;
    for (key, text) in parts {
        let cap = Rect::from_min_size(pos2(x, cy - 10.0), vec2(keycap_w(&key), 20.0));
        painter.rect_filled(cap, 5.0, Color32::from_white_alpha(28));
        painter.rect_stroke(cap, 5.0, Stroke::new(1.0, Color32::from_white_alpha(60)), egui::StrokeKind::Inside);
        painter.galley(cap.center() - key.size() / 2.0, key.clone(), white);
        x = cap.max.x + 6.0;
        painter.galley(pos2(x, cy - text.size().y / 2.0), text.clone(), white);
        x += text.size().x + 14.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotations::text::Fonts;
    use crate::settings::Settings;
    use winit::window::WindowId;

    fn overlay() -> OverlayWindow {
        let shot = Arc::new(RgbaImage::from_pixel(8, 8, image::Rgba([10, 20, 30, 255])));
        OverlayWindow::new(1, shot, OverlayModel::new((8, 8), Vec::new()), "Drag to select an area")
    }

    /// Alt+F4 (or Alt+Space › Close) on an overlay cancels the capture like Esc. The App then
    /// closes every monitor's overlay and stops being busy; the host must not close just this one.
    #[test]
    fn closing_an_overlay_cancels_the_capture() {
        let mut w = overlay();
        let (mut settings, mut events) = (Settings::default(), Vec::new());
        let mut app = AppCtx { window: WindowId::dummy(), settings: &mut settings, events: &mut events, fonts: Fonts::shared() };
        assert!(!w.close_requested(&mut app), "the App closes the overlays, not the host");
        assert!(!w.close_requested(&mut app));
        assert!(
            matches!(events.as_slice(), [AppEvent::OverlayDone { monitor: 1, outcome: OverlayOutcome::Cancelled }]),
            "one cancel: {events:?}"
        );
    }

    /// Final review I3: after a new graphics device the window has a new egui context and an
    /// empty renderer, so the frozen capture must be uploaded again, to the new context.
    #[test]
    fn after_a_gpu_reset_the_capture_is_uploaded_to_the_new_context() {
        let mut w = overlay();
        // The capture textures one frame uploads (the font atlas aside).
        let frame = |w: &mut OverlayWindow, ctx: &egui::Context| -> usize {
            let (mut settings, mut events) = (Settings::default(), Vec::new());
            let mut app = AppCtx { window: WindowId::dummy(), settings: &mut settings, events: &mut events, fonts: Fonts::shared() };
            let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(8.0, 8.0))), ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| w.ui(ui, &mut app));
            let uploads = output.textures_delta.set.iter().filter(|(id, _)| **id != egui::TextureId::default()).count();
            output.textures_delta.clear(); // no renderer here to apply them
            uploads
        };
        let old = egui::Context::default();
        assert_eq!(frame(&mut w, &old), 1);
        assert_eq!(frame(&mut w, &old), 0, "uploaded once");
        w.gpu_reset();
        let new = egui::Context::default();
        assert_eq!(frame(&mut w, &new), 1, "uploaded again, to the new context");
    }
}
