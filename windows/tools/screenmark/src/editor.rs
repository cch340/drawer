//! The editor: cut the ends off a recording, zoom into it, put it on a background, and save it as
//! a video or a GIF. The recording itself is never changed.

use crate::bar::{clock_text, glyph};
use crate::clock::SECOND;
use crate::compose::{BACKGROUNDS, Look, Scene, Shape};
use crate::events::RecEvent;
use crate::export::{self, GIF_FPS, GIF_SIDES, GifSize, Job, Progress};
use crate::host::{RecCtx, Screenmark, UiWindow};
use crate::motion::{AUTOMATIC, Zoom, automatic};
use crate::panel::size_text;
use crate::player::{PREVIEW, Player};
use crate::track::Track;
use drawer_shell::Proxy;
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{accent_button, button, chip, icon_button, note, switch_row};
use egui::{Align, Color32, CursorIcon, Key, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const SIZE: (f32, f32) = (1120.0, 720.0);
pub const MIN_SIZE: (f32, f32) = (820.0, 560.0);
const SIDE: f32 = 288.0;
/// Never cut to less than this.
const SHORTEST: i64 = SECOND / 5;

/// What the pointer holds on the timeline.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hold {
    Start,
    End,
    Play,
    /// A zoom, and how far into it (in milliseconds) it was taken.
    Zoom(usize, f32),
    ZoomStart(usize),
    ZoomEnd(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Video,
    Gif,
}

type Guess = Arc<Mutex<Option<Result<u64, String>>>>;

pub struct Editor {
    path: PathBuf,
    /// The recording's size, and its length in 100 ns.
    size: (u32, u32),
    length: i64,
    track: Option<Arc<Track>>,
    proxy: Proxy<RecEvent>,
    pub(crate) look: Look,
    start: i64,
    end: i64,
    zoom: Option<usize>,
    hold: Option<Hold>,
    pub(crate) kind: Kind,
    gif: GifSize,
    player: Option<Player>,
    picture: Option<egui::TextureHandle>,
    /// What the player was last given.
    given: Option<(Look, i64, i64)>,
    /// How big the GIF would be, for these choices, and when they last changed.
    guess: Guess,
    guessing: Option<Arc<Progress>>,
    guessed_for: Option<(Look, i64, i64, GifSize)>,
    changed: Instant,
    export: Option<Arc<Progress>>,
    /// The harness: play as soon as it's open.
    pub(crate) play_first: bool,
}

impl Editor {
    pub fn open(path: PathBuf, proxy: Proxy<RecEvent>) -> Result<Editor, String> {
        let frames = crate::reader::Frames::open(&path, (7680, 4320)).map_err(|e| format!("It can't be read as a video ({e})"))?;
        let (size, length) = (frames.size, frames.length);
        if length < SHORTEST {
            return Err("It's too short".into());
        }
        // One that belongs to another video would put the pointer in the wrong places.
        let track = Track::load(&path).filter(|t| (t.width, t.height) == size).map(Arc::new);
        let mut look = Look::default();
        if let Some(t) = &track {
            look.zooms = automatic(&t.clicks, milliseconds(length));
            look.background = Some(0);
        }
        Ok(Editor {
            path,
            size,
            length,
            track,
            proxy,
            look,
            start: 0,
            end: length,
            zoom: None,
            hold: None,
            kind: Kind::Video,
            gif: GifSize { side: GIF_SIDES[2], fps: GIF_FPS[1] },
            player: None,
            picture: None,
            given: None,
            guess: Guess::default(),
            guessing: None,
            guessed_for: None,
            changed: Instant::now(),
            export: None,
            play_first: false,
        })
    }

    fn job(&self) -> Job {
        Job { from: self.path.clone(), start: self.start, end: self.end, look: self.look.clone(), track: self.track.clone() }
    }

    /// The export ended.
    pub fn exported(&mut self) {
        self.export = None;
    }

    fn save(&mut self, app: &mut RecCtx) {
        if self.export.is_some() {
            return;
        }
        if let Some(p) = &self.player {
            p.pause();
        }
        let progress = Arc::new(Progress::default());
        self.export = Some(progress.clone());
        let (job, kind, size, proxy, window) = (self.job(), self.kind, self.gif, self.proxy.clone(), app.window);
        std::thread::spawn(move || {
            let to = crate::files::edited_path(&job.from, if kind == Kind::Gif { "gif" } else { "mp4" });
            let made = match kind {
                Kind::Video => export::video(&job, &to, &progress),
                Kind::Gif => export::gif(&job, size, &to, &progress),
            };
            let result = made.and_then(|()| crate::app::describe(&to, false));
            let _ = proxy.send_event(RecEvent::Exported { window, result });
        });
    }

    /// Works out how big the GIF would be once the choices have been still for a moment.
    fn guess_size(&mut self, ui: &Ui, app: &RecCtx) {
        let now = (self.look.clone(), self.start, self.end, self.gif);
        if self.kind != Kind::Gif || self.export.is_some() || self.guessed_for.as_ref() == Some(&now) {
            return;
        }
        let wait = Duration::from_millis(500);
        if self.hold.is_some() || self.changed.elapsed() < wait {
            ui.ctx().request_repaint_after(wait);
            return;
        }
        if let Some(p) = &self.guessing {
            p.cancelled.store(true, Ordering::Relaxed);
        }
        self.guessed_for = Some(now);
        // A new place for the answer, so an old one that's still coming lands nowhere.
        self.guess = Guess::default();
        let progress = Arc::new(Progress::default());
        self.guessing = Some(progress.clone());
        let (job, size, to, proxy, window) = (self.job(), self.gif, self.guess.clone(), self.proxy.clone(), app.window);
        std::thread::spawn(move || {
            let answer = export::estimate(&job, size, &progress);
            if let Ok(mut slot) = to.lock() {
                *slot = Some(answer);
            }
            let _ = proxy.send_event(RecEvent::Repaint(window));
        });
    }

    fn update_player(&mut self, app: &RecCtx) {
        let player = self.player.get_or_insert_with(|| Player::open(self.path.clone(), self.proxy.clone(), app.window));
        let now = (self.look.clone(), self.start, self.end);
        if self.given.as_ref() != Some(&now) {
            let scene = Scene::new(self.look.clone(), self.track.clone(), self.size, milliseconds(self.length), PREVIEW);
            player.set_look(scene, self.start, self.end);
            self.given = Some(now);
            self.changed = Instant::now();
        }
        if std::mem::take(&mut self.play_first) {
            player.play();
        }
    }

    fn preview(&mut self, ui: &mut Ui, height: f32) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
        ui.painter().rect_filled(rect, 6.0, palette(ui).canvas);
        let Some(player) = &self.player else { return };
        if let Some(p) = player.take_picture() {
            let image = egui::ColorImage::from_rgba_unmultiplied([p.width() as usize, p.height() as usize], p.as_raw());
            match &mut self.picture {
                Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                None => self.picture = Some(ui.ctx().load_texture("preview", image, egui::TextureOptions::LINEAR)),
            }
        }
        if let Some(t) = &self.picture {
            let size = t.size_vec2();
            let inside = rect.shrink(12.0);
            let shown = size * (inside.width() / size.x).min(inside.height() / size.y).min(1.0 / ui.ctx().pixels_per_point().min(1.0));
            ui.painter().image(t.id(), Rect::from_center_size(rect.center(), shown), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        if response.clicked() {
            self.toggle_play();
        }
    }

    fn toggle_play(&self) {
        if let Some(p) = self.player.as_ref().filter(|_| self.export.is_none()) {
            if p.is_playing() { p.pause() } else { p.play() }
        }
    }

    fn controls(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let (playing, at) = self.player.as_ref().map_or((false, 0), |p| (p.is_playing(), p.position()));
        ui.horizontal(|ui| {
            let (g, tip) = if playing { (glyph::PAUSE, "Pause (Space)") } else { (glyph::PLAY, "Play (Space)") };
            if icon_button(ui, g, tip, true).clicked() {
                self.toggle_play();
            }
            ui.label(RichText::new(format!("{} / {}", tenths(at - self.start), tenths(self.end - self.start))).monospace().size(13.0).color(p.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if (self.start, self.end) != (0, self.length) && button(ui, None, "Undo cut").on_hover_text("Bring back the ends").clicked() {
                    (self.start, self.end) = (0, self.length);
                }
                if self.track.is_some() && button(ui, Some(drawer_shell::widgets::glyph::ADD), "Zoom here").clicked() {
                    self.add_zoom(milliseconds(at));
                }
            });
        });
    }

    fn add_zoom(&mut self, at: f32) {
        let length = milliseconds(self.length);
        let zoom = Zoom { from: at.min(length - 1000.0).max(0.0), to: (at + 3000.0).min(length), scale: AUTOMATIC };
        self.look.zooms.push(zoom);
        self.zoom = Some(self.look.zooms.len() - 1);
    }

    fn timeline(&mut self, ui: &mut Ui) {
        let p = palette(ui);
        let zoomable = self.track.is_some();
        let height = if zoomable { 76.0 } else { 44.0 };
        let (whole, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
        let rect = whole.shrink2(vec2(10.0, 0.0));
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 40.0));
        let lane = Rect::from_min_size(pos2(rect.min.x, bar.max.y + 6.0), vec2(rect.width(), 28.0));
        let length = self.length as f32;
        let x_of = |at: i64| rect.left() + at as f32 / length * rect.width();
        let x_of_ms = |ms: f32| x_of((ms * SECOND as f32 / 1000.0) as i64);
        let at_x = |x: f32| (((x - rect.left()) / rect.width()).clamp(0.0, 1.0) as f64 * self.length as f64) as i64;

        // What's under the pointer.
        let find = |at: egui::Pos2| -> Hold {
            if zoomable && at.y > bar.max.y + 2.0 {
                for (i, z) in self.look.zooms.iter().enumerate().rev() {
                    let (l, r) = (x_of_ms(z.from), x_of_ms(z.to));
                    if (l - 4.0..=r + 4.0).contains(&at.x) {
                        let edge = 8.0f32.min((r - l) / 3.0);
                        return if at.x < l + edge {
                            Hold::ZoomStart(i)
                        } else if at.x > r - edge {
                            Hold::ZoomEnd(i)
                        } else {
                            Hold::Zoom(i, milliseconds(at_x(at.x)) - z.from)
                        };
                    }
                }
            }
            if (at.x - x_of(self.start)).abs() < 9.0 {
                Hold::Start
            } else if (at.x - x_of(self.end)).abs() < 9.0 {
                Hold::End
            } else {
                Hold::Play
            }
        };
        let pointer = response.interact_pointer_pos();
        let pressed = response.is_pointer_button_down_on();
        if pressed && self.hold.is_none() {
            // Where it was pressed, not where it has got to since.
            self.hold = ui.input(|i| i.pointer.press_origin()).or(pointer).map(find);
            self.zoom = match self.hold {
                Some(Hold::Zoom(i, _) | Hold::ZoomStart(i) | Hold::ZoomEnd(i)) => Some(i),
                _ => None,
            };
        }
        let shape = self.hold.or(response.hover_pos().map(find));
        match shape {
            Some(Hold::Start | Hold::End | Hold::ZoomStart(_) | Hold::ZoomEnd(_)) => ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal),
            Some(Hold::Zoom(..)) => ui.ctx().set_cursor_icon(CursorIcon::Grab),
            _ => {}
        }
        if let (Some(hold), Some(at), true) = (self.hold, pointer, pressed) {
            let t = at_x(at.x);
            let ms = milliseconds(t);
            let mut show = None;
            match hold {
                Hold::Start => {
                    self.start = t.clamp(0, self.end - SHORTEST);
                    show = Some(self.start);
                }
                Hold::End => {
                    self.end = t.clamp(self.start + SHORTEST, self.length);
                    show = Some(self.end);
                }
                Hold::Play => show = Some(t),
                Hold::Zoom(i, into) => {
                    if let Some(z) = self.look.zooms.get_mut(i) {
                        let long = z.to - z.from;
                        z.from = (ms - into).clamp(0.0, (milliseconds(self.length) - long).max(0.0));
                        z.to = z.from + long;
                    }
                }
                Hold::ZoomStart(i) => {
                    if let Some(z) = self.look.zooms.get_mut(i) {
                        z.from = ms.clamp(0.0, z.to - 500.0);
                    }
                }
                Hold::ZoomEnd(i) => {
                    if let Some(z) = self.look.zooms.get_mut(i) {
                        z.to = ms.clamp(z.from + 500.0, milliseconds(self.length));
                    }
                }
            }
            if let (Some(to), Some(player)) = (show, &self.player)
                && player.position() != to
            {
                player.seek(to);
            }
        }
        if !pressed {
            self.hold = None;
        }

        let painter = ui.painter();
        painter.rect(bar, 6.0, p.control, Stroke::new(1.0, p.control_border), StrokeKind::Inside);
        let kept = Rect::from_x_y_ranges(x_of(self.start)..=x_of(self.end), bar.y_range());
        painter.rect_filled(kept, 6.0, accent().gamma_multiply(0.16));
        if let Some(track) = &self.track {
            for c in &track.clicks {
                painter.circle_filled(pos2(x_of_ms(c.0), bar.center().y), 3.0, p.text_secondary);
            }
        }
        painter.rect_stroke(kept, 6.0, Stroke::new(2.0, accent()), StrokeKind::Inside);
        for x in [kept.left(), kept.right()] {
            let handle = Rect::from_center_size(pos2(x, bar.center().y), vec2(10.0, 40.0));
            painter.rect_filled(handle, 4.0, accent());
            painter.line_segment([handle.center() - vec2(0.0, 7.0), handle.center() + vec2(0.0, 7.0)], Stroke::new(2.0, Color32::WHITE));
        }
        if zoomable {
            painter.rect_filled(lane, 6.0, p.hover);
            for (i, z) in self.look.zooms.iter().enumerate() {
                let block = Rect::from_x_y_ranges(x_of_ms(z.from)..=x_of_ms(z.to), lane.y_range()).shrink2(vec2(1.0, 2.0));
                let chosen = self.zoom == Some(i);
                painter.rect_filled(block, 5.0, accent().gamma_multiply(if chosen { 1.0 } else { 0.55 }));
                if block.width() > 44.0 {
                    painter.text(block.center(), egui::Align2::CENTER_CENTER, format!("{:.1}×", z.scale), egui::FontId::proportional(12.0), Color32::WHITE);
                }
            }
            if self.look.zooms.is_empty() {
                painter.text(lane.center(), egui::Align2::CENTER_CENTER, "No zooms: “Zoom here” adds one", egui::FontId::proportional(12.0), p.text_secondary);
            }
        }
        if let Some(player) = &self.player {
            let x = x_of(player.position().clamp(0, self.length));
            painter.line_segment([pos2(x, rect.top() - 2.0), pos2(x, whole.bottom())], Stroke::new(2.0, p.text));
        }
    }

    fn side(&mut self, ui: &mut Ui, app: &mut RecCtx) {
        let p = palette(ui);
        ui.spacing_mut().item_spacing.y = 8.0;
        let heading = |ui: &mut Ui, text: &str| {
            ui.add_space(6.0);
            ui.label(semibold(text, 14.0).color(p.text));
        };
        let export_height = if self.kind == Kind::Gif { 250.0 } else { 128.0 };
        let above = (ui.available_height() - export_height).max(120.0);
        egui::ScrollArea::vertical().max_height(above).auto_shrink([false, false]).show(ui, |ui| {
            heading(ui, "Shape");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for shape in Shape::ALL {
                    if chip(ui, shape.title(), self.look.shape == shape).clicked() {
                        self.look.shape = shape;
                    }
                }
            });
            heading(ui, "Background");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                if chip(ui, "None", self.look.background.is_none()).clicked() {
                    self.look.background = None;
                }
                for (i, (name, from, to)) in BACKGROUNDS.iter().enumerate() {
                    if swatch(ui, *from, *to, self.look.background == Some(i)).on_hover_text(*name).clicked() {
                        self.look.background = Some(i);
                    }
                }
            });
            if self.look.background.is_some() {
                slider(ui, "Space around", &mut self.look.padding, 0.0..=0.2, |v| format!("{:.0}%", v * 100.0));
            }
            let Some(track) = self.track.clone() else {
                ui.add_space(6.0);
                note(ui, "To zoom and to change the pointer afterwards, turn on “Zoom and polish afterwards” in the bar before recording.");
                return;
            };
            heading(ui, "Zoom");
            if let Some(zoom) = self.zoom.and_then(|i| self.look.zooms.get_mut(i)) {
                slider(ui, "Amount", &mut zoom.scale, 1.2..=4.0, |v| format!("{v:.1}×"));
                if button(ui, Some(drawer_shell::widgets::glyph::DELETE), "Remove this zoom").clicked()
                    && let Some(i) = self.zoom.take()
                {
                    self.look.zooms.remove(i);
                }
            } else {
                note(ui, "Click a zoom under the timeline to change it. Drag it to move it, or its ends to make it longer.");
                ui.horizontal(|ui| {
                    if !track.clicks.is_empty() && button(ui, None, "Around clicks").on_hover_text("Zoom in wherever something was clicked").clicked() {
                        self.look.zooms = automatic(&track.clicks, milliseconds(self.length));
                    }
                    if !self.look.zooms.is_empty() && button(ui, None, "Remove all").clicked() {
                        self.look.zooms.clear();
                    }
                });
            }
            heading(ui, "Pointer");
            slider(ui, "Size", &mut self.look.pointer, 0.5..=4.0, |v| format!("{v:.1}×"));
            switch_row(ui, "Steady movement", &mut self.look.smooth, accent());
            switch_row(ui, "Rings around clicks", &mut self.look.clicks, accent());
            if !track.keys.is_empty() {
                switch_row(ui, "Shortcuts pressed", &mut self.look.keys, accent());
            }
        });
        ui.separator();
        if let Some(progress) = &self.export {
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Saving… {:.0}%", progress.part() * 100.0)).size(14.0).color(p.text));
            ui.add(egui::ProgressBar::new(progress.part()).fill(accent()).desired_height(6.0));
            if button(ui, None, "Cancel").clicked() {
                progress.cancelled.store(true, Ordering::Relaxed);
            }
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            return;
        }
        heading(ui, "Save as");
        ui.horizontal(|ui| {
            for (kind, name) in [(Kind::Video, "Video"), (Kind::Gif, "GIF")] {
                if chip(ui, name, self.kind == kind).clicked() {
                    self.kind = kind;
                    self.changed = Instant::now();
                }
            }
        });
        if self.kind == Kind::Gif {
            self.gif_choices(ui, app);
        }
        if accent_button(ui, None, if self.kind == Kind::Gif { "Save GIF" } else { "Save Video" }).on_hover_text("Saved next to the recording, which stays as it is").clicked() {
            self.save(app);
        }
    }

    fn gif_choices(&mut self, ui: &mut Ui, app: &RecCtx) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for side in GIF_SIDES {
                if chip(ui, &side.to_string(), self.gif.side == side).on_hover_text(format!("At most {side} pixels wide or high")).clicked() {
                    self.gif.side = side;
                    self.changed = Instant::now();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for fps in GIF_FPS {
                if chip(ui, &format!("{fps} fps"), self.gif.fps == fps).clicked() {
                    self.gif.fps = fps;
                    self.changed = Instant::now();
                }
            }
        });
        self.guess_size(ui, app);
        let text = match self.guess.lock().ok().as_deref() {
            Some(Some(Ok(bytes))) => format!("About {}", size_text(*bytes)),
            Some(Some(Err(_))) => "The size can't be worked out".to_string(),
            _ => "Working out the size…".to_string(),
        };
        note(ui, &text);
    }
}

