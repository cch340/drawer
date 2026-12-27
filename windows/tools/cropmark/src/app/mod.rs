//! The app shell: commands, triggers, and the event handling that ties them together. Every
//! trigger (shortcut, tray menu, link) becomes an `AppEvent::Run`, then a capture.
//!
//! Cropmark runs inside Drawer: Drawer owns the event loop, the tray icon (Cropmark adds its
//! items, `append_menu`), the Settings window and single-instance handling, and passes
//! Cropmark its events. The debug harness runs `App` on an event loop of its own.

pub mod commands;
pub mod events;
pub mod host;
pub mod hotkeys;
pub mod instance;
pub mod links;
pub mod registry;
pub use drawer_win::scheduler;
pub mod tray;

use crate::Screenshot;
use crate::capture::controller::{Busy, LastArea, OverlayWatch, delivery_for, last_area_target, overlay_watch};
use crate::capture::screen::{self, MonitorInfo};
use crate::editor::window::EditorWindow;
use crate::overlay::model::OverlayModel;
use crate::overlay::window::{OverlayOutcome, OverlayWindow};
use host::{WindowKind, WindowSpec};
use image::RgbaImage;
use std::sync::Arc;
use crate::settings::Settings;
use crate::ui::pin::{Pin, PinAction};
use crate::ui::toast::{ToastContent, Toasts, glyphs};
use commands::Command;
use drawer_shell::Proxy;
use drawer_shell::tool::ToolRequest;
use events::AppEvent;
use host::{GpuPool, Host};
use hotkeys::HotKeys;
use instance::MessageWindow;
use links::{LinkAction, parse_link};
use scheduler::Scheduler;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tray::TrayAction;
use tray_icon::menu::{MenuId, Submenu};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::WindowId;

/// Delay for commands started from the tray menu, so the closing menu isn't captured.
const MENU_DELAY: Duration = Duration::from_millis(200);

pub struct App {
    host: Host,
    settings: Settings,
    settings_path: PathBuf,
    /// The settings as last written, so changes made in windows get saved.
    saved_settings: Settings,
    events: Vec<AppEvent>,
    proxy: Proxy<AppEvent>,
    /// Kept alive: it receives shortcuts, and links and launches from an older standalone
    /// Cropmark.exe.
    _message_window: MessageWindow,
    hotkeys: HotKeys,
    unavailable: Vec<Command>,
    /// What Cropmark's tray menu items do (`append_menu`).
    menu_actions: HashMap<MenuId, TrayAction>,
    /// For Drawer (`take_requests`).
    requests: Vec<ToolRequest>,
    /// Rows split from a table, for Drawer to hand to Clipmark (`take_row_batches`).
    row_batches: Vec<crate::split::RowBatch>,
    /// Collections being read again (`reread_rows`), and those finished, for Drawer to hand
    /// back (`take_rereads`).
    rereading: Vec<i64>,
    rereads: Vec<crate::reread::Reread>,
    /// Clipmark images edited in an editor, for Drawer to hand back (`take_clip_edits`).
    clip_edits: Vec<(i64, RgbaImage)>,
    /// Off in Drawer's Settings: no shortcuts, and links and menu items do nothing.
    enabled: bool,
    /// Settings is recording a shortcut: the global shortcuts are paused.
    shortcuts_paused: bool,
    toasts: Toasts,
    scheduler: Scheduler<AppEvent>,
    busy: Busy,
    last_area: Option<LastArea>,
    started: bool,
    overlay: Option<OverlaySession>,
    ocr_running: bool,
    pins: Vec<Pin>,
    next_pin: u32,
    /// Set when the debug harness runs the real flow (`--debug-capture`).
    debug: Option<DebugRun>,
    scrolling: Option<ScrollingRun>,
}

/// Layered-window id of the scrolling capture's border (pins count up from 1, toasts own 1_000_000).
const SCROLL_BORDER_ID: u32 = 900_000;

/// A scrolling capture in progress: the worker, the border around the area, and the panel.
struct ScrollingRun {
    session: crate::scrolling::session::ScrollSession,
    border: crate::ui::layered::LayeredWindow,
    panel: Option<WindowId>,
    scale: f32,
    status: crate::scrolling::panel::ScrollStatus,
}

/// The overlays of one capture: one window per monitor, over that monitor's frozen image.
struct OverlaySession {
    command: Command,
    shots: Vec<(MonitorInfo, Arc<RgbaImage>)>,
    windows: Vec<WindowId>,
    started: Instant,
    reported: bool,
}

struct DebugRun {
    command: Command,
    quit_at: Option<Instant>,
    focus: bool,
}

impl App {
    /// Cropmark with its real settings file. Its windows draw with `pool`'s device.
    pub fn new(proxy: Proxy<AppEvent>, pool: GpuPool) -> App {
        App::with_settings(proxy, pool, Settings::path(false))
    }

