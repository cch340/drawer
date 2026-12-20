//! The app: the keyboard watcher, expanding what it finds, and the Snippets window.
//!
//! - While on and not paused, a thread watches the keyboard (`engine`). When the last
//!   characters typed are an abbreviation, it holds the last key back and sends `Expand`.
//! - `Expand` checks the focus is still there and isn't a password field, deletes the
//!   abbreviation with Backspace and types the text. Text with line breaks, or long text, is
//!   pasted instead (Enter would send a chat message), and the clipboard is put back after.
//!
//! Typemark runs inside Drawer: Drawer owns the event loop, the tray icon (Typemark adds its
//! items, `append_menu`) and the Settings window, and passes Typemark its events.

use crate::engine::{self, Rules};
use crate::events::{Pending, TypeEvent};
use crate::host::{GpuPool, Host, Shared, WindowKind, WindowSpec, new_host};
use crate::library::Library;
use crate::manager::{MIN_SIZE as MANAGER_MIN, SIZE as MANAGER_SIZE, SnippetsWindow};
use crate::matcher::{apply_case, entries};
use crate::render::{Formats, render};
use crate::settings::Settings;
use crate::tray::TrayAction;
use drawer_shell::{PixelRect, Proxy};
use drawer_shell::tool::ToolRequest;
use drawer_win::clipboard::{self, Data, HTML_FORMAT, RTF_FORMAT};
use drawer_win::hotkeys::HotKeys;
use drawer_win::instance::{self, MessageWindow, ShellMessage};
use drawer_win::scheduler::Scheduler;
use drawer_win::typing::{self, Watcher};
use drawer_win::{files::LocalTime, input};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::menu::{Menu, MenuId};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::WindowId;

const WINDOW_CLASS: &str = "TypemarkMessageWindow";
/// Text with more characters than this is pasted rather than typed.
const TYPE_AT_MOST: usize = 200;
/// How long the app gets to read a pasted snippet before the clipboard is put back.
const RESTORE_AFTER: Duration = Duration::from_millis(600);
/// Snippets being edited are saved this long after the last change.
const SAVE_AFTER: Duration = Duration::from_millis(600);
const VK_BACK: u16 = 0x08;
const VK_LEFT: u16 = 0x25;
const VK_RETURN: u16 = 0x0D;
const VK_TAB: u16 = 0x09;

/// The shortcuts Typemark registers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TypeKey {
    Pause,
}

pub struct App {
    pub(crate) host: Host,
    pub(crate) shared: Shared,
    settings_path: PathBuf,
    library_path: PathBuf,
    saved_settings: Settings,
    saved_library: Library,
    /// The library as last given to the watcher.
    seen_library: Library,
    /// When the library last changed without being saved.
    library_changed: Option<Instant>,
    pub(crate) events: Vec<TypeEvent>,
    proxy: Proxy<TypeEvent>,
    /// Receives the shortcut; kept alive while the app runs.
    _message_window: MessageWindow,
    hotkeys: HotKeys<TypeKey>,
    unavailable: Vec<TypeKey>,
    scheduler: Scheduler<TypeEvent>,
    /// What the watcher matches against.
    rules: Arc<Mutex<Rules>>,
    watcher: Option<Watcher>,
    /// Why the watcher couldn't start, for Settings.
    watch_error: Option<String>,
    /// What was on the clipboard before a snippet was pasted.
    saved_clipboard: Option<clipboard::Snapshot>,
    pub(crate) manager: Option<WindowId>,
    started: bool,
    /// False for the harness: no keyboard watching, shortcut or saving.
    live: bool,
    enabled: bool,
    shortcuts_paused: bool,
    menu_actions: HashMap<MenuId, TrayAction>,
    requests: Vec<ToolRequest>,
    /// Harness: quit at this time.
    pub(crate) quit_at: Option<Instant>,
    /// Harness: open the Snippets window at start, at this rect, with this snippet chosen.
    pub(crate) open_at_start: Option<(PixelRect, Option<String>)>,
    /// Harness: save an image of the Snippets window here, once it's shown.
    pub(crate) grab_to: Option<PathBuf>,
    grab_at: Option<Instant>,
    pub(crate) report_window: bool,
}

