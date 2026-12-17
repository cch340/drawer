//! The app: one instance, in the tray, watching the clipboard until Quit.
//!
//! - A clipboard change is read, judged (`capture::decide`) and kept in the store.
//! - The shortcut opens the popup over the app in front, remembering that app.
//! - Pasting puts the clip on the clipboard, gives the focus back to that app, then types
//!   Ctrl+V once it has the focus.

use crate::capture::{Decision, OWN_MARKER, decide};
use crate::events::ClipEvent;
use crate::host::{Host, Shared, WindowKind, WindowSpec, hwnd_of, new_host};
use crate::popup::{Popup, SIZE as POPUP_SIZE};
use crate::settings::Settings;
use crate::store::{Added, Store};
use crate::tray::{MenuState, Tray, TrayAction};
use drawer_shell::PixelRect;
use drawer_win::hotkeys::HotKeys;
use drawer_win::instance::{self, Instance, MessageWindow, ShellMessage};
use drawer_win::registry::{self, SOFTWARE};
use drawer_win::scheduler::Scheduler;
use drawer_win::{clipboard, input};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

const MUTEX: &str = r"Local\Clipmark.SingleInstance";
const WINDOW_CLASS: &str = "ClipmarkMessageWindow";
const RUN_VALUE: &str = "Clipmark";
/// How long the app gets to take the focus back before Ctrl+V is typed.
const PASTE_DELAY: Duration = Duration::from_millis(80);
/// Reading a busy clipboard is tried again this often, this many times.
const READ_RETRY: Duration = Duration::from_millis(60);
const READ_ATTEMPTS: u32 = 5;

/// Runs Clipmark: one instance, in the tray, until Quit.
pub fn run() -> i32 {
    let _guard = match instance::acquire(MUTEX) {
        Instance::Primary(guard) => guard,
        Instance::Secondary => {
            instance::forward_to_primary(WINDOW_CLASS, None);
            return 0;
        }
    };
    let store = match Store::open(&Store::default_path()) {
        Ok(store) => store,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let event_loop = match EventLoop::<ClipEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("couldn't start: {e}");
            return 1;
        }
    };
    let settings_path = Settings::path(false);
    let mut app = App::new(event_loop.create_proxy(), store, settings_path, true);
    match event_loop.run_app(&mut app) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

pub struct App {
    pub(crate) host: Host,
    pub(crate) shared: Shared,
    settings_path: PathBuf,
    saved_settings: Settings,
    pub(crate) events: Vec<ClipEvent>,
    proxy: EventLoopProxy<ClipEvent>,
    /// Receives the shortcut, second launches, theme and clipboard changes.
    message_window: MessageWindow,
    hotkeys: HotKeys<()>,
    shortcut_ok: bool,
    tray: Option<Tray>,
    scheduler: Scheduler<ClipEvent>,
    pub(crate) popup: Option<WindowId>,
    popup_visible: bool,
    /// The window the popup opened over: where pastes go.
    target: Option<HWND>,
    /// The last clipboard change handled (Windows can report one twice).
    last_sequence: u32,
    started: bool,
    /// False for the debug harness: no tray, shortcut, clipboard watching or sign-in.
    live: bool,
    /// Harness: quit at this time.
    pub(crate) quit_at: Option<Instant>,
    /// Harness: open the popup at start, at this rect.
    pub(crate) open_at_start: Option<PixelRect>,
    /// Harness: print the popup's `WINDOW` line once it's shown.
    pub(crate) report_window: bool,
    /// Harness: the search to start with.
    pub(crate) start_query: Option<String>,
    /// Harness: save an image of the popup here, at `grab_at` (set once it's shown).
    pub(crate) grab_to: Option<PathBuf>,
    grab_at: Option<Instant>,
}

