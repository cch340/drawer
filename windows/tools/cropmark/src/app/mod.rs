//! The app shell: commands, triggers, the tray, and the event loop that ties them together.
//! Every trigger (shortcut, tray menu, link) becomes an `AppEvent::Run`, then a capture.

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
use events::AppEvent;
use host::Host;
use hotkeys::HotKeys;
use instance::{Instance, MessageWindow};
use links::{LinkAction, parse_link};
use scheduler::Scheduler;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tray::{Tray, TrayAction};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::settings::window::{SettingsTab, SettingsWindow, WIDTH as SETTINGS_WIDTH};

/// Delay for commands started from the tray menu, so the closing menu isn't captured.
const MENU_DELAY: Duration = Duration::from_millis(200);

/// Runs Cropmark: one instance, in the tray, until Quit.
pub fn run(args: &[String]) -> i32 {
    let link = args.iter().skip(1).find(|a| a.to_ascii_lowercase().starts_with("cropmark:")).cloned();
    let _guard = match instance::acquire() {
        Instance::Primary(guard) => guard,
        Instance::Secondary => {
            instance::forward_to_primary(link.as_deref());
            return 0;
        }
    };
    if let Ok(exe) = std::env::current_exe() {
        let _ = registry::register_link_protocol(&exe);
    }
    let event_loop = match EventLoop::<AppEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("couldn't start: {e}");
            return 1;
        }
    };
    let mut app = App::new(event_loop.create_proxy(), link);
    match event_loop.run_app(&mut app) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

pub struct App {
    host: Host,
    settings: Settings,
    settings_path: PathBuf,
    /// The settings as last written, so changes made in windows get saved.
    saved_settings: Settings,
    events: Vec<AppEvent>,
    proxy: EventLoopProxy<AppEvent>,
    /// Kept alive: it receives shortcuts, links and theme changes.
    _message_window: MessageWindow,
    hotkeys: HotKeys,
    unavailable: Vec<Command>,
    tray: Option<Tray>,
    toasts: Toasts,
    scheduler: Scheduler<AppEvent>,
    busy: Busy,
    last_area: Option<LastArea>,
    pending_link: Option<String>,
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
    fn new(proxy: EventLoopProxy<AppEvent>, link: Option<String>) -> App {
        let settings_path = Settings::path(false);
        let settings = Settings::load(&settings_path);
        let message_window = instance::create_message_window(proxy.clone());
        let hotkeys = HotKeys::new(message_window.hwnd());
        App {
            host: crate::app::host::new_host(proxy.clone()),
            saved_settings: settings.clone(),
            settings,
            settings_path,
            events: Vec::new(),
            proxy,
            _message_window: message_window,
            hotkeys,
            unavailable: Vec::new(),
            tray: None,
            toasts: Toasts::default(),
            scheduler: Scheduler::new(),
            busy: Busy::default(),
            last_area: None,
            pending_link: link,
            started: false,
            overlay: None,
            ocr_running: false,
            pins: Vec::new(),
            next_pin: 1,
            debug: None,
            scrolling: None,
        }
    }

    fn start_up(&mut self) {
        self.started = true;
        if let Some(debug) = &self.debug {
            // The harness runs just the capture flow: no tray, shortcuts or links.
            self.host.warm_up();
            self.events.push(AppEvent::Run { command: debug.command, delay: Duration::ZERO, countdown: 0 });
            return;
        }
        self.unavailable = self.hotkeys.register_all(&self.settings);
        let (hotkeys, settings) = (&self.hotkeys, &self.settings);
        let shortcut = |c: Command| if hotkeys.registered(c) { settings.shortcut(c) } else { None };
        match Tray::new(&shortcut, registry::taskbar_is_light()) {
            Ok(tray) => self.tray = Some(tray),
            Err(e) => eprintln!("{e}"),
        }
        install_menu_handler(self.proxy.clone());
        self.host.warm_up();
        if let Some(link) = self.pending_link.take() {
            self.events.push(AppEvent::Link(link));
        }
    }

    /// Saves settings after a change (errors are shown, not fatal).
    fn save_settings(&mut self) {
        self.saved_settings = self.settings.clone();
        if let Err(e) = self.settings.save(&self.settings_path) {
            self.toast(ToastContent::new("Couldn't save settings", glyphs::WARNING).detail(e.to_string()));
        }
    }