impl App {
    /// Typemark with its settings and snippets in these files. `live` is false for the harness.
    pub fn new(proxy: Proxy<TypeEvent>, pool: GpuPool, settings_path: PathBuf, library_path: PathBuf, live: bool) -> App {
        let settings = Settings::load(&settings_path);
        let library = Library::load(&library_path);
        let window_proxy = proxy.clone();
        let message_window = instance::create_message_window(WINDOW_CLASS, "Typemark", move |message| {
            if let ShellMessage::HotKey(id) = message {
                let _ = window_proxy.send_event(TypeEvent::HotKey(id));
            }
        });
        let hotkeys = HotKeys::new(message_window.hwnd());
        let mut app = App {
            host: new_host(proxy.clone(), pool),
            proxy,
            saved_settings: settings.clone(),
            saved_library: library.clone(),
            seen_library: library.clone(),
            library_changed: None,
            shared: Shared { library, settings, formats: if live { Formats::from_windows() } else { Formats::default() } },
            settings_path,
            library_path,
            events: Vec::new(),
            _message_window: message_window,
            hotkeys,
            unavailable: Vec::new(),
            scheduler: Scheduler::new(),
            rules: Arc::new(Mutex::new(Rules::default())),
            watcher: None,
            watch_error: None,
            saved_clipboard: None,
            manager: None,
            started: false,
            live,
            enabled: true,
            shortcuts_paused: false,
            menu_actions: HashMap::new(),
            requests: Vec::new(),
            quit_at: None,
            open_at_start: None,
            grab_to: None,
            grab_at: None,
            report_window: false,
        };
        app.update_rules();
        app
    }

    /// Typemark with its real settings and snippets.
    pub fn open(proxy: Proxy<TypeEvent>, pool: GpuPool) -> App {
        App::new(proxy, pool, Settings::path(false), Library::path(false), true)
    }

    /// Starts watching the keyboard and registers the shortcut. Call once, from the event loop.
    pub fn start(&mut self) {
        self.started = true;
        self.apply_enabled();
    }

    // ---- what Drawer uses ----

    pub fn owns(&self, id: WindowId) -> bool {
        self.host.is_open(id)
    }

    pub fn window_event(&mut self, id: WindowId, event: WindowEvent) {
        self.host.window_event(id, event, &mut self.shared, &mut self.events);
    }

    pub fn push(&mut self, event: TypeEvent) {
        self.events.push(event);
    }

    /// Appends Typemark's items to Drawer's tray menu (nothing while it's off).
    pub fn append_menu(&mut self, menu: &Menu) {
        if !self.enabled {
            self.menu_actions.clear();
            return;
        }
        let shortcut = self.shared.settings.pause_shortcut.filter(|_| self.hotkeys.registered(TypeKey::Pause)).map(|s| s.display());
        self.menu_actions = crate::tray::append_menu(menu, self.shared.settings.paused, shortcut);
    }

    pub fn restyle(&self) {
        self.host.restyle();
    }

    pub fn take_requests(&mut self) -> Vec<ToolRequest> {
        std::mem::take(&mut self.requests)
    }

    pub fn settings(&self) -> &Settings {
        &self.shared.settings
    }