impl App {
    pub(crate) fn new(proxy: EventLoopProxy<ClipEvent>, store: Store, settings_path: PathBuf, live: bool) -> App {
        let settings = Settings::load(&settings_path);
        let window_proxy = proxy.clone();
        let message_window = instance::create_message_window(WINDOW_CLASS, "Clipmark", move |message| {
            let _ = window_proxy.send_event(match message {
                ShellMessage::HotKey(id) => ClipEvent::HotKey(id),
                ShellMessage::Link(_) | ShellMessage::AlreadyRunning => ClipEvent::AlreadyRunning,
                ShellMessage::ThemeChanged => ClipEvent::ThemeChanged,
                ShellMessage::ClipboardChanged => ClipEvent::ClipboardChanged,
            });
        });
        let hotkeys = HotKeys::new(message_window.hwnd());
        App {
            host: new_host(proxy.clone()),
            saved_settings: settings.clone(),
            shared: Shared::new(store, settings),
            settings_path,
            events: Vec::new(),
            proxy,
            message_window,
            hotkeys,
            shortcut_ok: false,
            tray: None,
            scheduler: Scheduler::new(),
            popup: None,
            popup_visible: false,
            target: None,
            last_sequence: 0,
            started: false,
            live,
            quit_at: None,
            open_at_start: None,
            report_window: false,
            start_query: None,
            grab_to: None,
            grab_at: None,
        }
    }

    fn start_up(&mut self) {
        self.started = true;
        self.host.warm_up();
        if self.live {
            let shortcut = self.shared.settings.shortcut;
            self.shortcut_ok = self.hotkeys.register_all([((), Some(shortcut.key()))]).is_empty();
            if !self.shortcut_ok {
                eprintln!("the shortcut {} is taken by another app", shortcut.display());
            }
            if let Err(e) = clipboard::add_listener(self.message_window.hwnd()) {
                eprintln!("{e}");
            }
            self.last_sequence = clipboard::sequence_number();
            match Tray::new(&self.menu_state(), registry::taskbar_is_light()) {
                Ok(tray) => self.tray = Some(tray),
                Err(e) => eprintln!("{e}"),
            }
            install_menu_handler(self.proxy.clone());
        }
        self.prune();
    }

    fn menu_state(&self) -> MenuState {
        MenuState {
            shortcut: self.shortcut_ok.then(|| self.shared.settings.shortcut.display()),
            paused: self.shared.settings.paused,
            launch_at_login: registry::run_value_exists_in(SOFTWARE, RUN_VALUE),
            clips: self.shared.clips.len(),
        }
    }

    fn update_tray(&mut self) {
        let state = self.menu_state();
        if let Some(tray) = &mut self.tray {
            tray.update(&state, registry::taskbar_is_light());
        }
    }

    fn prune(&mut self) {
        self.shared.store.prune(self.shared.settings.max_clips);
        self.reload();
    }

    /// Reads the list again and repaints the popup.
    fn reload(&mut self) {
        self.shared.reload();
        if let Some(id) = self.popup {
            self.host.request_repaint(id);
        }
    }

    fn process(&mut self, el: &ActiveEventLoop) {
        while !self.events.is_empty() {
            for event in std::mem::take(&mut self.events) {
                self.handle(event, el);
            }
        }
    }

    fn handle(&mut self, event: ClipEvent, el: &ActiveEventLoop) {
        match event {
            ClipEvent::Wake => {}
            ClipEvent::CloseWindow(id) => {
                self.host.close(id);
                if self.popup == Some(id) {
                    self.popup = None;
                    self.popup_visible = false;
                }
            }
            ClipEvent::Repaint(id) => self.host.request_repaint(id),
            ClipEvent::GpuLost(generation) => self.host.gpu_lost(generation),
            ClipEvent::HotKey(_) | ClipEvent::AlreadyRunning | ClipEvent::ShowPopup => {
                if self.popup_visible {
                    self.hide_popup(true);
                } else {
                    self.show_popup(el, None);
                }
            }
            ClipEvent::ThemeChanged => self.update_tray(),
            ClipEvent::ClipboardChanged => self.read_clipboard(1),
            ClipEvent::ReadAgain(attempt) => self.read_clipboard(attempt),
            ClipEvent::Menu(id) => match self.tray.as_ref().and_then(|t| t.action(&id)) {
                Some(TrayAction::Show) => self.show_popup(el, None),
                Some(TrayAction::TogglePause) => {
                    self.shared.settings.paused = !self.shared.settings.paused;
                    self.update_tray();
                }
                Some(TrayAction::Clear) => {
                    self.shared.store.clear_unpinned();
                    self.reload();
                    self.update_tray();
                }
                Some(TrayAction::ToggleLogin) => {
                    let on = !registry::run_value_exists_in(SOFTWARE, RUN_VALUE);
                    if let Ok(exe) = std::env::current_exe()
                        && let Err(e) = registry::set_run_value_in(SOFTWARE, RUN_VALUE, &exe, on)
                    {
                        eprintln!("couldn't change Start at Sign-in: {e}");
                    }
                    self.update_tray();
                }
                Some(TrayAction::OpenSettingsFile) => {
                    // Write the current settings first, so there's a file to open.
                    let _ = self.shared.settings.save(&self.settings_path);
                    let _ = std::process::Command::new("notepad.exe").arg(&self.settings_path).spawn();
                }
                Some(TrayAction::Quit) => self.events.push(ClipEvent::Quit),
                None => {}
            },
            ClipEvent::HidePopup { refocus } => self.hide_popup(refocus),
            ClipEvent::Paste { id, plain } => self.paste(id, plain),
            ClipEvent::SendPaste => {
                // Only into the app the popup opened over; otherwise the clip just stays on the clipboard.
                if let Some(target) = self.target
                    && input::foreground_window() == Some(target)
                {
                    input::send_paste();
                }
            }
            ClipEvent::SetPinned(id, pinned) => {
                self.shared.store.set_pinned(id, pinned);
                self.reload();
            }
            ClipEvent::Delete(id) => {
                self.shared.store.delete(id);
                self.reload();
                self.update_tray();
            }
            ClipEvent::Quit => el.exit(),
        }
    }

