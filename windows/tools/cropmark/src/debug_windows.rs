//! The harness's own event loop for flags that open windows. It prints
//! `WINDOW x,y,w,h "<title>" SHOWN_MS n HWND h` for each window once it's visible (outer rect
//! in physical pixels), and `MOUSE x,y`, so `--debug-grab --hwnd h` can check just that window.

use crate::app::events::AppEvent;
use crate::app::host::{AppCtx, Cropmark, Host, UiWindow, WindowKind, WindowSpec};
use crate::settings::Settings;
use std::collections::HashSet;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use drawer_shell::Proxy;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

type Setup = Box<dyn FnOnce(&mut Harness, &ActiveEventLoop)>;
type Tick = Box<dyn FnMut(&mut Harness, &ActiveEventLoop) -> bool>;

pub struct Harness {
    pub host: Host,
    pub settings: Settings,
    pub events: Vec<AppEvent>,
    pub proxy: Proxy<AppEvent>,
    pub toasts: crate::ui::toast::Toasts,
    pub pins: Vec<crate::ui::pin::Pin>,
    setup: Option<Setup>,
    tick: Option<Tick>,
    printed: HashSet<WindowId>,
    quit_at: Option<Instant>,
    /// `--lose-gpu-after`: when to destroy the graphics device.
    lose_gpu_at: Option<Instant>,
    /// The device generation last printed.
    gpu_generation: Option<u64>,
}

/// Seconds after start to destroy the graphics device (`--lose-gpu-after S`, a shared option).
static LOSE_GPU_AFTER: std::sync::OnceLock<f32> = std::sync::OnceLock::new();

/// `--lose-gpu-after S`: destroy the graphics device S seconds after start, as a driver update
/// or GPU reset would, to check that the windows come back on a new one. Prints
/// `GPU_DESTROYED`, then `GPU generation N` when a new device is in use.
pub fn set_lose_gpu_after(seconds: f32) {
    let _ = LOSE_GPU_AFTER.set(seconds);
}

impl Harness {
    /// Opens a window, printing an error if it can't.
    pub fn open(&mut self, el: &ActiveEventLoop, spec: WindowSpec, content: Box<dyn UiWindow<Cropmark>>) -> Option<WindowId> {
        match self.host.open(el, spec, content, &mut self.settings, &mut self.events) {
            Ok(id) => Some(id),
            Err(e) => {
                eprintln!("{e}");
                el.exit();
                None
            }
        }
    }