    /// Changes are saved, and take effect, at the next `update`. After changing the shortcut,
    /// call `shortcuts_changed`.
    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.shared.settings
    }

    pub fn library(&self) -> &Library {
        &self.shared.library
    }

    /// Whether another app (or Windows) already has the pause shortcut.
    pub fn is_taken(&self, key: TypeKey) -> bool {
        self.unavailable.contains(&key)
    }

    pub fn pause_shortcuts(&mut self, paused: bool) {
        self.shortcuts_paused = paused;
        self.register_hotkeys();
    }

    pub fn shortcuts_changed(&mut self) {
        self.save_if_changed();
        self.register_hotkeys();
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Switches Typemark on or off (Drawer's Settings). Off, the keyboard isn't watched and
    /// there's no shortcut or menu item. The snippets are kept.
    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            self.enabled = on;
            if !on && let Some(id) = self.manager.take() {
                self.host.close(id);
            }
            self.apply_enabled();
        }
    }

    /// Opens the Snippets window, or brings it forward.
    pub fn open_snippets(&mut self, el: &ActiveEventLoop) {
        self.open_manager(el, None, None);
    }

    // ---- inside ----

    /// Watches the keyboard while on and not paused; registers the shortcut while on.
    fn apply_enabled(&mut self) {
        if !self.live || !self.started {
            return;
        }
        let watch = self.enabled && !self.shared.settings.paused;
        if watch && self.watcher.is_none() {
            match engine::start(self.rules.clone(), self.proxy.clone()) {
                Ok(w) => {
                    self.watcher = Some(w);
                    self.watch_error = None;
                    let n = self.rules.lock().map_or(0, |r| r.entries.len());
                    self.log(format_args!("watching the keyboard, {n} snippets can expand"));
                }
                Err(e) => {
                    self.log(format_args!("couldn't watch the keyboard: {e}"));
                    self.watch_error = Some(e);
                }
            }
        } else if !watch && self.watcher.is_some() {
            // Dropping it removes the hooks.
            self.watcher = None;
            self.log(format_args!("stopped watching the keyboard ({})", if self.enabled { "paused" } else { "Typemark is off" }));
        }
        self.register_hotkeys();
    }

    fn register_hotkeys(&mut self) {
        if !self.live || !self.started {
            return;
        }
        if self.enabled && !self.shortcuts_paused {
            let wanted = [(TypeKey::Pause, self.shared.settings.pause_shortcut.map(|s| s.key()))];
            self.unavailable = self.hotkeys.register_all(wanted);
        } else {
            self.hotkeys.unregister_all();
            if !self.enabled {
                self.unavailable.clear();
            }
        }
        self.requests.push(ToolRequest::MenuChanged);
    }

    /// Gives the watcher the snippets and settings as they are now.
    fn update_rules(&mut self) {
        let rules = Rules {
            entries: entries(&self.shared.library, &self.shared.settings),
            excluded: self.shared.settings.excluded_apps.iter().map(|a| a.to_lowercase()).collect(),
            own_app: own_app(),
        };
        if let Ok(mut r) = self.rules.lock() {
            *r = rules;
        }
    }

    fn toggle_pause(&mut self) {
        self.shared.settings.paused = !self.shared.settings.paused;
        self.save_if_changed();
    }

    fn handle(&mut self, event: TypeEvent, el: &ActiveEventLoop) {
        match event {
            TypeEvent::Wake => {}
            TypeEvent::CloseWindow(id) => {
                self.host.close(id);
                if self.manager == Some(id) {
                    self.manager = None;
                    self.save_library();
                }
            }
            TypeEvent::Repaint(id) => self.host.request_repaint(id),
            TypeEvent::GpuLost(generation) => self.host.gpu_lost(generation),
            TypeEvent::HotKey(id) => {
                if self.enabled && self.hotkeys.action_for(id) == Some(TypeKey::Pause) {
                    self.toggle_pause();
                }
            }
            TypeEvent::Menu(id) => match self.menu_actions.get(&id).copied() {
                Some(TrayAction::Snippets) => self.open_manager(el, None, None),
                Some(TrayAction::TogglePause) => self.toggle_pause(),
                None => {}
            },
            TypeEvent::Expand(pending) => self.expand(pending),
            TypeEvent::TypingIn { app, chars, resets } => {
                let here = if app == own_app() {
                    "every snippet applies (Drawer's own window)".to_string()
                } else if self.shared.settings.excludes(&app) {
                    "excluded in Settings".to_string()
                } else {
                    let n = self.rules.lock().map_or(0, |r| r.entries.iter().filter(|e| e.only_in.is_empty() || e.only_in.contains(&app)).count());
                    format!("{n} snippets apply")
                };
                self.log(format_args!("typing in {app:?}: {here}; {chars} characters and {resets} resets since the last line"));
            }
            TypeEvent::RestoreClipboard => self.restore_clipboard(),
            TypeEvent::OpenSnippets => self.open_manager(el, None, None),
        }
    }

    /// Replaces the abbreviation just typed with its snippet's text.
    fn expand(&mut self, pending: Pending) {
        let retype = |ch: char| match ch {
            '\n' => typing::press(VK_RETURN, 1),
            '\t' => typing::press(VK_TAB, 1),
            _ => typing::type_text(&ch.to_string()),
        };
        let name = self.shared.library.snippet(pending.found.snippet).map_or(String::new(), |s| s.abbreviation.clone());
        // Focus moved on in the meantime: the held key went nowhere, so there's nothing to fix.
        if input::foreground_window().map(|h| h.0 as isize) != Some(pending.window) {
            self.log(format_args!("found {name:?}, not expanded: another window has the focus now"));
            return;
        }
        let password = drawer_win::focus::focus_is_password();
        let snippet = self.shared.library.snippet(pending.found.snippet).cloned();
        let Some(snippet) = snippet.filter(|_| self.enabled && !self.shared.settings.paused && !password) else {
            let why = if password { "a password field" } else { "paused, off, or the snippet is gone" };
            self.log(format_args!("found {name:?}, not expanded: {why}"));
            retype(pending.held.0);
            return;
        };
        let rendered = render(&snippet.text, &LocalTime::now(), &self.shared.formats, &mut || clipboard::read(None, 0).ok().and_then(|s| s.text));
        let text = apply_case(&rendered.text, pending.found.case);
        // Right away, the held key was the abbreviation's last character: it never arrived.
        let typed = pending.found.chars - usize::from(pending.found.separator.is_none());
        let deleted = typing::press(VK_BACK, typed);
        let paste = text.contains('\n') || text.chars().count() > TYPE_AT_MOST;
        let how = if paste && self.paste(&text) {
            "pasted".to_string()
        } else {
            let ok = typing::type_text(&text);
            format!("typed {} characters{}", text.chars().count(), if ok { "" } else { ", but Windows refused the keys" })
        };
        self.log(format_args!("expanded {name:?}: deleted {typed}{}, {how}", if deleted { "" } else { " (Windows refused the keys)" }));
        // The space or punctuation that ended the abbreviation goes after the text.
        let mut back = rendered.cursor_back;
        if let Some(separator) = pending.found.separator {
            retype(separator);
            if back > 0 {
                back += 1;
            }
        }
        if back > 0 {
            typing::press(VK_LEFT, back);
        }
    }

    /// Notes what Typemark did in `typemark.log` next to the snippets: which app keys went to,
    /// which abbreviations were found and what became of them. Never what was typed. The log
    /// restarts past 256 KB.
    fn log(&self, line: std::fmt::Arguments) {
        if !self.live {
            return;
        }
        use std::io::Write;
        let path = self.library_path.with_file_name("typemark.log");
        let start_over = std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024);
        let file = std::fs::OpenOptions::new().create(true).write(true).append(!start_over).truncate(start_over).open(&path);
        if let Ok(mut file) = file {
            let t = LocalTime::now();
            let _ = writeln!(file, "{:02}:{:02}:{:02} {line}", t.hour, t.minute, t.second);
        }
    }

    /// What Settings says about the keyboard watcher.
    pub fn status(&self) -> String {
        if !self.enabled {
            "Typemark is off".into()
        } else if self.shared.settings.paused {
            "Paused: the keyboard isn't watched".into()
        } else if let Some(e) = &self.watch_error {
            format!("Not working: {e}")
        } else if self.watcher.is_some() || !self.live {
            "On: watching the keyboard for abbreviations".into()
        } else {
            "Starting…".into()
        }
    }

    /// Pastes `text`, keeping what was on the clipboard to put back after. False if the
    /// clipboard couldn't be used (the text is typed instead).
    fn paste(&mut self, text: &str) -> bool {
        let saved = match clipboard::read(None, 64 * 1024 * 1024) {
            Ok(snapshot) => snapshot,
            Err(_) => return false,
        };
        if clipboard::write(&[Data::Text(text), Data::Marker(crate::CLIPMARK_MARKER)]).is_err() {
            return false;
        }
        input::send_paste();
        // A second paste before the first was put back keeps the first one's saved copy.
        self.saved_clipboard.get_or_insert(saved);
        self.scheduler.add(Instant::now() + RESTORE_AFTER, TypeEvent::RestoreClipboard);
        true
    }

    /// Puts back what was on the clipboard before a snippet was pasted.
    fn restore_clipboard(&mut self) {
        let Some(saved) = self.saved_clipboard.take() else { return };
        let image = saved.image();
        let mut items = Vec::new();
        if let Some(text) = &saved.text {
            items.push(Data::Text(text));
        }
        if let Some(html) = &saved.html {
            items.push(Data::Named(HTML_FORMAT, html));
        }
        if let Some(rtf) = &saved.rtf {
            items.push(Data::Named(RTF_FORMAT, rtf));
        }
        if !saved.files.is_empty() {
            items.push(Data::Files(&saved.files));
        }
        if let Some(image) = &image {
            items.push(Data::Image(image, 1.0));
        }
        if items.is_empty() {
            return;
        }
        items.push(Data::Marker(crate::CLIPMARK_MARKER));
        if let Err(e) = clipboard::write(&items) {
            eprintln!("couldn't put the clipboard back: {e}");
        }
    }

    fn open_manager(&mut self, el: &ActiveEventLoop, at: Option<PixelRect>, select: Option<String>) {
        if !self.enabled {
            return;
        }
        if let Some(id) = self.manager.filter(|id| self.host.is_open(*id)) {
            if let Some(w) = self.host.winit(id) {
                w.set_minimized(false);
                w.focus_window();
            }
            if let Some(hwnd) = self.host.hwnd(id) {
                input::bring_to_front(hwnd);
            }
            return;
        }
        let rect = at.unwrap_or_else(|| {
            let (x, y) = input::cursor_position();
            let (area, scale) = input::work_area_at(x, y);
            let w = ((MANAGER_SIZE.0 * scale).round() as i32).min(area.right - area.left);
            let h = ((MANAGER_SIZE.1 * scale).round() as i32).min(area.bottom - area.top);
            PixelRect { x: area.left + (area.right - area.left - w) / 2, y: area.top + ((area.bottom - area.top - h) / 2).max(0), w: w as u32, h: h as u32 }
        });
        let (_, scale) = input::work_area_at(rect.x, rect.y);
        let min = ((MANAGER_MIN.0 * scale) as u32, (MANAGER_MIN.1 * scale) as u32);
        let spec = WindowSpec { title: "Typemark Snippets".into(), rect, kind: WindowKind::Normal { min_size: min, resizable: true }, focus: self.live };
        let mut content = SnippetsWindow::new();
        if let Some(abbreviation) = select {
            content.select_abbreviation(&self.shared.library, &abbreviation);
        }
        match self.host.open(el, spec, Box::new(content), &mut self.shared, &mut self.events) {
            Ok(id) => self.manager = Some(id),
            Err(e) => eprintln!("couldn't open the Snippets window: {e}"),
        }
    }

    fn save_library(&mut self) {
        if self.shared.library == self.saved_library {
            return;
        }
        self.saved_library = self.shared.library.clone();
        self.library_changed = None;
        if self.live
            && let Err(e) = self.shared.library.save(&self.library_path)
        {
            eprintln!("couldn't save the snippets: {e}");
        }
    }

    /// Saves changed settings (and applies them); notes changed snippets, saved a moment later.
    fn save_if_changed(&mut self) {
        // The rules follow every change; the file is written once typing stops.
        if self.shared.library != self.seen_library {
            self.seen_library = self.shared.library.clone();
            self.library_changed = Some(Instant::now());
            self.update_rules();
        }
        if self.library_changed.is_some_and(|t| t.elapsed() >= SAVE_AFTER) {
            self.save_library();
        }
        if self.shared.settings == self.saved_settings {
            return;
        }
        let before = std::mem::replace(&mut self.saved_settings, self.shared.settings.clone());
        self.update_rules();
        if before.paused != self.shared.settings.paused {
            self.apply_enabled();
            self.requests.push(ToolRequest::MenuChanged);
        }
        if self.live
            && let Err(e) = self.shared.settings.save(&self.settings_path)
        {
            eprintln!("couldn't save Typemark's settings: {e}");
        }
    }

    /// Handles what's queued and timers that are due, saves changes, and repaints windows that
    /// asked. Returns when it wants to run again.
    pub fn update(&mut self, el: &ActiveEventLoop) -> Option<Instant> {
        let due = self.scheduler.pop_due(Instant::now());
        self.events.extend(due);
        while !self.events.is_empty() {
            for event in std::mem::take(&mut self.events) {
                self.handle(event, el);
            }
        }
        self.save_if_changed();
        self.host.repaint_due();
        self.harness_checks();
        let save_at = self.library_changed.map(|t| t + SAVE_AFTER);
        let mut wake = [self.host.next_repaint(), self.scheduler.next(), save_at, self.grab_at].into_iter().flatten().min();
        if let Some(quit) = self.quit_at {
            if Instant::now() >= quit {
                el.exit();
            }
            wake = Some(wake.map_or(quit, |w| w.min(quit)));
        }
        wake
    }

    fn harness_checks(&mut self) {
        if self.report_window
            && let Some(id) = self.manager
            && let Some(shown) = self.host.shown_after(id)
        {
            self.report_window = false;
            let r = self.host.outer_rect(id).unwrap_or_default();
            let hwnd = self.host.hwnd(id).map_or(0, |h| h.0 as isize);
            println!("WINDOW {},{},{},{} \"Typemark Snippets\" SHOWN_MS {} HWND {hwnd}", r.x, r.y, r.w, r.h, shown.as_millis());
            if self.grab_to.is_some() {
                self.grab_at = Some(Instant::now() + Duration::from_millis(600));
            }
        }
        if let Some(at) = self.grab_at
            && Instant::now() >= at
        {
            self.grab_at = None;
            if let (Some(path), Some(hwnd)) = (self.grab_to.take(), self.manager.and_then(|id| self.host.hwnd(id))) {
                match drawer_win::grab::own_window(hwnd).and_then(|img| img.save(&path).map_err(|e| e.to_string())) {
                    Ok(()) => println!("GRABBED {}", path.display()),
                    Err(e) => println!("GRAB_FAILED {e}"),
                }
            }
        }
    }

    fn after(&mut self, el: &ActiveEventLoop) {
        let wake = self.update(el);
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// This program's file name, lowercase (`drawer.exe`).
fn own_app() -> String {
    std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase())).unwrap_or_default()
}

impl Drop for App {
    fn drop(&mut self) {
        // Whatever was typed into the Snippets window last.
        self.save_library();
    }
}

/// Only the harness runs `App` on a loop of its own; in Drawer, Drawer's loop calls it.
impl ApplicationHandler<TypeEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            self.start();
            if let Some((rect, select)) = self.open_at_start.take() {
                self.open_manager(el, Some(rect), select);
            }
        }
        self.after(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        App::window_event(self, id, event);
        self.after(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: TypeEvent) {
        self.events.push(event);
        self.after(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.after(el);
    }
}
