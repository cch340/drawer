//! The window that makes a video smaller: how small, about how big that is, and making it.

use crate::bar::clock_text;
use crate::compress::{self, Goal, LIMITS, MB, Plan, Source};
use crate::events::RecEvent;
use crate::export::Progress;
use crate::host::{RecCtx, Screenmark, UiWindow};
use crate::panel::{shrunk_text, size_text};
use drawer_shell::Proxy;
use drawer_shell::style::{palette, palette_for};
use drawer_shell::theme::{accent, semibold};
use drawer_shell::widgets::{accent_button, button, chip, note};
use egui::{Color32, Rect, RichText, Sense, Ui, pos2, vec2};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub const SIZE: (f32, f32) = (460.0, 500.0);

pub struct Compressor {
    source: Source,
    proxy: Proxy<RecEvent>,
    pub(crate) goal: Goal,
    /// The limit chosen last, for when "Size limit" is chosen again.
    limit: u64,
    texture: Option<egui::TextureHandle>,
    making: Option<Arc<Progress>>,
    /// Why the last try failed.
    failed: Option<String>,
    /// The harness: start as soon as it's open.
    pub(crate) start_first: bool,
}

impl Compressor {
    pub fn open(path: PathBuf, proxy: Proxy<RecEvent>) -> Result<Compressor, String> {
        let source = Source::open(&path)?;
        // The biggest file most email takes, or less if it's that small already.
        let limit = LIMITS.into_iter().rev().find(|l| *l <= 25 && l * MB < source.bytes).unwrap_or(LIMITS[0]) * MB;
        Ok(Compressor { source, proxy, goal: Goal::Balanced, limit, texture: None, making: None, failed: None, start_first: false })
    }

    /// It ended without a video. `why` is `None` if it was cancelled.
    pub fn ended(&mut self, why: Option<String>) {
        self.making = None;
        self.failed = why;
    }

    fn choose(&mut self, goal: Goal) {
        self.goal = goal;
        self.failed = None;
    }

    fn start(&mut self, plan: Plan, app: &mut RecCtx) {
        let progress = Arc::new(Progress::default());
        self.making = Some(progress.clone());
        self.failed = None;
        let (source, proxy, window) = (self.source.clone(), self.proxy.clone(), app.window);
        let shown = progress.clone();
        let thread = std::thread::spawn(move || {
            let to = crate::files::beside_path(&source.path, "compressed", "mp4");
            let result = compress::video(&source, plan, &to, &progress).and_then(|()| crate::app::describe(&to, false));
            let result = result.map(|f| crate::events::Finished { was: Some(source.bytes), ..f });
            let _ = proxy.send_event(RecEvent::Compressed { window, result });
        });
        app.shared.compressing.retain(|(_, t)| !t.is_finished());
        app.shared.compressing.push((shown, thread));
    }

    fn preview(&mut self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), Sense::hover());
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 6.0, Color32::from_rgb(18, 18, 20));
        let Some(picture) = &self.source.picture else { return };
        let ctx = ui.ctx().clone();
        let texture = self.texture.get_or_insert_with(|| {
            let size = [picture.width() as usize, picture.height() as usize];
            ctx.load_texture("video", egui::ColorImage::from_rgba_unmultiplied(size, picture.as_raw()), egui::TextureOptions::LINEAR)
        });
        let (w, h) = (picture.width() as f32, picture.height() as f32);
        let shown = Rect::from_center_size(rect.center(), vec2(w, h) * (rect.width() / w).min(rect.height() / h));
        painter.image(texture.id(), shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }

    fn choices(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let limited = matches!(self.goal, Goal::Limit(_));
            for (goal, name, about) in [
                (Goal::Best, "Best quality", "Hard to tell from the original"),
                (Goal::Balanced, "Balanced", "At most 1080p"),
                (Goal::Small, "Smaller file", "At most 720p and 30 frames a second"),
                (Goal::Limit(self.limit), "Size limit", "To fit in a chat or an email"),
            ] {
                let chosen = if matches!(goal, Goal::Limit(_)) { limited } else { self.goal == goal };
                if chip(ui, name, chosen).on_hover_text(about).clicked() {
                    self.choose(goal);
                }
            }
        });
        if let Goal::Limit(now) = self.goal {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for limit in LIMITS {
                    if chip(ui, &format!("{limit} MB"), now == limit * MB).clicked() {
                        self.limit = limit * MB;
                        self.choose(Goal::Limit(limit * MB));
                    }
                }
            });
        }
    }
}

impl UiWindow<Screenmark> for Compressor {
    fn ui(&mut self, ui: &mut Ui, app: &mut RecCtx) {
        let p = palette(ui);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.window).inner_margin(egui::Margin::same(16))).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            self.preview(ui);
            let s = &self.source;
            let name = s.path.file_name().unwrap_or_default().to_string_lossy();
            ui.add(egui::Label::new(RichText::new(name).size(13.0).color(p.text)).truncate()).on_hover_text(s.path.display().to_string());
            let about = format!("{} × {}  ·  {}  ·  {}", s.size.0, s.size.1, clock_text(s.seconds()), size_text(s.bytes));
            ui.label(RichText::new(about).size(12.0).color(p.text_secondary));
            ui.add_space(4.0);
            if let Some(progress) = &self.making {
                ui.label(RichText::new(format!("Compressing… {:.0}%", progress.part() * 100.0)).size(14.0).color(p.text));
                ui.add(egui::ProgressBar::new(progress.part()).fill(accent()).desired_height(6.0));
                if button(ui, None, "Cancel").clicked() {
                    progress.cancelled.store(true, Ordering::Relaxed);
                }
                ui.ctx().request_repaint_after(Duration::from_millis(100));
                return;
            }
            self.choices(ui);
            ui.add_space(4.0);
            let plan = compress::plan(&self.source, self.goal);
            if std::mem::take(&mut self.start_first)
                && let Ok(plan) = plan
            {
                self.start(plan, app);
                return;
            }
            match &plan {
                Ok(plan) => {
                    let bytes = plan.bytes(self.source.seconds());
                    ui.label(semibold(format!("About {}, {}", size_text(bytes), shrunk_text(self.source.bytes, bytes)), 14.0).color(p.text));
                    note(ui, &format!("{} × {}, {} frames a second", plan.size.0, plan.size.1, plan.fps));
                }
                Err(why) => {
                    ui.label(semibold(why.as_str(), 14.0).color(p.text));
                }
            }
            if let Some(why) = &self.failed {
                ui.label(RichText::new(why).size(13.0).color(p.text));
            }
            ui.add_space(4.0);
            ui.add_enabled_ui(plan.is_ok(), |ui| {
                if accent_button(ui, None, "Compress").clicked()
                    && let Ok(plan) = plan
                {
                    self.start(plan, app);
                }
            });
            note(ui, "Saved next to the original, which stays as it is.");
        });
    }

    fn close_requested(&mut self, _app: &mut RecCtx) -> bool {
        if let Some(progress) = &self.making {
            progress.cancelled.store(true, Ordering::Relaxed);
        }
        true
    }

    fn clear_color(&self) -> [f32; 4] {
        egui::Rgba::from(palette_for(drawer_shell::theme::dark_mode()).window).to_array()
    }

    fn gpu_reset(&mut self) {
        self.texture = None;
    }
}
