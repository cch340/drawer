//! The bar under the area: first what to record and the Record button, then the time with
//! Pause and Stop. It's never in the recording.

use crate::events::RecEvent;
use crate::host::{RecCtx, Screenmark, Stage, UiWindow};
use drawer_shell::PixelRect;
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{accent, icon};
use drawer_shell::widgets::{accent_button, button, icon_button};
use egui::{Align, Color32, Key, Layout, RichText, Sense, Stroke, Ui, vec2};
use std::time::Duration;

pub mod glyph {
    pub use drawer_shell::widgets::glyph::{MICROPHONE, POINTER, TIMER};
    pub const SOUND: char = '\u{E767}';
    pub const SOUND_OFF: char = '\u{E74F}';
    pub const CLOSE: char = '\u{E711}';
    pub const PAUSE: char = '\u{E769}';
    pub const PLAY: char = '\u{E768}';
    pub const CLICKS: char = '\u{E7C9}';
    pub const CAMERA: char = '\u{E8B8}';
    pub const ZOOM: char = '\u{E8A3}';
    pub const STOP: char = '\u{E71A}';
    pub const AREA: char = '\u{E7A8}';
}

pub const HEIGHT: f32 = 56.0;

/// The bar's width in points at each stage.
pub fn width(stage: Stage) -> f32 {
    match stage {
        Stage::Ready => 712.0,
        Stage::Counting(_) | Stage::Starting | Stage::Saving => 260.0,
        Stage::Recording => 372.0,
    }
}

/// Where a `w` × `h` bar goes for `area`: under it, or above, or (a full screen) inside it at the
/// bottom, and always within the screen's `work` area.
pub fn place(area: PixelRect, w: i32, h: i32, work: PixelRect, gap: i32) -> (i32, i32) {
    let x = (area.x + (area.w as i32 - w) / 2).min(work.right() - w).max(work.x);
    let (below, above) = (area.bottom() + gap, area.y - gap - h);
    let y = if below + h <= work.bottom() && below >= work.y {
        below
    } else if above >= work.y && above + h <= work.bottom() {
        above
    } else {
        (area.bottom().min(work.bottom()) - gap - h).max(work.y)
    };
    (x, y)
}

/// "0:07", "12:34", "1:02:03".
pub fn clock_text(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[derive(Default)]
pub struct Bar {
    /// Discard was pressed: it asks before throwing the recording away.
    asking: bool,
}

impl Bar {
    fn ready(&mut self, ui: &mut Ui, app: &mut RecCtx) {
        let s = &mut app.shared.settings;
        toggle(ui, if s.computer_sound { glyph::SOUND } else { glyph::SOUND_OFF }, &mut s.computer_sound, "Computer sound");
        toggle(ui, glyph::MICROPHONE, &mut s.microphone, "Microphone");
        toggle(ui, glyph::POINTER, &mut s.cursor, "Mouse pointer");
        toggle(ui, glyph::CLICKS, &mut s.clicks, "Rings around clicks");
        toggle(ui, drawer_shell::widgets::glyph::KEYBOARD, &mut s.keys, "Shortcuts you press (never what you type)");
        toggle(ui, glyph::CAMERA, &mut s.camera, "Camera");
        toggle(ui, glyph::ZOOM, &mut s.polish, "Zoom and polish afterwards (the editor adds the pointer)");
        separator(ui);
        if text_button(ui, &format!("{} fps", s.fps), "Frames per second: 60 is smoother, 30 makes smaller files") {
            s.fps = if s.fps == 60 { 30 } else { 60 };
        }
        let text = if s.countdown == 0 { "Off".to_string() } else { format!("{} s", s.countdown) };
        ui.label(icon(glyph::TIMER, 14.0).color(palette(ui).text_secondary));
        if text_button(ui, &text, "Countdown before recording") {
            let choices = crate::settings::COUNTDOWN_CHOICES;
            let next = choices.iter().position(|c| *c == s.countdown).map_or(0, |i| (i + 1) % choices.len());
            s.countdown = choices[next];
        }
        separator(ui);
        if icon_button(ui, glyph::AREA, "Choose another area", true).clicked() {
            app.events.push(RecEvent::ChangeArea);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, glyph::CLOSE, "Cancel (Esc)", true).clicked() {
                app.events.push(RecEvent::Cancel);
            }
            if accent_button(ui, None, "Record").on_hover_text("Start recording (Enter)").clicked() {
                app.events.push(RecEvent::Record);
            }
        });
        let (enter, esc) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if esc {
            app.events.push(RecEvent::Cancel);
        } else if enter {
            app.events.push(RecEvent::Record);
        }
    }

    fn recording(&mut self, ui: &mut Ui, app: &mut RecCtx) {
        let p = palette(ui);
        if self.asking {
            ui.label(RichText::new("Delete this recording?").size(14.0).color(p.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, None, "Keep").clicked() {
                    self.asking = false;
                }
                if button(ui, None, "Delete").clicked() {
                    app.events.push(RecEvent::Discard);
                }
            });
            return;
        }
        let paused = app.shared.is_paused();
        let seconds = app.shared.seconds();
        let (dot, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
        let red = Color32::from_rgb(0xE8, 0x3B, 0x3B);
        if paused {
            ui.painter().circle_stroke(dot.center(), 5.0, Stroke::new(2.0, p.text_secondary));
        } else {
            ui.painter().circle_filled(dot.center(), 6.0, red);
        }
        ui.label(RichText::new(clock_text(seconds)).monospace().size(16.0).color(p.text));
        if paused {
            ui.label(RichText::new("Paused").size(12.0).color(p.text_secondary));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if icon_button(ui, drawer_shell::widgets::glyph::DELETE, "Delete this recording", true).clicked() {
                self.asking = true;
            }
            let hint = app.shared.stop_keys.as_ref().map_or("Stop and save".to_string(), |k| format!("Stop and save ({k})"));
            if accent_button(ui, Some(glyph::STOP), "Stop").on_hover_text(hint).clicked() {
                app.events.push(RecEvent::Stop);
            }
            let (g, tip) = if paused { (glyph::PLAY, "Resume") } else { (glyph::PAUSE, "Pause") };
            if icon_button(ui, g, tip, true).clicked() {
                app.events.push(RecEvent::TogglePause);
            }
        });
        if !paused {
            // When the time shown next changes.
            ui.ctx().request_repaint_after(Duration::from_secs_f64((1.0 - seconds.fract()).clamp(0.02, 1.0)));
        }
    }
}