    /// Cropmark with the settings in `settings_path` (the harness uses `settings-debug.json`).
    pub fn with_settings(proxy: Proxy<AppEvent>, pool: GpuPool, settings_path: PathBuf) -> App {
        let settings = Settings::load(&settings_path);
        let message_window = instance::create_message_window(proxy.clone());
        let hotkeys = HotKeys::new(message_window.hwnd());
        App {
            host: crate::app::host::new_host(proxy.clone(), pool),
            saved_settings: settings.clone(),
            settings,
            settings_path,
            events: Vec::new(),
            proxy,
            _message_window: message_window,
            hotkeys,
            unavailable: Vec::new(),
            menu_actions: HashMap::new(),
            requests: Vec::new(),
            row_batches: Vec::new(),
            rereading: Vec::new(),
            rereads: Vec::new(),
            clip_edits: Vec::new(),
            enabled: true,
            shortcuts_paused: false,
            toasts: Toasts::default(),
            scheduler: Scheduler::new(),
            busy: Busy::default(),
            last_area: None,
            started: false,
            overlay: None,
            ocr_running: false,
            pins: Vec::new(),
            next_pin: 1,
            debug: None,
            scrolling: None,
        }
    }

    /// Registers the shortcuts and opens the graphics device. Call once, from the event loop.
    pub fn start(&mut self) {
        self.started = true;
        if let Some(debug) = &self.debug {
            // The harness runs just the capture flow: no shortcuts or links.
            self.host.warm_up();
            self.events.push(AppEvent::Run { command: debug.command, delay: Duration::ZERO, countdown: 0 });
            return;
        }
        self.register_hotkeys();
        self.host.warm_up();
    }

    // ---- what Drawer uses ----

    /// Whether `id` is one of Cropmark's windows.
    pub fn owns(&self, id: WindowId) -> bool {
        self.host.is_open(id)
    }

    /// An event for one of Cropmark's windows.
    pub fn window_event(&mut self, id: WindowId, event: WindowEvent) {
        self.host.window_event(id, event, &mut self.settings, &mut self.events);
    }

    /// Queues an event; it's handled at the next `update`.
    pub fn push(&mut self, event: AppEvent) {
        self.events.push(event);
    }

    /// Fills Cropmark's submenu in Drawer's tray menu (nothing while it's off).
    pub fn append_menu(&mut self, menu: &Submenu) {
        if !self.enabled {
            self.menu_actions.clear();
            return;
        }
        let (hotkeys, settings) = (&self.hotkeys, &self.settings);
        let shortcut = |c: Command| if hotkeys.registered(c) { settings.shortcut(c) } else { None };
        self.menu_actions = tray::append_menu(menu, &shortcut);
    }

    /// Styles open windows again after the appearance changed (Drawer's Settings).
    pub fn restyle(&self) {
        self.host.restyle();
    }

    /// Rows split from tables since the last call, for Clipmark.
    pub fn take_row_batches(&mut self) -> Vec<crate::split::RowBatch> {
        std::mem::take(&mut self.row_batches)
    }