    fn after(&mut self, el: &ActiveEventLoop) {
        for event in std::mem::take(&mut self.events) {
            match event {
                AppEvent::CloseWindow(id) => {
                    self.host.close(id);
                    if self.host.ids().is_empty() {
                        el.exit();
                    }
                }
                AppEvent::Repaint(id) => self.host.request_repaint(id),
                AppEvent::Layered { id, input: crate::ui::layered::LayeredInput::Timer } if self.toasts.owns(id) => {
                    self.toasts.on_timer(Instant::now());
                }
                AppEvent::Layered { id, input } => {
                    use crate::ui::pin::PinAction;
                    if let Some(pin) = self.pins.iter_mut().find(|p| p.id == id) {
                        match pin.input(input) {
                            PinAction::Close => {
                                println!("PIN {id} closed");
                                self.pins.retain(|p| p.id != id);
                            }
                            // The harness neither touches the clipboard nor opens menus.
                            PinAction::Copy => println!("PIN {id} copy"),
                            PinAction::ShowMenu(x, y) => println!("PIN {id} menu at {x},{y}"),
                            PinAction::None => {}
                        }
                    }
                }
                AppEvent::OverlayDone { outcome, .. } => {
                    println!("OUTCOME {outcome:?}");
                    el.exit();
                }
                AppEvent::GpuLost(generation) => {
                    println!("GPU_LOST generation {generation}");
                    self.host.gpu_lost(generation);
                }
                AppEvent::EditorMinWidth { window, width } => {
                    println!("MIN_WIDTH {width}");
                    if let Some(w) = self.host.winit(window) {
                        crate::editor::window::apply_min_width(w, width);
                    }
                }
                _ => {}
            }
        }
        if self.lose_gpu_at.is_some_and(|t| Instant::now() >= t) {
            self.lose_gpu_at = None;
            println!("GPU_DESTROYED generation {:?}", self.host.gpu_generation());
            self.host.debug_destroy_gpu();
        }
        if self.host.gpu_generation() != self.gpu_generation {
            self.gpu_generation = self.host.gpu_generation();
            if let Some(g) = self.gpu_generation {
                println!("GPU generation {g}");
            }
        }
        self.host.repaint_due();
        for id in self.host.ids() {
            if self.printed.contains(&id) {
                continue;
            }
            if let (Some(after), Some(r), Some(w)) = (self.host.shown_after(id), self.host.outer_rect(id), self.host.winit(id)) {
                let hwnd = self.host.hwnd(id).map_or(0, |h| h.0 as isize);
                println!("WINDOW {},{},{},{} \"{}\" SHOWN_MS {} HWND {hwnd}", r.x, r.y, r.w, r.h, w.title(), after.as_millis());
                let (mx, my) = crate::capture::screen::cursor_position();
                println!("MOUSE {mx},{my}");
                self.printed.insert(id);
            }
        }
        if let Some(mut tick) = self.tick.take() {
            if tick(self, el) {
                el.exit(); // and drop the tick, so it never runs again
            } else {
                self.tick = Some(tick);
            }
        }
        if self.quit_at.is_some_and(|t| Instant::now() >= t) {
            el.exit();
        }
        let mut wake = [self.host.next_repaint(), self.quit_at, self.lose_gpu_at].into_iter().flatten().min();
        if self.tick.is_some() {
            let soon = Instant::now() + Duration::from_millis(50);
            wake = Some(wake.map_or(soon, |w| w.min(soon)));
        }
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl ApplicationHandler<AppEvent> for Harness {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if let Some(setup) = self.setup.take() {
            setup(self, el);
        }
        self.after(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.host.window_event(id, event, &mut self.settings, &mut self.events);
        self.after(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: AppEvent) {
        self.events.push(event);
        self.after(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.after(el);
    }
}

/// Runs a winit loop that calls `setup` once, then `tick` every 50 ms (return true to quit).
pub fn run(
    quit_after: Option<f32>,
    setup: impl FnOnce(&mut Harness, &ActiveEventLoop) + 'static,
    tick: Option<Tick>,
) -> Result<(), String> {
    let event_loop = EventLoop::<AppEvent>::with_user_event().build().map_err(|e| e.to_string())?;
    let proxy = Proxy::new(event_loop.create_proxy());
    let mut harness = Harness {
        host: crate::app::host::new_host(proxy.clone(), Default::default()),
        settings: Settings::load(&Settings::path(true)),
        events: Vec::new(),
        proxy,
        toasts: Default::default(),
        pins: Vec::new(),
        setup: Some(Box::new(setup)),
        tick,
        printed: HashSet::new(),
        quit_at: quit_after.map(|s| Instant::now() + Duration::from_secs_f32(s)),
        lose_gpu_at: LOSE_GPU_AFTER.get().map(|&s| Instant::now() + Duration::from_secs_f32(s)),
        gpu_generation: None,
    };
    event_loop.run_app(&mut harness).map_err(|e| e.to_string())
}

/// A sample window: fonts, Chinese, the 12 tool icons, a text field and the magenta button.
struct Hello {
    text: String,
}

impl UiWindow<Cropmark> for Hello {
    fn ui(&mut self, ui: &mut egui::Ui, _app: &mut AppCtx) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Cropmark for Windows");
            ui.label("Segoe UI Variable · 你好世界 · 1234567890");
            ui.text_edit_singleline(&mut self.text);
            ui.horizontal(|ui| {
                for tool in crate::annotations::model::Tool::ALL {
                    ui.label(crate::ui::theme::icon(tool.icon(), 20.0)).on_hover_text(tool.title());
                }
            });
            ui.horizontal(|ui| {
                let _ = ui.button("Save");
                let copy = egui::Button::new(egui::RichText::new("Copy").color(egui::Color32::WHITE)).fill(crate::ui::brand::accent());
                let _ = ui.add(copy);
            });
        });
    }
}

/// A borderless window that is solid magenta, for checking capture exclusion.
pub struct Magenta;

impl UiWindow<Cropmark> for Magenta {
    fn ui(&mut self, _ui: &mut egui::Ui, _app: &mut AppCtx) {}
    fn clear_color(&self) -> [f32; 4] {
        [0xE0 as f32 / 255.0, 0x21 as f32 / 255.0, 0x8A as f32 / 255.0, 1.0]
    }
}

/// `--debug-hello`: a normal window and a borderless magenta overlay-style window.
pub fn hello(quit_after: Option<f32>) -> Result<(), String> {
    run(
        quit_after,
        |h, el| {
            let normal = WindowSpec {
                title: "Cropmark hello".into(),
                rect: crate::PixelRect { x: 200, y: 200, w: 640, h: 400 },
                kind: WindowKind::Normal { min_size: (320, 200), resizable: true },
                focus: false,
            };
            h.open(el, normal, Box::new(Hello { text: "Type here · 在这里输入".into() }));
            let overlay = WindowSpec {
                title: "Cropmark magenta".into(),
                rect: crate::PixelRect { x: 900, y: 200, w: 400, h: 300 },
                kind: WindowKind::Overlay,
                focus: false,
            };
            h.open(el, overlay, Box::new(Magenta));
        },
        None,
    )
}

/// The share of pixels in `image` that are exactly #E0218A.
pub fn magenta_share(image: &image::RgbaImage) -> f32 {
    let n = image.pixels().filter(|p| p.0[0] == 0xE0 && p.0[1] == 0x21 && p.0[2] == 0x8A).count();
    n as f32 / (image.width() * image.height()).max(1) as f32
}

/// `--debug-toast`: a sample toast with a detail line, as in the Mac harness.
pub fn toast(quit_after: Option<f32>) -> Result<(), String> {
    use crate::ui::toast::{ToastContent, glyphs};
    run(
        quit_after.or(Some(3.0)),
        |h, _el| {
            let monitors = crate::capture::screen::monitors();
            let m = &monitors[crate::capture::screen::monitor_under_cursor(&monitors)];
            let content = ToastContent::new("Copied text (3 lines)", glyphs::TEXT)
                .detail("Important line of text to highlight and two more · 你好");
            let proxy = h.proxy.clone();
            h.toasts.show(content, m, &proxy);
            if let (Some(r), Some(hwnd)) = (h.toasts.rect(), h.toasts.hwnd()) {
                println!("WINDOW {},{},{},{} \"toast\" HWND {}", r.x, r.y, r.w, r.h, hwnd.0 as isize);
            }
        },
        None,
    )
}

/// `--debug-pin img.png`: a pin of the image on the monitor under the pointer. It never takes
/// focus and never touches the clipboard. Prints its `WINDOW … HWND n` line for
/// `--debug-grab --hwnd`, and `PIN id closed` if it is closed.
pub fn pin(image: image::RgbaImage, quit_after: Option<f32>) -> Result<(), String> {
    run(
        quit_after.or(Some(5.0)),
        move |h, _el| {
            let monitors = crate::capture::screen::monitors();
            let m = &monitors[crate::capture::screen::monitor_under_cursor(&monitors)];
            let shot = crate::Screenshot { image, scale: m.scale };
            let pin = crate::ui::pin::Pin::new(1, shot, m, h.proxy.clone());
            pin.show(false);
            let r = pin.rect();
            println!("WINDOW {},{},{},{} \"pin\" HWND {}", r.x, r.y, r.w, r.h, pin.hwnd().0 as isize);
            h.pins.push(pin);
        },
        None,
    )
}

/// `--debug-overlay img.png`: the selection overlay over a given image, on the monitor
/// under the pointer. Prints `OUTCOME …` when a selection is made or cancelled.
pub fn overlay(image: image::RgbaImage, quit_after: Option<f32>, focus: bool) -> Result<(), String> {
    run(
        quit_after,
        move |h, el| {
            let monitors = crate::capture::screen::monitors();
            let m = monitors[crate::capture::screen::monitor_under_cursor(&monitors)].clone();
            let model = crate::overlay::model::OverlayModel::new(image.dimensions(), vec![]);
            let content = crate::overlay::window::OverlayWindow::new(0, std::sync::Arc::new(image), model, "Drag to select an area");
            let spec = WindowSpec { title: "Cropmark selection".into(), rect: m.rect, kind: WindowKind::Overlay, focus };
            h.open(el, spec, Box::new(content));
        },
        None,
    )
}

fn magenta_pixmap(w: u32, h: u32) -> tiny_skia::Pixmap {
    let mut pm = tiny_skia::Pixmap::new(w, h).expect("size");
    pm.fill(tiny_skia::Color::from_rgba8(0xE0, 0x21, 0x8A, 255));
    pm
}

fn report_exclusion(what: &str, rect: crate::PixelRect) {
    match crate::capture::screen::capture_rect(rect) {
        Ok(image) => {
            let share = magenta_share(&image);
            let verdict = if share < 0.01 { "EXCLUDED OK" } else { "EXCLUDED FAIL" };
            println!("{verdict} {what} (magenta {:.1}%)", share * 100.0);
        }
        Err(e) => println!("EXCLUDED FAIL {what} ({e})"),
    }
}

/// `--debug-exclusion`: shows a magenta egui window and a magenta layered window, grabs
/// their areas, and prints `EXCLUDED OK` for each one the grab doesn't contain.
pub fn exclusion() -> Result<(), String> {
    let mut checked_at: Option<Instant> = None;
    let mut layered: Option<crate::ui::layered::LayeredWindow> = None;
    run(
        Some(10.0),
        |h, el| {
            let spec = WindowSpec {
                title: "Cropmark exclusion check".into(),
                rect: crate::PixelRect { x: 300, y: 300, w: 400, h: 300 },
                kind: WindowKind::Overlay,
                focus: false,
            };
            h.open(el, spec, Box::new(Magenta));
        },
        Some(Box::new(move |h, _el| {
            let Some(id) = h.host.ids().first().copied() else { return false };
            if h.host.shown_after(id).is_none() {
                return false;
            }
            let layered_rect = crate::PixelRect { x: 750, y: 300, w: 300, h: 200 };
            let window = layered.get_or_insert_with(|| {
                let w = crate::ui::layered::LayeredWindow::new(7, layered_rect, true, h.proxy.clone());
                w.update(&magenta_pixmap(300, 200), (layered_rect.x, layered_rect.y), 255);
                w.show(false);
                w
            });
            let at = *checked_at.get_or_insert_with(Instant::now);
            if at.elapsed() < Duration::from_millis(400) {
                return false;
            }
            report_exclusion("egui window", h.host.outer_rect(id).expect("open window"));
            report_exclusion("layered window", window.rect());
            true
        })),
    )
}