impl UiWindow<Screenmark> for Bar {
    fn ui(&mut self, ui: &mut Ui, app: &mut RecCtx) {
        let p = palette(ui);
        let frame = egui::Frame::new().fill(p.popup).stroke(Stroke::new(1.0, p.popup_border)).inner_margin(egui::Margin::symmetric(12, 0));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                match app.shared.stage {
                    Stage::Ready => self.ready(ui, app),
                    Stage::Counting(_) | Stage::Starting => {
                        ui.label(RichText::new("Starting…").size(14.0).color(p.text));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if button(ui, None, "Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                                app.events.push(RecEvent::Cancel);
                            }
                        });
                    }
                    Stage::Recording => self.recording(ui, app),
                    Stage::Saving => {
                        ui.add(egui::Spinner::new().size(18.0).color(accent()));
                        ui.label(RichText::new("Saving…").size(14.0).color(p.text));
                    }
                }
            });
        });
    }

    /// Alt+F4 never loses a recording: it cancels one that hasn't started, and stops one that has.
    fn close_requested(&mut self, app: &mut RecCtx) -> bool {
        app.events.push(match app.shared.stage {
            Stage::Recording => RecEvent::Stop,
            Stage::Saving => RecEvent::Wake,
            _ => RecEvent::Cancel,
        });
        false
    }

    fn clear_color(&self) -> [f32; 4] {
        egui::Rgba::from(palette_for(drawer_shell::theme::dark_mode()).popup).to_array()
    }
}

/// An icon that's lit while its thing is recorded, with a line through it while it isn't.
fn toggle(ui: &mut Ui, g: char, on: &mut bool, name: &str) {
    let p = palette(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(36.0, 32.0), Sense::click());
    if response.clicked() {
        *on = !*on;
    }
    let fill = if *on {
        accent().gamma_multiply(0.18)
    } else if response.hovered() {
        p.control_hover
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 4.0, fill);
    let color = if *on { p.text } else { p.text_secondary };
    let galley = ui.painter().layout_job({
        let mut job = egui::text::LayoutJob::default();
        icon(g, 17.0).color(color).append_to(&mut job, ui.style(), egui::FontSelection::Default, Align::Center);
        job
    });
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    if !*on {
        let c = rect.center();
        ui.painter().line_segment([c + vec2(-9.0, 9.0), c + vec2(9.0, -9.0)], Stroke::new(1.5, color));
    }
    response.on_hover_text(format!("{name}: {}", if *on { "on" } else { "off" }));
}

fn text_button(ui: &mut Ui, text: &str, tooltip: &str) -> bool {
    let p = palette(ui);
    let b = egui::Button::new(RichText::new(text).size(13.0).color(p.text)).frame_when_inactive(false).corner_radius(4).min_size(vec2(0.0, 32.0));
    ui.add(b).on_hover_text(tooltip).clicked()
}

fn separator(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, palette(ui).popup_border);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_goes_under_above_or_inside() {
        let work = PixelRect { x: 0, y: 0, w: 1920, h: 1040 };
        let at = |x, y, w, h| place(PixelRect { x, y, w, h }, 400, 50, work, 10);
        assert_eq!(at(500, 100, 600, 400), (600, 510), "under, centered");
        assert_eq!(at(500, 500, 600, 500), (600, 440), "above when there's no room under");
        assert_eq!(at(0, 0, 1920, 1080), (760, 980), "inside a full screen, clear of the taskbar");
        assert_eq!(at(0, 100, 100, 100), (0, 210), "kept on the screen");
        assert_eq!(at(1850, 100, 70, 100).0, 1520);
        let second = PixelRect { x: -1920, y: -200, w: 1920, h: 1080 };
        assert_eq!(place(second, 400, 50, second, 10), (-1160, 820));
    }

    #[test]
    fn times() {
        assert_eq!([0.0, 7.9, 754.0, 3723.0].map(clock_text), ["0:00", "0:07", "12:34", "1:02:03"]);
    }
}