    fn read_clipboard(&mut self, attempt: u32) {
        if self.shared.settings.paused {
            return;
        }
        let sequence = clipboard::sequence_number();
        if attempt == 1 && sequence == self.last_sequence {
            return;
        }
        let max_bytes = self.shared.settings.max_image_mb as usize * 1024 * 1024;
        let snap = match clipboard::read(Some(OWN_MARKER), max_bytes) {
            Ok(snap) => snap,
            // Another app has the clipboard open: try again shortly.
            Err(_) if attempt < READ_ATTEMPTS => {
                self.scheduler.add(Instant::now() + READ_RETRY, ClipEvent::ReadAgain(attempt + 1));
                return;
            }
            Err(e) => {
                eprintln!("couldn't read the clipboard: {e}");
                return;
            }
        };
        self.last_sequence = sequence;
        let source = clipboard::owner_app().or_else(|| input::foreground_window().and_then(input::process_name)).unwrap_or_default();
        match decide(&snap, &source, &self.shared.settings) {
            Decision::Keep(clip) => match self.shared.store.add(&clip) {
                Ok(Added::New(_)) => {
                    self.prune();
                    self.update_tray();
                }
                Ok(Added::Again(_)) => self.reload(),
                Err(e) => eprintln!("couldn't keep the clip: {e}"),
            },
            Decision::Skip(_) => {}
        }
    }