    fn toast(&mut self, content: ToastContent) {
        let monitors = screen::monitors();
        if let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) {
            self.toasts.show(content, m, &self.proxy);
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
            AppEvent::StartNow(command) => self.start(command, el),
            AppEvent::Link(url) => match parse_link(&url) {
                Some(LinkAction::Run(command)) => self.run_command(command, Duration::ZERO, 0),
                Some(LinkAction::Settings) => self.events.push(AppEvent::OpenSettings),
                Some(LinkAction::Unknown(_)) | None => {
                    self.toast(ToastContent::new("Unknown Cropmark link", glyphs::QUESTION).detail(url));
                }
            },
            AppEvent::AlreadyRunning => self.toast(ToastContent::new("Cropmark is already running", glyphs::INFO)),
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
            AppEvent::Menu(id) => match self.tray.as_ref().and_then(|t| t.action(&id)) {
                Some(TrayAction::Run(command)) => self.run_command(command, MENU_DELAY, 0),
                Some(TrayAction::Delayed(command, seconds)) => self.run_command(command, MENU_DELAY, seconds),
                Some(TrayAction::CloseAllPins) => self.events.push(AppEvent::CloseAllPins),
                Some(TrayAction::Settings) => self.events.push(AppEvent::OpenSettings),
                Some(TrayAction::About) => self.events.push(AppEvent::OpenAbout),
                Some(TrayAction::Quit) => self.events.push(AppEvent::Quit),
                None => {}
            },
            AppEvent::ThemeChanged => {
                if let Some(tray) = &mut self.tray {
                    tray.set_light_taskbar(registry::taskbar_is_light());
                }
            }
            AppEvent::OpenSettings => self.open_settings(crate::settings::window::SettingsTab::General, el),
            AppEvent::OpenAbout => self.open_settings(crate::settings::window::SettingsTab::About, el),
            AppEvent::CloseAllPins => self.pins.clear(),
            AppEvent::Quit => el.exit(),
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
            AppEvent::OpenEditor(shot) => self.open_editor(shot, el),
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
            AppEvent::RecordingShortcut(true) => self.hotkeys.unregister_all(),
            AppEvent::RecordingShortcut(false) => self.reregister_hotkeys(),
            AppEvent::SettingsChanged => {
                self.save_settings();
                self.reregister_hotkeys();
            }
            AppEvent::FolderChosen { window, path } => {
                if let Some(id) = result_target(&self.host.ids(), window)
                    && let Some(win) = self.host.content_mut::<SettingsWindow>(id)
                {
                    win.folder_picked(path, &mut self.settings);
                    self.host.request_repaint(id);
                }
            }
            AppEvent::GpuLost(generation) => self.host.gpu_lost(generation),
        }
    }

    /// The open Settings window, if any.
    fn settings_window(&mut self) -> Option<WindowId> {
        self.host.ids().into_iter().find(|id| self.host.content_mut::<SettingsWindow>(*id).is_some())
    }

    /// Opens Settings on `tab`, or brings the open one forward and switches its tab.
    fn open_settings(&mut self, tab: SettingsTab, el: &ActiveEventLoop) {
        if let Some(id) = self.settings_window() {
            if let Some(win) = self.host.content_mut::<SettingsWindow>(id) {
                win.set_tab(tab);
            }
            if let Some(w) = self.host.winit(id) {
                w.set_minimized(false);
                w.focus_window();
            }
            self.host.request_repaint(id);
            return;
        }
        let monitors = screen::monitors();
        let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) else { return };
        let (w, h) = ((SETTINGS_WIDTH * m.scale).round() as u32, (tab.initial_height() * m.scale).round() as u32);
        let rect = crate::PixelRect {
            x: m.work.x + (m.work.w as i32 - w as i32) / 2,
            y: m.work.y + ((m.work.h as i32 - h as i32) / 2 - (30.0 * m.scale) as i32).max(0),
            w,
            h,
        };
        let content = SettingsWindow::new(tab, self.unavailable.clone()).with_proxy(self.proxy.clone());
        let spec = WindowSpec {
            title: "Cropmark Settings".into(),
            rect,
            kind: WindowKind::Normal {
                min_size: ((SETTINGS_WIDTH * m.scale).round() as u32, (100.0 * m.scale).round() as u32),
                // Settings sizes itself to its tab; resizing or maximizing it would only snap back.
                resizable: false,
            },
            focus: true,
        };
        if let Err(e) = self.host.open(el, spec, Box::new(content), &mut self.settings, &mut self.events) {
            self.toast(ToastContent::new("Couldn't open Settings", glyphs::WARNING).detail(e));
        }
    }

    /// Registers the shortcuts again after a change, refreshes the tray menu and tells the
    /// Settings window which ones Windows or another app refused.
    fn reregister_hotkeys(&mut self) {
        if self.debug.is_some() {
            return;
        }
        self.unavailable = self.hotkeys.register_all(&self.settings);
        let (hotkeys, settings) = (&self.hotkeys, &self.settings);
        let shortcut = |c: Command| if hotkeys.registered(c) { settings.shortcut(c) } else { None };
        if let Some(tray) = &mut self.tray {
            tray.rebuild_menu(&shortcut);
        }
        if let Some(id) = self.settings_window() {
            let unavailable = self.unavailable.clone();
            if let Some(win) = self.host.content_mut::<SettingsWindow>(id) {
                win.set_unavailable(unavailable);
            }
            self.host.request_repaint(id);
        }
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
    fn start_scrolling(&mut self, area: crate::PixelRect, m: &MonitorInfo, el: &ActiveEventLoop) {
        use crate::scrolling::{border, panel, session::ScrollSession};
        let margin = border::margin_px(m.scale) as i32;
        let pixmap = border::render_border((area.w, area.h), m.scale);
        let at = (area.x - margin, area.y - margin);
        let layered = crate::ui::layered::LayeredWindow::new(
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
            title: "Cropmark scrolling capture".into(),
            rect: crate::PixelRect { x, y, w: size.0, h: size.1 },
            kind: WindowKind::Panel,
            focus: self.debug.as_ref().is_none_or(|d| d.focus),
        };
        let content = panel::ScrollPanel::new();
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
        let session = ScrollSession::start(area, self.proxy.clone());
        self.scrolling =
            Some(ScrollingRun { session, border: layered, panel: panel_id, scale: m.scale, status: Default::default() });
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
    fn open_editor(&mut self, shot: Screenshot, el: &ActiveEventLoop) {
        let monitors = screen::monitors();
        let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) else { return };
        let rect = crate::editor::window::initial_rect(shot.image.dimensions(), m);
        let content = EditorWindow::new(shot, &self.settings, self.proxy.clone());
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
                    Command::Scrolling => self.start_scrolling(rect.translate(m.rect.x, m.rect.y), m, el),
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

    fn start(&mut self, command: Command, el: &ActiveEventLoop) {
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
            Command::Scrolling if self.debug.is_some() => {
                // The harness skips the overlay: a 600×400 (× scale) area around the pointer.
                let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) else { return };
                let (px, py) = screen::cursor_position();
                let (w, h) = ((600.0 * m.scale) as u32, (400.0 * m.scale) as u32);
                let x = (px - w as i32 / 2).clamp(m.rect.x, (m.rect.right() - w as i32).max(m.rect.x));
                let y = (py - h as i32 / 2).clamp(m.rect.y, (m.rect.bottom() - h as i32).max(m.rect.y));
                self.start_scrolling(crate::PixelRect { x, y, w: w.min(m.rect.w), h: h.min(m.rect.h) }, m, el);
                return;
            }
            Command::Area | Command::Text | Command::Scrolling => {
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

    fn after(&mut self, el: &ActiveEventLoop) {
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
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        let _ = &self.unavailable;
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
    let mut app = App::new(event_loop.create_proxy(), None);
    app.settings_path = Settings::path(true);
    app.settings = Settings::load(&app.settings_path);
    app.saved_settings = app.settings.clone();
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

/// Tray menu choices arrive on muda's own channel; forward them into the event loop.
fn install_menu_handler(proxy: EventLoopProxy<AppEvent>) {
    tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: tray_icon::menu::MenuEvent| {
        let _ = proxy.send_event(AppEvent::Menu(event.id));
    })));
}

impl ApplicationHandler<AppEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            self.start_up();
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