fn milliseconds(at: i64) -> f32 {
    (at as f64 * 1000.0 / SECOND as f64) as f32
}

fn tenths(at: i64) -> String {
    let s = at.max(0) as f64 / SECOND as f64;
    format!("{}.{}", clock_text(s), (s.fract() * 10.0) as u32)
}

fn slider(ui: &mut Ui, title: &str, value: &mut f32, range: std::ops::RangeInclusive<f32>, text: impl Fn(f32) -> String) {
    let p = palette(ui);
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 18.0;
        ui.label(RichText::new(title).size(13.0).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new(text(*value)).size(12.0).color(p.text_secondary)));
    });
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = ui.available_width() - 8.0;
        ui.spacing_mut().interact_size.y = 18.0;
        ui.visuals_mut().selection.bg_fill = accent();
        ui.visuals_mut().widgets.inactive.bg_fill = p.control_border;
        ui.add(egui::Slider::new(value, range).show_value(false).trailing_fill(true).handle_shape(egui::style::HandleShape::Circle));
    });
}

/// A background's two colors.
fn swatch(ui: &mut Ui, from: [u8; 3], to: [u8; 3], chosen: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
    let color = |c: [u8; 3]| Color32::from_rgb(c[0], c[1], c[2]);
    let middle = color(std::array::from_fn(|i| ((from[i] as u16 + to[i] as u16) / 2) as u8));
    let r = rect.shrink(3.0);
    ui.painter().rect_filled(r, 6.0, middle);
    let mut mesh = egui::Mesh::default();
    let inner = r.shrink(2.0);
    for (at, c) in [(inner.left_top(), color(from)), (inner.right_top(), middle), (inner.right_bottom(), color(to)), (inner.left_bottom(), middle)] {
        mesh.colored_vertex(at, c);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(mesh);
    let edge = if chosen { Stroke::new(2.0, accent()) } else { Stroke::new(1.0, palette(ui).control_border) };
    ui.painter().rect_stroke(rect.shrink(1.0), 8.0, edge, StrokeKind::Inside);
    response
}

impl UiWindow<Screenmark> for Editor {
    fn ui(&mut self, ui: &mut Ui, app: &mut RecCtx) {
        self.update_player(app);
        let p = palette(ui);
        let busy = self.export.is_some();
        egui::Panel::right("editor side")
            .exact_size(SIDE)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin { left: 8, right: 16, top: 8, bottom: 14 }))
            .show(ui, |ui| self.side(ui, app));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin { left: 16, right: 8, top: 14, bottom: 14 })).show(ui, |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                let below = if self.track.is_some() { 126.0 } else { 94.0 };
                self.preview(ui, (ui.available_height() - below).max(100.0));
                self.controls(ui);
                self.timeline(ui);
            });
        });
        if busy {
            return;
        }
        let (space, delete) = ui.input(|i| (i.key_pressed(Key::Space), i.key_pressed(Key::Delete)));
        if space {
            self.toggle_play();
        }
        if delete && let Some(i) = self.zoom.take() {
            self.look.zooms.remove(i);
        }
    }

    fn close_requested(&mut self, _app: &mut RecCtx) -> bool {
        for progress in self.export.iter().chain(&self.guessing) {
            progress.cancelled.store(true, Ordering::Relaxed);
        }
        true
    }

    fn clear_color(&self) -> [f32; 4] {
        egui::Rgba::from(palette_for(drawer_shell::theme::dark_mode()).window).to_array()
    }

    fn gpu_reset(&mut self) {
        self.picture = None;
        // The player sends its picture again when it's given the look again.
        self.given = None;
    }
}