    /// Opens the popup over the app in front: below its text cursor if it has one, else
    /// below the mouse pointer. `at` places it exactly (the harness).
    pub(crate) fn show_popup(&mut self, el: &ActiveEventLoop, at: Option<PixelRect>) {
        let popup_hwnd = self.popup.and_then(|id| self.host.winit(id)).and_then(hwnd_of);
        self.target = input::foreground_window().filter(|fg| Some(*fg) != popup_hwnd);
        let rect = at.unwrap_or_else(|| {
            let (x, y, below) = input::caret_position().unwrap_or_else(|| {
                let (x, y) = input::cursor_position();
                (x, y, y + 16)
            });
            let (area, scale) = input::work_area_at(x, y);
            let (w, h) = ((POPUP_SIZE.0 * scale).round() as i32, (POPUP_SIZE.1 * scale).round() as i32);
            let (left, top) = input::place_popup(x, y, below, w, h, area);
            PixelRect { x: left, y: top, w: w as u32, h: h as u32 }
        });
        match self.popup.filter(|id| self.host.is_open(*id)) {
            Some(id) => {
                if let Some(popup) = self.host.content_mut::<Popup>(id) {
                    popup.reset();
                }
                if let Some(window) = self.host.winit(id) {
                    window.set_outer_position(winit::dpi::PhysicalPosition::new(rect.x, rect.y));
                    let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(rect.w, rect.h));
                    window.set_visible(true);
                }
                if let Some(hwnd) = self.host.hwnd(id) {
                    input::bring_to_front(hwnd);
                }
                self.host.request_repaint(id);
            }
            None => {
                let spec = WindowSpec { title: "Clipmark".into(), rect, kind: WindowKind::Panel, focus: true };
                match self.host.open(el, spec, Box::new(Popup::new()), &mut self.shared, &mut self.events) {
                    Ok(id) => {
                        self.popup = Some(id);
                        if let Some(hwnd) = self.host.hwnd(id) {
                            input::bring_to_front(hwnd);
                        }
                    }
                    Err(e) => {
                        eprintln!("couldn't open the history: {e}");
                        return;
                    }
                }
            }
        }
        self.popup_visible = true;
    }

    fn hide_popup(&mut self, refocus: bool) {
        if !self.popup_visible {
            return;
        }
        self.popup_visible = false;
        if let Some(window) = self.popup.and_then(|id| self.host.winit(id)) {
            window.set_visible(false);
        }
        if refocus
            && let Some(target) = self.target.filter(|t| input::is_window(*t))
        {
            input::bring_to_front(target);
        }
    }

    fn paste(&mut self, id: i64, plain: bool) {
        let Some(clip) = self.shared.store.get(id) else { return };
        self.hide_popup(false);
        if let Err(e) = crate::paste::put_on_clipboard(&self.shared.store, &clip, plain) {
            eprintln!("couldn't paste: {e}");
            return;
        }
        self.shared.store.touch(id);
        self.reload();
        if let Some(target) = self.target.filter(|t| input::is_window(*t))
            && input::bring_to_front(target)
        {
            self.scheduler.add(Instant::now() + PASTE_DELAY, ClipEvent::SendPaste);
        }
    }

    fn after(&mut self, el: &ActiveEventLoop) {
        let due = self.scheduler.pop_due(Instant::now());
        self.events.extend(due);
        self.process(el);
        if self.shared.settings != self.saved_settings {
            self.saved_settings = self.shared.settings.clone();
            if self.live
                && let Err(e) = self.shared.settings.save(&self.settings_path)
            {
                eprintln!("couldn't save settings: {e}");
            }
        }
        self.host.repaint_due();
        if self.report_window
            && let Some(id) = self.popup
            && let Some(shown) = self.host.shown_after(id)
        {
            self.report_window = false;
            let r = self.host.outer_rect(id).unwrap_or_default();
            let hwnd = self.host.hwnd(id).map_or(0, |h| h.0 as isize);
            println!("WINDOW {},{},{},{} \"Clipmark\" SHOWN_MS {} HWND {hwnd}", r.x, r.y, r.w, r.h, shown.as_millis());
            if self.grab_to.is_some() {
                // A few frames later, once textures and the search are drawn.
                self.grab_at = Some(Instant::now() + Duration::from_millis(600));
            }
        }
        if let Some(at) = self.grab_at
            && Instant::now() >= at
        {
            self.grab_at = None;
            if let (Some(path), Some(hwnd)) = (self.grab_to.take(), self.popup.and_then(|id| self.host.hwnd(id))) {
                match drawer_win::grab::own_window(hwnd).and_then(|img| img.save(&path).map_err(|e| e.to_string())) {
                    Ok(()) => println!("GRABBED {}", path.display()),
                    Err(e) => println!("GRAB_FAILED {e}"),
                }
            }
        }
        let mut wake = [self.host.next_repaint(), self.scheduler.next(), self.grab_at].into_iter().flatten().min();
        if let Some(quit) = self.quit_at {
            if Instant::now() >= quit {
                el.exit();
            }
            wake = Some(wake.map_or(quit, |w| w.min(quit)));
        }
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

impl Drop for App {
    fn drop(&mut self) {
        clipboard::remove_listener(self.message_window.hwnd());
    }
}

/// Tray menu choices arrive on muda's own channel; forward them into the event loop.
fn install_menu_handler(proxy: EventLoopProxy<ClipEvent>) {
    tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: tray_icon::menu::MenuEvent| {
        let _ = proxy.send_event(ClipEvent::Menu(event.id));
    })));
}

impl ApplicationHandler<ClipEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            self.start_up();
            if let Some(rect) = self.open_at_start.take() {
                self.show_popup(el, Some(rect));
                if let (Some(query), Some(id)) = (self.start_query.take(), self.popup)
                    && let Some(popup) = self.host.content_mut::<Popup>(id)
                {
                    popup.set_query(&query);
                    self.host.request_repaint(id);
                }
            }
        }
        self.after(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.host.window_event(id, event, &mut self.shared, &mut self.events);
        self.after(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: ClipEvent) {
        self.events.push(event);
        self.after(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.after(el);
    }
}
