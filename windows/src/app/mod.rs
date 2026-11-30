//! The app shell: commands, triggers, the tray, and the event loop that ties them together.
//! Every trigger (shortcut, tray menu, link) becomes an `AppEvent::Run`, then a capture.

pub mod commands;
pub mod events;
pub mod host;
pub mod hotkeys;
pub mod instance;
pub mod links;
pub mod registry;
pub mod scheduler;
pub mod tray;

use crate::Screenshot;
use crate::capture::controller::{Busy, LastArea, delivery_for};
use crate::capture::screen;
use crate::settings::Settings;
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
}

impl App {
    fn new(proxy: EventLoopProxy<AppEvent>, link: Option<String>) -> App {
        let settings_path = Settings::path(false);
        let settings = Settings::load(&settings_path);
        let message_window = instance::create_message_window(proxy.clone());
        let hotkeys = HotKeys::new(message_window.hwnd());
        App {
            host: Host::new(proxy.clone()),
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
        }
    }

    fn start_up(&mut self) {
        self.started = true;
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
    #[allow(dead_code)]
    fn save_settings(&mut self) {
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
                if self.toasts.owns(id) && input == crate::ui::layered::LayeredInput::Timer {
                    self.toasts.on_timer(Instant::now());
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
            AppEvent::OpenSettings | AppEvent::OpenAbout => {
                self.toast(ToastContent::new("Not built yet", glyphs::INFO));
            }
            AppEvent::CloseAllPins => {}
            AppEvent::Quit => el.exit(),
            AppEvent::Toast(content) => self.toast(content),
            AppEvent::Deliver(shot) => self.deliver(shot),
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

    fn start(&mut self, command: Command, _el: &ActiveEventLoop) {
        if self.busy.any() {
            return;
        }
        match command {
            Command::FullScreen => {
                let monitors = screen::monitors();
                let Some(m) = monitors.get(screen::monitor_under_cursor(&monitors)) else { return };
                match screen::capture_rect(m.rect) {
                    Ok(image) => self.events.push(AppEvent::Deliver(Screenshot { image, scale: m.scale })),
                    Err(e) => self.toast(ToastContent::new("Couldn't capture the screen", glyphs::WARNING).detail(e)),
                }
            }
            Command::Area | Command::Text | Command::Scrolling | Command::LastArea => {
                let _ = &self.last_area;
                self.toast(ToastContent::new("Not built yet", glyphs::INFO));
            }
        }
    }

    /// Follows Settings › After capturing (Mac `CaptureController.deliver`).
    fn deliver(&mut self, shot: Screenshot) {
        if self.settings.play_sound {
            crate::ui::sound::play_shutter();
        }
        let d = delivery_for(self.settings.after_capture);
        // The editor (Task 14) and pins (Task 16) aren't built yet; until then they copy.
        let copy = d.copy || d.editor || d.pin;
        let mut copied = false;
        if copy {
            match crate::ui::clipboard::copy_image(&shot.image, shot.scale) {
                Ok(()) => copied = true,
                Err(e) => {
                    self.toast(ToastContent::new("Couldn't copy the screenshot", glyphs::WARNING).detail(e));
                    return;
                }
            }
        }
        if d.save {
            let folder = self.settings.save_folder.clone();
            match crate::ui::png::save_png(&shot.image, shot.scale, &folder) {
                Ok(_) if copied => self.toast(ToastContent::new("Copied and saved", glyphs::SAVE)),
                Ok(_) => {
                    let name = folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    self.toast(ToastContent::new(format!("Saved to {name}"), glyphs::SAVE));
                }
                Err(e) => {
                    self.toast(ToastContent::new("Couldn't save the screenshot", glyphs::WARNING).detail(e.to_string()));
                }
            }
        } else if copied {
            self.toast(ToastContent::new("Copied screenshot", glyphs::COPY));
        }
    }

    fn after(&mut self, el: &ActiveEventLoop) {
        let due = self.scheduler.pop_due(Instant::now());
        self.events.extend(due);
        self.process(el);
        self.host.repaint_due();
        let wake = [self.host.next_repaint(), self.scheduler.next()].into_iter().flatten().min();
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        let _ = &self.unavailable;
    }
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