    /// Reads a Clipmark collection's rows again on a worker thread; the corrected text comes
    /// back through `take_rereads`. Does nothing while that collection is still being read.
    pub fn reread_rows(&mut self, job: crate::reread::Job) {
        if self.rereading.contains(&job.collection) {
            return;
        }
        self.rereading.push(job.collection);
        let n = job.rows.len();
        let toast = ToastContent::new(format!("Reading {n} row{} again…", if n == 1 { "" } else { "s" }), glyphs::TEXT).detail("You can keep working");
        self.toast(toast.duration(Duration::from_secs(3)));
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let done = crate::reread::run(job, crate::capture::ocr::recognize_words);
            let _ = proxy.send_event(AppEvent::RowsReread(done));
        });
    }

    /// Collections read again since the last call.
    pub fn take_rereads(&mut self) -> Vec<crate::reread::Reread> {
        std::mem::take(&mut self.rereads)
    }

    /// Clipmark images edited since the last call (clip id, finished picture).
    pub fn take_clip_edits(&mut self) -> Vec<(i64, RgbaImage)> {
        std::mem::take(&mut self.clip_edits)
    }

    /// Opens Clipmark image clip `clip` in an editor whose Update Clip sends it back.
    pub fn edit_clip(&mut self, clip: i64, image: RgbaImage) {
        let _ = self.proxy.send_event(AppEvent::OpenClipEditor { clip, shot: Screenshot { image, scale: 1.0 } });
    }

    /// What Cropmark asked of Drawer since the last call.
    pub fn take_requests(&mut self) -> Vec<ToolRequest> {
        std::mem::take(&mut self.requests)
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Changes are saved at the next `update`. After changing shortcuts, call
    /// `shortcuts_changed`.
    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }

    /// The commands whose shortcut another app or Windows already owns.
    pub fn unavailable(&self) -> &[Command] {
        &self.unavailable
    }

    /// Pauses the global shortcuts while Settings records one, or brings them back.
    pub fn pause_shortcuts(&mut self, paused: bool) {
        self.shortcuts_paused = paused;
        self.register_hotkeys();
    }

    /// The shortcuts in the settings changed: register them again and update the tray menu.
    pub fn shortcuts_changed(&mut self) {
        if self.settings != self.saved_settings {
            self.save_settings();
        }
        self.register_hotkeys();
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Switches Cropmark on or off (Drawer's Settings). Off, it has no shortcuts and no menu
    /// items; captures already under way finish.
    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            self.enabled = on;
            self.register_hotkeys();
        }
    }

    /// Shows a toast on the monitor under the pointer (Drawer uses Cropmark's toasts too).
    pub fn toast(&mut self, content: ToastContent) {
        let monitors = screen::monitors();
        if let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) {
            self.toasts.show(content, m, &self.proxy);
        }
    }

    /// Saves settings after a change (errors are shown, not fatal).
    /// Writes the settings now, for sync, which must know that they're kept.
    pub fn save_now(&self) -> std::io::Result<()> {
        self.settings.save(&self.settings_path)
    }

    fn save_settings(&mut self) {
        self.saved_settings = self.settings.clone();
        if let Err(e) = self.settings.save(&self.settings_path) {
            self.toast(ToastContent::new("Couldn't save settings", glyphs::WARNING).detail(e.to_string()));
        }
    }

    /// Handles queued events until none are left (handlers may queue more).
    fn process(&mut self, el: &ActiveEventLoop) {
        while !self.events.is_empty() {
            for event in std::mem::take(&mut self.events) {
                self.handle(event, el);
            }
        }
    }

    fn handle(&mut self, event: AppEvent, el: &ActiveEventLoop) {
        match event {
            AppEvent::Wake => {}
            AppEvent::CloseWindow(id) => self.host.close(id),
            AppEvent::Repaint(id) => self.host.request_repaint(id),
            AppEvent::Layered { id, input } => {
                if self.toasts.owns(id) {
                    if input == crate::ui::layered::LayeredInput::Timer {
                        self.toasts.on_timer(Instant::now());
                    }
                } else if let Some(pin) = self.pins.iter_mut().find(|p| p.id == id) {
                    let action = pin.input(input);
                    self.pin_action(id, action);
                }
            }
            AppEvent::Run { command, delay, countdown } => self.run_command(command, delay, countdown),
            AppEvent::Countdown { command, remaining } => {
                if remaining == 0 {
                    self.busy.countdown = false;
                    self.events.push(AppEvent::StartNow(command));
                } else {
                    let content =
                        ToastContent::new(format!("Capturing in {remaining}…"), glyphs::TIMER).duration(Duration::from_millis(800));
                    self.toast(content);
                    let next = AppEvent::Countdown { command, remaining: remaining - 1 };
                    self.scheduler.add(Instant::now() + Duration::from_secs(1), next);
                }
            }
            AppEvent::StartNow(command) => self.start_capture(command, el),
            AppEvent::Link(url) => match parse_link(&url) {
                Some(LinkAction::Run(command)) => self.run_command(command, Duration::ZERO, 0),
                Some(LinkAction::Settings) => self.requests.push(ToolRequest::OpenSettings),
                Some(LinkAction::Unknown(_)) | None => {
                    self.toast(ToastContent::new("Unknown Cropmark link", glyphs::QUESTION).detail(url));
                }
            },
            // An older standalone Cropmark.exe was started: Drawer is the one running.
            AppEvent::AlreadyRunning => self.requests.push(ToolRequest::OpenSettings),
            AppEvent::HotKey(id) => {
                if let Some(command) = self.hotkeys.command_for(id) {
                    self.run_command(command, Duration::ZERO, 0);
                }
            }
            AppEvent::Menu(id) if crate::ui::pin::parse_menu_id(&id.0).is_some() => {
                if let Some((pin, choice)) = crate::ui::pin::parse_menu_id(&id.0)
                    && let Some(p) = self.pins.iter_mut().find(|p| p.id == pin)
                {
                    let action = p.menu_action(choice);
                    self.pin_action(pin, action);
                }
            }
            AppEvent::Menu(id) => match self.menu_actions.get(&id).copied() {
                Some(TrayAction::Run(command)) => self.run_command(command, MENU_DELAY, 0),
                Some(TrayAction::Delayed(command, seconds)) => self.run_command(command, MENU_DELAY, seconds),
                Some(TrayAction::CloseAllPins) => self.events.push(AppEvent::CloseAllPins),
                None => {}
            },
            AppEvent::CloseAllPins => self.pins.clear(),
            // Drawer redraws the tray icon; Cropmark's windows follow the theme as they open.
            AppEvent::ThemeChanged => {}
            AppEvent::Toast(content) => self.toast(content),
            AppEvent::Deliver(shot) => self.deliver(shot),
            AppEvent::OverlayDone { monitor, outcome } => self.overlay_done(monitor, outcome, el),
            AppEvent::CopyText(shot) => {
                self.ocr_running = true;
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let result = crate::capture::ocr::recognize(&shot.image);
                    let _ = proxy.send_event(AppEvent::OcrDone(result));
                });
            }
            AppEvent::OcrDone(result) => {
                self.ocr_running = false;
                self.copy_text_result(result);
            }
            AppEvent::OpenEditor(shot) => self.open_editor(shot, None, el),
            AppEvent::OpenClipEditor { clip, shot } => self.open_editor(shot, Some(clip), el),
            AppEvent::ClipEdited { clip, image } => self.clip_edits.push((clip, image)),
            AppEvent::Pin(shot) => self.add_pin(shot),
            AppEvent::SaveChosen { window, path } => {
                if let Some(id) = result_target(&self.host.ids(), window)
                    && let Some(editor) = self.host.content_mut::<EditorWindow>(id)
                {
                    editor.save_chosen(path);
                    self.host.request_repaint(id);
                }
            }
            AppEvent::ScrollUpdate { outcome, height, problem } => self.scroll_update(outcome, height, problem),
            AppEvent::ScrollFinish { keep } => self.scroll_finish(keep),
            AppEvent::GpuLost(generation) => self.host.gpu_lost(generation),
            AppEvent::EditorMinWidth { window, width } => {
                if let Some(w) = self.host.winit(window) {
                    crate::editor::window::apply_min_width(w, width);
                }
            }
            AppEvent::RowsReread(done) => {
                self.rereading.retain(|id| *id != done.collection);
                self.rereads.push(done);
            }
            AppEvent::RowsReady(batch) => {
                if self.debug.is_some() {
                    println!("ROWS {} {:?}", batch.rows.len(), batch.name);
                } else {
                    self.row_batches.push(batch);
                }
            }
        }
    }

    /// Registers the shortcuts as the settings say (none while off or paused), and asks
    /// Drawer to rebuild the tray menu, which shows them.
    fn register_hotkeys(&mut self) {
        if self.debug.is_some() || !self.started {
            return;
        }
        if self.enabled && !self.shortcuts_paused {
            self.unavailable = self.hotkeys.register_all(&self.settings);
        } else {
            self.hotkeys.unregister_all();
            if !self.enabled {
                self.unavailable.clear();
            }
        }
        self.requests.push(ToolRequest::MenuChanged);
    }

    /// Mac `ScrollingCaptureSession.show`: the panel follows the worker's progress.
    fn scroll_update(&mut self, outcome: crate::scrolling::stitcher::Outcome, height: u32, problem: Option<String>) {
        use crate::scrolling::stitcher::Outcome;
        let Some(run) = &mut self.scrolling else { return };
        run.status.pixels = height;
        run.status.problem = problem;
        match outcome {
            Outcome::LostTrack => run.status.lost_track = true,
            Outcome::Added(_) => run.status.lost_track = false,
            _ => {}
        }
        if self.debug.is_some() {
            println!("SCROLL {outcome:?} height {height} problem {:?}", run.status.problem);
        }
        if let Some(id) = run.panel {
            let status = run.status.clone();
            if let Some(panel) = self.host.content_mut::<crate::scrolling::panel::ScrollPanel>(id) {
                panel.set_status(status);
                self.host.request_repaint(id);
            }
        }
    }

    /// Mac `ScrollingCaptureSession.finish`: stop, close the border and panel, deliver the image.
    fn scroll_finish(&mut self, keep: bool) {
        let Some(run) = self.scrolling.take() else { return };
        if let Some(id) = run.panel {
            self.host.close(id);
        }
        self.busy.scrolling = false;
        let scale = run.scale;
        let image = run.session.finish(keep);
        drop(run.border);
        if self.debug.is_some() {
            println!("SCROLL_FINISH keep {keep} height {:?}", image.as_ref().map(|i| i.height()));
            return; // the harness delivers nothing: no clipboard, no files
        }
        match (keep, image) {
            (true, Some(image)) => self.events.push(AppEvent::Deliver(Screenshot { image, scale })),
            (true, None) => self.toast(ToastContent::new("Couldn't capture the page", glyphs::WARNING)),
            _ => {}
        }
    }

    /// Shows the border and the panel for `area` (virtual-screen pixels on monitor `m`), then
    /// starts the capture worker.
    fn start_scrolling(&mut self, area: crate::PixelRect, m: &MonitorInfo, auto: bool, el: &ActiveEventLoop) {
        use crate::scrolling::{border, panel, session::ScrollSession};
        let margin = border::margin_px(m.scale) as i32;
        let pixmap = border::render_border((area.w, area.h), m.scale);
        let at = (area.x - margin, area.y - margin);
        let layered = crate::ui::layered::open(
            SCROLL_BORDER_ID,
            crate::PixelRect { x: at.0, y: at.1, w: pixmap.width(), h: pixmap.height() },
            true,
            self.proxy.clone(),
        );
        layered.update(&pixmap, at, 255);
        layered.show(false);

        let size = ((panel::SIZE.0 * m.scale).round() as u32, (panel::SIZE.1 * m.scale).round() as u32);
        let (x, y) = panel::panel_position(area, size, m.work, (12.0 * m.scale).round() as u32, m.scale);
        let spec = WindowSpec {
            title: if auto { "Cropmark full page capture" } else { "Cropmark scrolling capture" }.into(),
            rect: crate::PixelRect { x, y, w: size.0, h: size.1 },
            kind: WindowKind::Panel,
            focus: self.debug.as_ref().is_none_or(|d| d.focus),
        };
        let status = panel::ScrollStatus { auto, ..Default::default() };
        let content = panel::ScrollPanel::with_status(status.clone());
        let panel_id = match self.host.open(el, spec, Box::new(content), &mut self.settings, &mut self.events) {
            Ok(id) => Some(id),
            Err(e) => {
                self.toast(ToastContent::new("Couldn't open the scrolling panel", glyphs::WARNING).detail(e));
                return;
            }
        };
        if self.debug.is_some() {
            let panel_hwnd = panel_id.and_then(|id| self.host.hwnd(id)).map_or(0, |h| h.0 as isize);
            println!("SCROLL_WINDOWS area {area:?} BORDER_HWND {} PANEL_HWND {panel_hwnd}", layered.hwnd().0 as isize);
        }
        self.busy.scrolling = true;
        let session = if auto { ScrollSession::start_auto(area, self.proxy.clone()) } else { ScrollSession::start(area, self.proxy.clone()) };
        self.scrolling = Some(ScrollingRun { session, border: layered, panel: panel_id, scale: m.scale, status });
    }

    /// Floats `shot` above other windows, centred on the monitor under the pointer.
    fn add_pin(&mut self, shot: Screenshot) {
        let monitors = screen::monitors();
        let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) else { return };
        let id = self.next_pin;
        self.next_pin += 1;
        let pin = Pin::new(id, shot, m, self.proxy.clone());
        pin.show(true);
        self.pins.push(pin);
    }

    fn pin_action(&mut self, id: u32, action: PinAction) {
        match action {
            PinAction::None => {}
            PinAction::Close => self.pins.retain(|p| p.id != id),
            PinAction::Copy => {
                let Some(pin) = self.pins.iter().find(|p| p.id == id) else { return };
                match crate::ui::clipboard::copy_image(pin.image(), pin.scale()) {
                    Ok(()) => self.toast(ToastContent::new("Copied image", glyphs::COPY)),
                    Err(e) => self.toast(ToastContent::new("Couldn't copy the image", glyphs::WARNING).detail(e)),
                }
            }
            PinAction::ShowMenu(x, y) => {
                if let Some(pin) = self.pins.iter().find(|p| p.id == id) {
                    pin.show_menu(x, y);
                }
            }
        }
    }

    /// Opens an editor on the monitor under the pointer, sized for the capture.
    fn open_editor(&mut self, shot: Screenshot, clip: Option<i64>, el: &ActiveEventLoop) {
        let monitors = screen::monitors();
        let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) else { return };
        let rect = crate::editor::window::initial_rect(shot.image.dimensions(), m);
        let content = EditorWindow::new(shot, &self.settings, self.proxy.clone());
        let content = match clip {
            Some(clip) => content.for_clip(clip),
            None => content,
        };
        let spec = WindowSpec {
            title: content.title(),
            rect,
            kind: WindowKind::Normal { min_size: crate::editor::window::min_size(m.scale), resizable: true },
            focus: self.debug.as_ref().is_none_or(|d| d.focus),
        };
        if let Err(e) = self.host.open(el, spec, Box::new(content), &mut self.settings, &mut self.events) {
            self.toast(ToastContent::new("Couldn't open the editor", glyphs::WARNING).detail(e));
        }
    }

    /// Opens the selection overlay on every monitor, over a frozen capture of each.
    fn show_overlay(&mut self, command: Command, el: &ActiveEventLoop) {
        let started = Instant::now();
        let shots: Vec<(MonitorInfo, Arc<RgbaImage>)> =
            screen::capture_all().into_iter().map(|s| (s.monitor, Arc::new(s.image))).collect();
        if shots.is_empty() {
            self.toast(ToastContent::new("Couldn't capture the screen", glyphs::WARNING));
            return;
        }
        let windows = crate::capture::windows_list::visible_windows(std::process::id());
        let monitors: Vec<MonitorInfo> = shots.iter().map(|(m, _)| m.clone()).collect();
        let under = screen::monitor_under_cursor(&monitors);
        let hint = match command {
            Command::Text => "Drag over the text to copy",
            Command::Scrolling => "Select the area to scroll-capture",
            Command::FullPage => "Select the page: Cropmark scrolls it for you",
            _ => "Drag to select an area",
        };
        let focus = self.debug.as_ref().is_none_or(|d| d.focus);
        let mut ids = Vec::new();
        for (i, (monitor, image)) in shots.iter().enumerate() {
            let rects = crate::capture::windows_list::rects_for_monitor(&windows, monitor.rect);
            let model = OverlayModel::new(image.dimensions(), rects);
            let content = OverlayWindow::new(i, image.clone(), model, hint);
            let spec = WindowSpec {
                title: "Cropmark selection".into(),
                rect: monitor.rect,
                kind: WindowKind::Overlay,
                focus: focus && i == under,
            };
            match self.host.open(el, spec, Box::new(content), &mut self.settings, &mut self.events) {
                Ok(id) => ids.push(id),
                Err(e) => eprintln!("{e}"),
            }
        }
        self.busy.overlay = true;
        self.overlay = Some(OverlaySession { command, shots, windows: ids, started, reported: false });
    }

    fn overlay_done(&mut self, monitor: usize, outcome: OverlayOutcome, el: &ActiveEventLoop) {
        let Some(session) = self.overlay.take() else { return };
        for id in &session.windows {
            self.host.close(*id);
        }
        self.busy.overlay = false;
        if self.debug.is_some() {
            println!("OUTCOME {outcome:?}");
        }
        match outcome {
            OverlayOutcome::Selected(rect) => {
                let Some((m, image)) = session.shots.get(monitor) else { return };
                let cropped = image::imageops::crop_imm(image.as_ref(), rect.x as u32, rect.y as u32, rect.w, rect.h).to_image();
                self.last_area = Some(LastArea { device: m.device.clone(), monitor_size: (m.rect.w, m.rect.h), rect });
                let shot = Screenshot { image: cropped, scale: m.scale };
                match session.command {
                    Command::Text => self.events.push(AppEvent::CopyText(shot)),
                    Command::Scrolling => self.start_scrolling(rect.translate(m.rect.x, m.rect.y), m, false, el),
                    Command::FullPage => self.start_scrolling(rect.translate(m.rect.x, m.rect.y), m, true, el),
                    _ => self.events.push(AppEvent::Deliver(shot)),
                }
            }
            OverlayOutcome::Cancelled => {}
            OverlayOutcome::ColorPicked(hex) => match crate::ui::clipboard::copy_text(&hex) {
                Ok(()) => self.toast(ToastContent::new(format!("Copied {hex}"), glyphs::EYEDROPPER)),
                Err(e) => self.toast(ToastContent::new("Couldn't copy the color", glyphs::WARNING).detail(e)),
            },
        }
    }

    /// Mac `CaptureController.copyText(in:)`: codes win over text.
    fn copy_text_result(&mut self, result: crate::capture::ocr::TextResult) {
        let (copy, toast) = if !result.codes.is_empty() {
            let title = if result.codes.len() == 1 { "Copied QR code".to_string() } else { format!("Copied {} codes", result.codes.len()) };
            (result.codes.join("\n"), ToastContent::new(title, glyphs::TEXT))
        } else if !result.text.trim().is_empty() {
            let lines = result.text.lines().filter(|l| !l.trim().is_empty()).count();
            let title = format!("Copied text ({lines} line{})", if lines == 1 { "" } else { "s" });
            let first = result.text.lines().next().unwrap_or("").to_string();
            (result.text.clone(), ToastContent::new(title, glyphs::TEXT).detail(first))
        } else {
            self.toast(ToastContent::new("No text found", glyphs::SEARCH).detail("Try selecting a larger area"));
            return;
        };
        if self.debug.is_some() {
            println!("TEXT:\n{copy}");
            self.toast(toast);
            return;
        }
        match crate::ui::clipboard::copy_text(&copy) {
            Ok(()) => self.toast(toast),
            Err(e) => self.toast(ToastContent::new("Couldn't copy the text", glyphs::WARNING).detail(e)),
        }
    }

    /// Mac `CaptureController.start(_:delay:countdown:)`.
    fn run_command(&mut self, command: Command, delay: Duration, countdown: u32) {
        if self.busy.any() {
            return;
        }
        if !self.enabled {
            self.toast(ToastContent::new("Cropmark is off", glyphs::INFO).detail("Turn it on in Drawer's Settings"));
            return;
        }
        let at = Instant::now() + delay;
        if countdown > 0 {
            self.busy.countdown = true;
            self.scheduler.add(at, AppEvent::Countdown { command, remaining: countdown });
        } else if delay.is_zero() {
            self.events.push(AppEvent::StartNow(command));
        } else {
            self.scheduler.add(at, AppEvent::StartNow(command));
        }
    }

    fn start_capture(&mut self, command: Command, el: &ActiveEventLoop) {
        if self.busy.any() {
            return;
        }
        let monitors = screen::monitors();
        let capture = |rect: crate::PixelRect, scale: f32| {
            screen::capture_rect(rect).map(|image| Screenshot { image, scale })
        };
        let shot = match command {
            Command::FullScreen => {
                let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) else { return };
                capture(m.rect, m.scale)
            }
            Command::LastArea => {
                let target = self.last_area.as_ref().and_then(|la| last_area_target(la, &monitors));
                let Some((i, rect)) = target else {
                    self.show_overlay(Command::Area, el);
                    return;
                };
                let m = &monitors[i];
                capture(rect.translate(m.rect.x, m.rect.y), m.scale)
            }
            Command::Scrolling | Command::FullPage if self.debug.is_some() => {
                // The harness skips the overlay: a 600×400 (× scale) area around the pointer.
                let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) else { return };
                let (px, py) = screen::cursor_position();
                let (w, h) = ((600.0 * m.scale) as u32, (400.0 * m.scale) as u32);
                let x = (px - w as i32 / 2).clamp(m.rect.x, (m.rect.right() - w as i32).max(m.rect.x));
                let y = (py - h as i32 / 2).clamp(m.rect.y, (m.rect.bottom() - h as i32).max(m.rect.y));
                let auto = command == Command::FullPage;
                self.start_scrolling(crate::PixelRect { x, y, w: w.min(m.rect.w), h: h.min(m.rect.h) }, m, auto, el);
                return;
            }
            Command::Area | Command::Text | Command::Scrolling | Command::FullPage => {
                self.show_overlay(command, el);
                return;
            }
        };
        match shot {
            Ok(shot) => self.events.push(AppEvent::Deliver(shot)),
            Err(e) => self.toast(ToastContent::new("Couldn't capture the screen", glyphs::WARNING).detail(e)),
        }
    }

    /// Follows Settings › After capturing (Mac `CaptureController.deliver`).
    fn deliver(&mut self, shot: Screenshot) {
        if self.settings.play_sound {
            crate::ui::sound::play_shutter();
        }
        let d = delivery_for(self.settings.after_capture);
        if d.editor {
            self.events.push(AppEvent::OpenEditor(shot));
            return;
        }
        let folder = self.settings.save_folder.clone();
        let toast = copy_and_save(
            d,
            &folder,
            || crate::ui::clipboard::copy_image(&shot.image, shot.scale),
            || crate::ui::png::save_png(&shot.image, shot.scale, &folder).map_err(|e| e.to_string()),
        );
        if let Some(toast) = toast {
            self.toast(toast);
        }
        if d.pin {
            self.events.push(AppEvent::Pin(shot));
        }
    }

    /// The overlay watchdog: a capture whose overlay doesn't show within `OVERLAY_SHOW_LIMIT`
    /// (or that opened no overlay window) is cancelled with a toast, so Cropmark doesn't stay
    /// busy and ignore every capture. Returns when to look again.
    fn watch_overlay(&mut self, el: &ActiveEventLoop) -> Option<Instant> {
        let session = self.overlay.as_ref()?;
        let shown = session.windows.iter().filter(|id| self.host.shown_after(**id).is_some()).count();
        match overlay_watch(session.windows.len(), shown, session.started.elapsed()) {
            OverlayWatch::Shown => None,
            OverlayWatch::Wait(wait) => Some(Instant::now() + wait),
            OverlayWatch::GiveUp => {
                if self.debug.is_some() {
                    println!("OVERLAY_NOT_SHOWN {} of {} after {} ms", shown, session.windows.len(), session.started.elapsed().as_millis());
                }
                self.overlay_done(0, OverlayOutcome::Cancelled, el);
                self.toast(ToastContent::new("Couldn't show the capture overlay", glyphs::WARNING).detail("Try again in a moment"));
                None
            }
        }
    }

    /// Handles what's queued (and timers that are due), saves changed settings, and repaints
    /// windows that asked. Returns when it wants to run again.
    pub fn update(&mut self, el: &ActiveEventLoop) -> Option<Instant> {
        let due = self.scheduler.pop_due(Instant::now());
        self.events.extend(due);
        self.process(el);
        if self.settings != self.saved_settings {
            self.save_settings();
        }
        let watch = self.watch_overlay(el);
        self.host.repaint_due();
        let mut wake = [self.host.next_repaint(), self.scheduler.next(), watch].into_iter().flatten().min();
        if let Some(debug) = &self.debug {
            if let Some(session) = &mut self.overlay
                && !session.reported
                && session.windows.iter().all(|id| self.host.shown_after(*id).is_some())
            {
                session.reported = true;
                println!("OVERLAY_SHOWN_MS {}", session.started.elapsed().as_millis());
            }
            let idle = !self.busy.any() && self.overlay.is_none() && !self.ocr_running && !self.toasts.is_showing();
            if (idle && self.started && self.host.ids().is_empty()) || debug.quit_at.is_some_and(|t| Instant::now() >= t) {
                el.exit();
            }
            wake = Some(wake.map_or(Instant::now() + Duration::from_millis(50), |w| w.min(Instant::now() + Duration::from_millis(50))));
        }
        wake
    }

    /// The harness's own loop: `update`, then wait until it wants to run again.
    fn after(&mut self, el: &ActiveEventLoop) {
        let wake = self.update(el);
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// `--debug-capture area|fullscreen|text|lastarea`: the real capture flow with the debug
/// settings file, and without the tray, shortcuts or links. Quits when the flow is done.
pub fn run_debug_capture(command: Command, quit_after: Option<f32>, focus: bool) -> i32 {
    let event_loop = match EventLoop::<AppEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let mut app = App::with_settings(Proxy::new(event_loop.create_proxy()), GpuPool::default(), Settings::path(true));
    app.debug = Some(DebugRun { command, quit_at: quit_after.map(|s| Instant::now() + Duration::from_secs_f32(s)), focus });
    match event_loop.run_app(&mut app) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Copies and saves a capture as `d` says, and returns the toast to show (Mac
/// `CaptureController.deliver`). `folder` is where `save` writes. A failed copy doesn't stop
/// the save, so the screenshot isn't lost; the toast then says the copy failed.
fn copy_and_save(
    d: crate::capture::controller::Delivery,
    folder: &std::path::Path,
    copy: impl FnOnce() -> Result<(), String>,
    save: impl FnOnce() -> Result<PathBuf, String>,
) -> Option<ToastContent> {
    let copied = d.copy.then(copy);
    if !d.save {
        return copied.map(|copied| match copied {
            Ok(()) => ToastContent::new("Copied screenshot", glyphs::COPY),
            Err(e) => ToastContent::new("Couldn't copy the screenshot", glyphs::WARNING).detail(e),
        });
    }
    let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    Some(match (copied, save()) {
        (Some(Ok(())), Ok(_)) => ToastContent::new("Copied and saved", glyphs::SAVE),
        (None, Ok(_)) => ToastContent::new(format!("Saved to {name}"), glyphs::SAVE),
        (Some(Err(copy_error)), Ok(_)) => {
            ToastContent::new(format!("Saved to {name}"), glyphs::WARNING).detail(format!("Couldn't copy: {copy_error}"))
        }
        (Some(Err(_)), Err(e)) => ToastContent::new("Couldn't copy or save the screenshot", glyphs::WARNING).detail(e),
        (_, Err(e)) => ToastContent::new("Couldn't save the screenshot", glyphs::WARNING).detail(e),
    })
}

/// Where a worker thread's result for `window` goes: to that window if it's still open,
/// otherwise nowhere (it closed while the worker ran).
pub fn result_target(open: &[WindowId], window: WindowId) -> Option<WindowId> {
    open.contains(&window).then_some(window)
}


/// Only the harness runs `App` on a loop of its own; in Drawer, Drawer's loop calls it.
impl ApplicationHandler<AppEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            self.start();
        }
        self.after(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        App::window_event(self, id, event);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_for_closed_window_is_ignored() {
        let w = WindowId::dummy();
        assert_eq!(result_target(&[], w), None);
        assert_eq!(result_target(&[w], w), Some(w));
        assert_eq!(result_target(&[WindowId::from(7u64)], w), None);
    }

    // Delivery, with the clipboard and the disk replaced by closures.

    use crate::settings::AfterCapture;
    use std::cell::Cell;
    use std::path::Path;

    const FOLDER: &str = r"C:\Users\someone\Pictures\Screenshots";

    /// Runs `copy_and_save` for `after`; returns the toast and whether copy and save ran.
    fn deliver_with(after: AfterCapture, copy: Result<(), &str>, save: Result<(), &str>) -> (Option<ToastContent>, bool, bool) {
        let (copied, saved) = (Cell::new(false), Cell::new(false));
        let toast = copy_and_save(
            delivery_for(after),
            Path::new(FOLDER),
            || {
                copied.set(true);
                copy.map_err(String::from)
            },
            || {
                saved.set(true);
                save.map(|()| Path::new(FOLDER).join("Screenshot.png")).map_err(String::from)
            },
        );
        (toast, copied.get(), saved.get())
    }

    fn title_and_detail(toast: Option<ToastContent>) -> (String, Option<String>) {
        let toast = toast.expect("a toast");
        (toast.title, toast.detail)
    }

    #[test]
    fn copy_and_save_still_saves_when_the_copy_fails() {
        let (toast, _, saved) = deliver_with(AfterCapture::CopyAndSave, Err("the clipboard is busy"), Ok(()));
        assert!(saved, "the screenshot is saved, not lost");
        assert_eq!(
            title_and_detail(toast),
            ("Saved to Screenshots".to_string(), Some("Couldn't copy: the clipboard is busy".to_string()))
        );
    }

    #[test]
    fn copy_and_save_failing_both_says_so() {
        let (toast, _, saved) = deliver_with(AfterCapture::CopyAndSave, Err("the clipboard is busy"), Err("access denied"));
        assert!(saved);
        assert_eq!(title_and_detail(toast), ("Couldn't copy or save the screenshot".to_string(), Some("access denied".to_string())));
    }

    #[test]
    fn delivery_toasts_as_on_the_mac() {
        let toast = |after, copy, save| title_and_detail(deliver_with(after, copy, save).0);
        assert_eq!(toast(AfterCapture::CopyAndSave, Ok(()), Ok(())), ("Copied and saved".into(), None));
        assert_eq!(toast(AfterCapture::Copy, Ok(()), Ok(())), ("Copied screenshot".into(), None));
        assert_eq!(toast(AfterCapture::Save, Ok(()), Ok(())), ("Saved to Screenshots".into(), None));
        assert_eq!(toast(AfterCapture::Copy, Err("busy"), Ok(())), ("Couldn't copy the screenshot".into(), Some("busy".into())));
        assert_eq!(toast(AfterCapture::Save, Ok(()), Err("full")), ("Couldn't save the screenshot".into(), Some("full".into())));
        assert_eq!(toast(AfterCapture::CopyAndSave, Ok(()), Err("full")), ("Couldn't save the screenshot".into(), Some("full".into())));
        // Copy doesn't save, Save doesn't copy, and the editor and pins do neither here.
        assert!(!deliver_with(AfterCapture::Copy, Ok(()), Ok(())).2);
        assert!(!deliver_with(AfterCapture::Save, Ok(()), Ok(())).1);
        for after in [AfterCapture::Editor, AfterCapture::Pin] {
            let (toast, copied, saved) = deliver_with(after, Ok(()), Ok(()));
            assert!(toast.is_none() && !copied && !saved);
        }
    }
}
