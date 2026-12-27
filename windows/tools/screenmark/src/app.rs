//! The app: choosing an area, the countdown, the recording, and the finished file's panel.
//!
//! 1. A shortcut (or the tray menu) opens the picker; the full-screen one skips it.
//! 2. The bar shows under the area with what to record. Record, Enter or the shortcut again
//!    starts the countdown, and the app that was in front gets the focus back.
//! 3. The recorder runs on a thread of its own (`recorder`). Any of the start shortcuts stops it.
//! 4. The file is finished on another thread, then its panel opens in the corner.
//!
//! Screenmark runs inside Drawer: Drawer owns the event loop, the tray icon (Screenmark adds its
//! items, `append_menu`) and the Settings window, and shows its messages (`take_messages`).

use crate::bar::{self, Bar};
use crate::camera::Camera;
use crate::clock::{self, SECOND, Timeline};
use crate::events::{Finished, RecEvent};
use crate::compressor::{Compressor, SIZE as COMPRESSOR_SIZE};
use crate::editor::{Editor, MIN_SIZE as EDITOR_MIN, SIZE as EDITOR_SIZE};
use crate::effects::Effects;
use crate::files;
use crate::frame::Frame;
use crate::host::{GpuPool, Host, Shared, Stage, WindowKind, WindowSpec, new_host};
use crate::panel::{Panel, SIZE as PANEL_SIZE};
use crate::picker::Picker;
use crate::reader::Frames;
use crate::pointer::{self, Seen};
use crate::recorder::{Options, Recording, unfinished};
use crate::settings::Settings;
use crate::sound::Source;
use crate::track::beside;
use crate::tracker::Tracker;
use crate::tray::{self, TrayAction};
use drawer_shell::screen::{self as screens, MonitorInfo};
use drawer_shell::tool::ToolRequest;
use drawer_shell::{PixelRect, Proxy, windows_list};
use drawer_win::clipboard::{self, Data};
use drawer_win::files::LocalTime;
use drawer_win::hotkeys::HotKeys;
use drawer_win::input;
use drawer_win::instance::{self, MessageWindow, ShellMessage};
use drawer_win::scheduler::Scheduler;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tray_icon::menu::{MenuId, Submenu};
use windows::Win32::Foundation::HWND;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::WindowId;

const WINDOW_CLASS: &str = "ScreenmarkMessageWindow";
/// How often the recorder is looked at while it runs.
const CHECK_EVERY: Duration = Duration::from_millis(500);

/// The shortcuts Screenmark registers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecKey {
    Area,
    Screen,
    Pause,
}

impl RecKey {
    pub const ALL: [RecKey; 3] = [RecKey::Area, RecKey::Screen, RecKey::Pause];
}

/// Something to tell the person: Drawer shows it as a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub title: String,
    pub detail: String,
}

/// One recording, from choosing its area to its file.
struct Session {
    number: u64,
    area: PixelRect,
    monitor: MonitorInfo,
    frame: Option<Frame>,
    bar: Option<WindowId>,
    recording: Option<Recording>,
    path: PathBuf,
    /// Rings and shortcuts, while recording, and what watches for them.
    effects: Option<(Effects, Option<pointer::Watcher>, Option<drawer_win::combos::Watcher>)>,
    camera: Option<Camera>,
    /// Notes what the pointer does, for the editor.
    tracker: Option<Tracker>,
}

pub struct App {
    pub(crate) host: Host,
    pub(crate) shared: Shared,
    settings_path: PathBuf,
    saved_settings: Settings,
    pub(crate) events: Vec<RecEvent>,
    proxy: Proxy<RecEvent>,
    /// Receives the shortcuts; kept alive while the app runs.
    _message_window: MessageWindow,
    hotkeys: HotKeys<RecKey>,
    unavailable: Vec<RecKey>,
    scheduler: Scheduler<RecEvent>,
    pickers: Vec<WindowId>,
    session: Option<Session>,
    sessions: u64,
    /// The window in front before Screenmark's own (an HWND).
    before: Option<isize>,
    panel: Option<(WindowId, PathBuf)>,
    /// Finishes the last file; quitting waits for it.
    saving: Option<std::thread::JoinHandle<()>>,
    /// The editor opened last (the harness looks at it), and whether a file is being chosen for one.
    editor: Option<WindowId>,
    /// The harness: open the editor playing, or ready to save a GIF.
    pub(crate) play_editor: bool,
    pub(crate) gif_editor: bool,
    pub(crate) compress_goal: Option<crate::compress::Goal>,
    choosing: bool,
    /// Finished recordings waiting for a panel.
    finished: Vec<Finished>,
    started: bool,
    /// False for the harness: no shortcuts, saving settings or recording.
    live: bool,
    /// The harness: record all the same, into the folder it was given.
    pub(crate) records: bool,
    /// The harness: the bar over the middle of the area, to see that it's not recorded.
    pub(crate) bar_inside: bool,
    /// The harness: kept open while it runs.
    pub(crate) backdrop: Option<drawer_shell::layered::LayeredWindow>,
    enabled: bool,
    shortcuts_paused: bool,
    menu_actions: HashMap<MenuId, TrayAction>,
    requests: Vec<ToolRequest>,
    messages: Vec<Message>,
    /// Harness.
    pub(crate) quit_at: Option<Instant>,
    pub(crate) show_at_start: Option<crate::debug::Show>,
    pub(crate) grab_to: Option<PathBuf>,
    grab_at: Option<Instant>,
}

impl App {
    /// Screenmark with its settings in this file. `live` is false for the harness.
    pub fn new(proxy: Proxy<RecEvent>, pool: GpuPool, settings_path: PathBuf, live: bool) -> App {
        let settings = Settings::load(&settings_path);
        let window_proxy = proxy.clone();
        let message_window = instance::create_message_window(WINDOW_CLASS, "Screenmark", move |message| {
            if let ShellMessage::HotKey(id) = message {
                let _ = window_proxy.send_event(RecEvent::HotKey(id));
            }
        });
        let hotkeys = HotKeys::new(message_window.hwnd());
        App {
            host: new_host(proxy.clone(), pool),
            proxy,
            saved_settings: settings.clone(),
            shared: Shared { settings, stage: Stage::Ready, timeline: None, stop_keys: None, compressing: Vec::new() },
            settings_path,
            events: Vec::new(),
            _message_window: message_window,
            hotkeys,
            unavailable: Vec::new(),
            scheduler: Scheduler::new(),
            pickers: Vec::new(),
            session: None,
            sessions: 0,
            before: None,
            panel: None,
            saving: None,
            editor: None,
            play_editor: false,
            gif_editor: false,
            compress_goal: None,
            choosing: false,
            finished: Vec::new(),
            started: false,
            live,
            records: live,
            bar_inside: false,
            backdrop: None,
            enabled: true,
            shortcuts_paused: false,
            menu_actions: HashMap::new(),
            requests: Vec::new(),
            messages: Vec::new(),
            quit_at: None,
            show_at_start: None,
            grab_to: None,
            grab_at: None,
        }
    }

    /// Screenmark with its real settings.
    pub fn open(proxy: Proxy<RecEvent>, pool: GpuPool) -> App {
        App::new(proxy, pool, Settings::path(), true)
    }

    /// Registers the shortcuts, and finishes recordings that were cut off. Call once, from the
    /// event loop.
    pub fn start(&mut self) {
        self.started = true;
        self.register_hotkeys();
        if self.live && self.enabled {
            self.rescue();
        }
    }

    // ---- what Drawer uses ----

    pub fn owns(&self, id: WindowId) -> bool {
        self.host.is_open(id)
    }

    pub fn window_event(&mut self, id: WindowId, event: WindowEvent) {
        self.host.window_event(id, event, &mut self.shared, &mut self.events);
    }

    pub fn push(&mut self, event: RecEvent) {
        self.events.push(event);
    }

    /// Fills Screenmark's submenu in Drawer's tray menu (nothing while it's off).
    pub fn append_menu(&mut self, menu: &Submenu) {
        if !self.enabled {
            self.menu_actions.clear();
            return;
        }
        let recording = self.recording();
        let keys = |action| match action {
            TrayAction::Area | TrayAction::Stop => self.keys(RecKey::Area),
            TrayAction::Screen => self.keys(RecKey::Screen),
            TrayAction::TogglePause => self.keys(RecKey::Pause),
            TrayAction::Edit | TrayAction::Compress | TrayAction::OpenFolder => None,
        };
        self.menu_actions = tray::append_menu(menu, tray::items(recording, keys));
    }

    /// While a recording runs, whether it's paused.
    pub fn recording(&self) -> Option<bool> {
        self.is_recording().then(|| self.shared.is_paused())
    }

    pub fn restyle(&self) {
        self.host.restyle();
    }

    pub fn take_requests(&mut self) -> Vec<ToolRequest> {
        std::mem::take(&mut self.requests)
    }

    pub fn take_messages(&mut self) -> Vec<Message> {
        std::mem::take(&mut self.messages)
    }

    /// Writes the settings now, for sync, which must know that they're kept.
    pub fn save_now(&self) -> std::io::Result<()> {
        if self.live {
            self.shared.settings.save(&self.settings_path)?;
        }
        Ok(())
    }

    pub fn settings(&self) -> &Settings {
        &self.shared.settings
    }

    /// Changes are saved at the next `update`. After changing a shortcut, call `shortcuts_changed`.
    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.shared.settings
    }

    /// Whether another app (or Windows) already has this shortcut.
    pub fn is_taken(&self, key: RecKey) -> bool {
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

    /// Switches Screenmark on or off (Drawer's Settings). A recording that's running is saved.
    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            self.enabled = on;
            if !on {
                self.close_pickers();
                if self.is_recording() { self.stop(false) } else { self.cancel() }
            }
            self.register_hotkeys();
        }
    }

    // ---- inside ----

    fn shortcut(&self, key: RecKey) -> Option<drawer_win::shortcut::Shortcut> {
        let s = &self.shared.settings;
        match key {
            RecKey::Area => s.area_shortcut,
            RecKey::Screen => s.screen_shortcut,
            RecKey::Pause => s.pause_shortcut,
        }
    }

    /// A shortcut's keys, if it works.
    fn keys(&self, key: RecKey) -> Option<String> {
        self.shortcut(key).filter(|_| self.hotkeys.registered(key)).map(|s| s.display())
    }

    fn register_hotkeys(&mut self) {
        if !self.live || !self.started {
            return;
        }
        if self.enabled && !self.shortcuts_paused {
            let wanted = RecKey::ALL.map(|k| (k, self.shortcut(k).map(|s| s.key())));
            self.unavailable = self.hotkeys.register_all(wanted);
        } else {
            self.hotkeys.unregister_all();
            if !self.enabled {
                self.unavailable.clear();
            }
        }
        self.shared.stop_keys = self.keys(RecKey::Area).or_else(|| self.keys(RecKey::Screen));
        self.requests.push(ToolRequest::MenuChanged);
    }

    fn save_if_changed(&mut self) {
        if self.shared.settings != self.saved_settings {
            self.saved_settings = self.shared.settings.clone();
            if self.live
                && let Err(e) = self.shared.settings.save(&self.settings_path)
            {
                self.tell("Couldn't save Screenmark's settings", e.to_string());
            }
        }
    }

    fn tell(&mut self, title: &str, detail: impl Into<String>) {
        let message = Message { title: title.into(), detail: detail.into() };
        if !self.live {
            println!("MESSAGE {message:?}");
        }
        self.messages.push(message);
    }

    fn is_recording(&self) -> bool {
        self.session.is_some() && self.shared.stage == Stage::Recording
    }

    fn handle(&mut self, event: RecEvent, el: &ActiveEventLoop) {
        match event {
            RecEvent::Wake => {}
            RecEvent::CloseWindow(id) => {
                self.host.close(id);
                self.panel = self.panel.take().filter(|(p, _)| *p != id);
            }
            RecEvent::Repaint(id) => self.host.request_repaint(id),
            RecEvent::GpuLost(generation) => self.host.gpu_lost(generation),
            RecEvent::HotKey(id) => match self.hotkeys.action_for(id).filter(|_| self.enabled) {
                Some(RecKey::Area) => self.start_or_stop(false, el),
                Some(RecKey::Screen) => self.start_or_stop(true, el),
                Some(RecKey::Pause) => self.toggle_pause(),
                None => {}
            },
            RecEvent::Menu(id) => match self.menu_actions.get(&id).copied() {
                Some(TrayAction::Area) => self.start_or_stop(false, el),
                Some(TrayAction::Screen) => self.start_or_stop(true, el),
                Some(TrayAction::TogglePause) => self.toggle_pause(),
                Some(TrayAction::Stop) => self.stop(false),
                Some(TrayAction::Edit) => self.choose_file(false),
                Some(TrayAction::Compress) => self.choose_file(true),
                Some(TrayAction::OpenFolder) => self.open_folder(),
                None => {}
            },
            // A recording that began meanwhile isn't stopped by asking for a new one.
            RecEvent::Begin { full_screen } => {
                if self.enabled && !self.is_recording() {
                    self.start_or_stop(full_screen, el);
                }
            }
            RecEvent::ChooseFile => self.choose_file(false),
            RecEvent::ChooseToCompress => self.choose_file(true),
            RecEvent::OpenFolder => self.open_folder(),
            RecEvent::Picked(area) => {
                self.close_pickers();
                match area {
                    Some(area) => self.choose(area, el),
                    None => self.give_focus_back(),
                }
            }
            RecEvent::ChangeArea => {
                self.cancel();
                self.pick(el);
            }
            RecEvent::Record => self.record(),
            RecEvent::Cancel => self.cancel(),
            RecEvent::TogglePause => self.toggle_pause(),
            RecEvent::Stop => self.stop(false),
            RecEvent::Discard => self.stop(true),
            RecEvent::Count => {
                if let Stage::Counting(left) = self.shared.stage {
                    if left > 1 { self.count(left - 1) } else { self.start_recorder() }
                }
            }
            RecEvent::Started { session, result } => self.recorder_started(session, result),
            RecEvent::Check => self.check(),
            RecEvent::Saved { report, result } => {
                self.close_session();
                if report.is_some_and(|r| r.late > r.written / 10) {
                    self.tell("The recording may not be smooth", "This PC couldn't keep up. Try 30 fps or a smaller area");
                }
                match result {
                    Ok(finished) => {
                        if !self.live {
                            println!("SAVED {:.2}s {}x{} {}", finished.seconds, finished.size.0, finished.size.1, finished.path.display());
                        }
                        self.finished.push(finished);
                    }
                    Err(e) if e.is_empty() => {}
                    Err(e) => self.tell("Couldn't save the recording", e),
                }
            }
            RecEvent::Rescued(Ok(finished)) => self.finished.push(finished),
            RecEvent::Rescued(Err(e)) => self.tell("Couldn't recover a recording", e),
            RecEvent::Pointer(seen) => self.pointer(seen),
            RecEvent::Shortcut(keys) => {
                // Not the ones that pause or stop the recording.
                let own = RecKey::ALL.iter().any(|k| self.shortcut(*k) == Some(keys));
                if let Some((effects, ..)) = self.effects().filter(|_| !own) {
                    effects.keys(keys);
                }
            }
            RecEvent::CameraPicture => {
                if let Some(camera) = self.camera() {
                    camera.arrived();
                }
            }
            RecEvent::CameraFailed(why) => {
                if self.camera().is_some() {
                    self.shared.settings.camera = false;
                    self.tell("The camera can't be used", why);
                }
            }
            RecEvent::MoveCamera => {
                if let Some(camera) = self.camera() {
                    camera.begin_move();
                }
            }
            RecEvent::ResizeCamera => {
                if let Some(camera) = self.camera() {
                    camera.resize();
                }
            }
            RecEvent::Copy => {
                if let Some((_, path)) = &self.panel {
                    match clipboard::write(&[Data::Files(std::slice::from_ref(path))]) {
                        Ok(()) => self.close_panel(),
                        Err(e) => self.tell("Couldn't copy the recording", e),
                    }
                }
            }
            RecEvent::ShowInFolder => self.with_panel("Couldn't show the recording", files::show_in_folder),
            RecEvent::Play => self.with_panel("Couldn't play the recording", files::open),
            RecEvent::Delete => {
                if let Some((_, path)) = &self.panel {
                    match files::recycle(path) {
                        Ok(()) => {
                            // What the pointer did in it is no use without it.
                            let notes = beside(path);
                            if notes.exists() {
                                let _ = files::recycle(&notes);
                            }
                            self.close_panel();
                        }
                        Err(e) => self.tell("Couldn't delete the recording", e),
                    }
                }
            }
            RecEvent::DragOut => {
                if let Some((id, path)) = &self.panel
                    && let Some(hwnd) = self.host.hwnd(*id)
                {
                    let result = drawer_win::drag::drag_file_out(hwnd, path);
                    drawer_win::drag::post_button_up(hwnd);
                    if let Err(e) = result {
                        self.tell("Couldn't drag the recording", e);
                    }
                }
            }
            RecEvent::ClosePanel => self.close_panel(),
            RecEvent::Edit => {
                if let Some((_, path)) = &self.panel {
                    let path = path.clone();
                    self.close_panel();
                    self.edit(path, el);
                }
            }
            RecEvent::EditFile(path) => {
                self.choosing = false;
                if let Some(path) = path {
                    self.edit(path, el);
                }
            }
            RecEvent::CompressFile(path) => {
                self.choosing = false;
                if let Some(path) = path {
                    self.compress(path, el);
                }
            }
            RecEvent::Compressed { window, result } => match result {
                Ok(finished) => {
                    if !self.live {
                        println!("COMPRESSED {} of {} bytes, {}x{} {}", finished.bytes, finished.was.unwrap_or(0), finished.size.0, finished.size.1, finished.path.display());
                    }
                    self.host.close(window);
                    self.open_panel(finished, el);
                }
                Err(e) => {
                    if let Some(compressor) = self.host.content_mut::<Compressor>(window) {
                        compressor.ended((e != crate::export::CANCELLED).then_some(e));
                        self.host.request_repaint(window);
                    }
                }
            },
            RecEvent::Exported { window, result } => {
                if self.host.is_open(window)
                    && let Some(editor) = self.host.content_mut::<Editor>(window)
                {
                    editor.exported();
                    self.host.request_repaint(window);
                }
                match result {
                    Ok(finished) => {
                        if !self.live {
                            println!("EXPORTED {:.2}s {}x{} {}", finished.seconds, finished.size.0, finished.size.1, finished.path.display());
                        }
                        self.open_panel(Finished { edited: true, ..finished }, el);
                    }
                    Err(e) if e == crate::export::CANCELLED => {}
                    Err(e) => self.tell("Couldn't save it", e),
                }
            }
        }
    }

    fn effects(&mut self) -> Option<&mut (Effects, Option<pointer::Watcher>, Option<drawer_win::combos::Watcher>)> {
        self.session.as_mut()?.effects.as_mut()
    }

    fn camera(&mut self) -> Option<&mut Camera> {
        self.session.as_mut()?.camera.as_mut()
    }

    fn pointer(&mut self, seen: Seen) {
        // Clicks on the bar aren't part of what's shown.
        let bar = self.session.as_ref().and_then(|s| s.bar).and_then(|id| self.host.outer_rect(id));
        let paused = self.shared.is_paused();
        let Some((effects, ..)) = self.effects() else { return };
        match seen {
            Seen::Down { x, y, .. } if !paused && !bar.is_some_and(|b| b.contains(x, y)) => effects.click(x, y),
            Seen::Up { .. } => effects.release(),
            _ => {}
        }
    }

    /// The camera is open while there's an area and it's wanted, so its bubble can be put in place
    /// before recording starts.
    fn update_camera(&mut self) {
        let wanted = self.shared.settings.camera && self.shared.stage != Stage::Saving;
        let picture = (!self.live).then(crate::debug::sample_face);
        let proxy = self.proxy.clone();
        let Some(session) = &mut self.session else { return };
        if wanted && session.camera.is_none() {
            session.camera = Some(Camera::show(session.area, session.monitor.scale, proxy, picture));
        } else if !wanted {
            session.camera = None;
        }
    }

    /// The start shortcuts: stop a recording that's running, hurry one along that isn't yet, or
    /// begin a new one.
    fn start_or_stop(&mut self, full_screen: bool, el: &ActiveEventLoop) {
        if self.session.is_some() {
            match self.shared.stage {
                Stage::Ready => self.record(),
                Stage::Counting(_) => self.start_recorder(),
                Stage::Recording => self.stop(false),
                Stage::Starting | Stage::Saving => {}
            }
        } else if full_screen {
            self.close_pickers();
            let monitors = screens::monitors();
            if let Some(m) = monitors.get(screens::monitor_under_cursor(&monitors)) {
                self.remember_window();
                self.choose(m.rect, el);
            }
        } else if self.pickers.is_empty() {
            self.pick(el);
        }
    }

    fn remember_window(&mut self) {
        self.before = input::foreground_window().map(|h| h.0 as isize);
    }

    fn give_focus_back(&mut self) {
        if let Some(hwnd) = self.before.take().map(|h| HWND(h as *mut _)).filter(|h| self.live && input::is_window(*h)) {
            input::bring_to_front(hwnd);
        }
    }

    fn pick(&mut self, el: &ActiveEventLoop) {
        self.remember_window();
        let shots = screens::capture_all();
        if shots.is_empty() {
            self.tell("Couldn't see the screen", "Windows gave no picture of it");
            return;
        }
        let windows = windows_list::visible_windows(std::process::id());
        let monitors: Vec<MonitorInfo> = shots.iter().map(|s| s.monitor.clone()).collect();
        let under = screens::monitor_under_cursor(&monitors);
        for (i, shot) in shots.into_iter().enumerate() {
            let rect = shot.monitor.rect;
            let rects = windows_list::rects_for_monitor(&windows, rect);
            self.open_picker(rect, Picker::new(rect, Arc::new(shot.image), rects), i == under, el);
        }
    }

    pub(crate) fn open_picker(&mut self, rect: PixelRect, picker: Picker, focus: bool, el: &ActiveEventLoop) {
        let spec = WindowSpec { title: "Screenmark selection".into(), rect, kind: WindowKind::Overlay, focus: focus && self.live };
        match self.host.open(el, spec, Box::new(picker), &mut self.shared, &mut self.events) {
            Ok(id) => self.pickers.push(id),
            Err(e) => self.tell("Couldn't choose an area", e),
        }
    }

    fn close_pickers(&mut self) {
        for id in std::mem::take(&mut self.pickers) {
            self.host.close(id);
        }
    }

    /// `area` is what to record: shows the marks around it and the bar.
    pub(crate) fn choose(&mut self, area: PixelRect, el: &ActiveEventLoop) {
        let monitors = screens::monitors();
        let (cx, cy) = (area.x + area.w as i32 / 2, area.y + area.h as i32 / 2);
        let Some(monitor) = monitors.iter().find(|m| m.rect.contains(cx, cy)).or(monitors.first()).cloned() else { return };
        self.close_panel();
        self.sessions += 1;
        self.shared.stage = Stage::Ready;
        self.shared.timeline = None;
        let full = area == monitor.rect;
        let frame = Frame::show(area, monitor.scale, full);
        let rect = self.bar_rect(area, &monitor);
        let spec = WindowSpec { title: "Screenmark".into(), rect, kind: WindowKind::Panel, focus: self.live };
        let bar = match self.host.open(el, spec, Box::new(Bar::default()), &mut self.shared, &mut self.events) {
            Ok(id) => Some(id),
            Err(e) => {
                self.tell("Couldn't show the recording bar", e);
                return;
            }
        };
        self.session = Some(Session { number: self.sessions, area, monitor, frame: Some(frame), bar, recording: None, path: PathBuf::new(), effects: None, camera: None, tracker: None });
    }

    fn bar_rect(&self, area: PixelRect, monitor: &MonitorInfo) -> PixelRect {
        let s = monitor.scale;
        let (w, h) = ((bar::width(self.shared.stage) * s).round() as i32, (bar::HEIGHT * s).round() as i32);
        let (cx, cy) = (area.x + area.w as i32 / 2, area.y + area.h as i32 / 2);
        let work = screens::rect_from(input::work_area_at(cx, cy).0);
        let (mut x, mut y) = bar::place(area, w, h, work, (28.0 * s) as i32);
        if self.bar_inside {
            (x, y) = (cx - w / 2, cy - h / 2);
        }
        PixelRect { x, y, w: w as u32, h: h as u32 }
    }

    pub(crate) fn set_stage(&mut self, stage: Stage) {
        self.shared.stage = stage;
        if let Some(session) = &self.session
            && let Some(bar) = session.bar
        {
            let rect = self.bar_rect(session.area, &session.monitor);
            if let Some(window) = self.host.winit(bar) {
                let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(rect.w, rect.h));
                window.set_outer_position(winit::dpi::PhysicalPosition::new(rect.x, rect.y));
            }
            self.host.request_repaint(bar);
        }
        self.requests.push(ToolRequest::MenuChanged);
    }

    fn record(&mut self) {
        if self.session.is_none() || self.shared.stage != Stage::Ready {
            return;
        }
        self.give_focus_back();
        match self.shared.settings.countdown {
            0 => self.start_recorder(),
            seconds => self.count(seconds),
        }
    }

    pub(crate) fn count(&mut self, seconds: u32) {
        self.set_stage(Stage::Counting(seconds));
        if let Some(frame) = self.session.as_mut().and_then(|s| s.frame.as_mut()) {
            frame.count(Some(seconds));
        }
        self.scheduler.clear();
        self.scheduler.add(Instant::now() + Duration::from_secs(1), RecEvent::Count);
    }

    fn start_recorder(&mut self) {
        self.scheduler.clear();
        if !self.records {
            return;
        }
        self.set_stage(Stage::Starting);
        let Some(session) = &mut self.session else { return };
        if let Some(frame) = &mut session.frame {
            frame.count(None);
        }
        let s = &self.shared.settings;
        session.path = files::new_path(&s.save_folder, LocalTime::now());
        let sources = [(s.computer_sound, Source::Computer), (s.microphone, Source::Microphone)];
        let options = Options {
            hiccup: None,
            stall: None,
            area: session.area,
            fps: s.fps,
            cursor: s.cursor && !s.polish,
            border: false,
            sources: sources.into_iter().filter(|(on, _)| *on).map(|(_, s)| s).collect(),
            hardware: true,
            path: session.path.clone(),
        };
        let (proxy, number, folder) = (self.proxy.clone(), session.number, s.save_folder.clone());
        std::thread::spawn(move || {
            let result = std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display())).and_then(|()| Recording::start(options));
            let _ = proxy.send_event(RecEvent::Started { session: number, result });
        });
    }

    fn recorder_started(&mut self, number: u64, result: Result<Recording, String>) {
        let current = self.session.as_mut().filter(|s| s.number == number && self.shared.stage == Stage::Starting);
        match (current, result) {
            (Some(session), Ok(recording)) => {
                let recording_start = recording.start;
                self.shared.timeline = Some(Timeline::new(recording_start));
                session.recording = Some(recording);
                if self.shared.settings.polish {
                    // The editor draws the pointer, rings and shortcuts, so none are on the screen now.
                    let own = [self.shared.settings.area_shortcut, self.shared.settings.screen_shortcut, self.shared.settings.pause_shortcut];
                    let start = recording_start;
                    session.tracker = Some(Tracker::start(session.area, session.monitor.scale, start, self.shared.settings.keys, own.into_iter().flatten().collect()));
                }
                let s = &self.shared.settings;
                let (to_pointer, to_keys) = (self.proxy.clone(), self.proxy.clone());
                let mouse = (s.clicks && !s.polish).then(|| {
                    pointer::watch(false, move |seen| {
                        let _ = to_pointer.send_event(RecEvent::Pointer(seen));
                    })
                });
                let keys = (s.keys && !s.polish).then(|| {
                    drawer_win::combos::watch(move |keys| {
                        let _ = to_keys.send_event(RecEvent::Shortcut(keys));
                    })
                });
                session.effects = Some((Effects::new(session.area, session.monitor.scale), mouse, keys.and_then(Result::ok)));
                self.set_stage(Stage::Recording);
                self.scheduler.add(Instant::now() + CHECK_EVERY, RecEvent::Check);
            }
            (Some(_), Err(e)) => {
                self.close_session();
                self.tell("Couldn't start recording", e);
            }
            // Cancelled while it was starting. The file's name is only known to the recorder.
            (None, Ok(recording)) => self.saving = Some(std::thread::spawn(move || throw_away(recording))),
            (None, Err(_)) => {}
        }
    }

    /// The recorder stops by itself when something fails (the disk is full, the screen is gone).
    fn check(&mut self) {
        if !self.is_recording() {
            return;
        }
        if self.session.as_ref().and_then(|s| s.recording.as_ref()).is_some_and(Recording::is_over) {
            self.stop(false);
        } else {
            self.scheduler.add(Instant::now() + CHECK_EVERY, RecEvent::Check);
        }
    }

    fn toggle_pause(&mut self) {
        let Some(recording) = self.session.as_ref().and_then(|s| s.recording.as_ref()).filter(|_| self.shared.stage == Stage::Recording) else { return };
        let Some(timeline) = &mut self.shared.timeline else { return };
        let tracker = self.session.as_ref().and_then(|s| s.tracker.as_ref());
        let now = clock::now();
        if timeline.is_paused() {
            recording.resume();
            timeline.resume(now);
            tracker.inspect(|t| t.resume(now));
        } else {
            recording.pause();
            timeline.pause(now);
            tracker.inspect(|t| t.pause(now));
        }
        self.set_stage(Stage::Recording);
    }

    /// Ends the recording and finishes its file on another thread. `discard`: deletes it instead.
    fn stop(&mut self, discard: bool) {
        let Some(session) = self.session.as_mut().filter(|_| self.shared.stage == Stage::Recording) else { return };
        let Some(recording) = session.recording.take() else { return };
        // The marks go now: the picture is over.
        session.frame = None;
        session.effects = None;
        let tracker = session.tracker.take();
        self.shared.timeline = None;
        let proxy = self.proxy.clone();
        self.saving = Some(std::thread::spawn(move || {
            if discard {
                throw_away(recording);
                let _ = proxy.send_event(RecEvent::Saved { report: None, result: Err(String::new()) });
                return;
            }
            let path = recording.path.clone();
            let (report, result) = match recording.stop() {
                Ok(report) => {
                    let noted = tracker.map_or(Ok(()), |t| t.finish().save(&path));
                    let result = noted.map_err(|e| format!("What the pointer did couldn't be saved: {e}")).and_then(|()| describe(&path, false));
                    (Some(report), result)
                }
                Err(e) => (None, Err(e)),
            };
            let _ = proxy.send_event(RecEvent::Saved { report, result });
        }));
        self.set_stage(Stage::Saving);
    }

    /// Gives up a recording that hasn't started.
    fn cancel(&mut self) {
        if self.session.is_some() && !matches!(self.shared.stage, Stage::Recording | Stage::Saving) {
            self.close_session();
            self.give_focus_back();
        }
    }

    fn close_session(&mut self) {
        self.scheduler.clear();
        if let Some(bar) = self.session.take().and_then(|s| s.bar) {
            self.host.close(bar);
        }
        self.shared.stage = Stage::Ready;
        self.shared.timeline = None;
        self.requests.push(ToolRequest::MenuChanged);
    }

    /// Finishes recordings that were cut off when Drawer or Windows stopped.
    fn rescue(&self) {
        let (folder, proxy) = (self.shared.settings.save_folder.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            for (part, path) in files::cut_off(&folder) {
                let finished = crate::mp4::copy(&part, &path, i64::MAX).map_err(|e| e.to_string()).and_then(|_| describe(&path, true));
                let result = match finished {
                    Ok(f) if f.seconds > 0.0 => {
                        let _ = std::fs::remove_file(&part);
                        Ok(f)
                    }
                    // Nothing in it could be read. It's left where it is, and not tried again.
                    other => {
                        let _ = std::fs::remove_file(&path);
                        let _ = std::fs::rename(&part, part.with_extension("mp4.damaged"));
                        let why = other.err().unwrap_or_else(|| "nothing was recorded".into());
                        Err(format!("One was cut off and can't be read ({why}): {}", part.display()))
                    }
                };
                let _ = proxy.send_event(RecEvent::Rescued(result));
            }
        });
    }

    /// Opens a recording in the editor.
    pub(crate) fn edit(&mut self, path: PathBuf, el: &ActiveEventLoop) {
        let editor = match Editor::open(path.clone(), self.proxy.clone()) {
            Ok(mut e) => {
                if !self.live {
                    e.play_first = self.play_editor;
                    if self.gif_editor {
                        e.kind = crate::editor::Kind::Gif;
                    }
                }
                e
            }
            Err(e) => {
                self.tell("Couldn't open the recording", e);
                return;
            }
        };
        let (rect, min_size) = in_the_middle(EDITOR_SIZE, EDITOR_MIN);
        let title = format!("Edit {}", path.file_name().unwrap_or_default().to_string_lossy());
        let spec = WindowSpec { title, rect, kind: WindowKind::Normal { min_size, resizable: true }, focus: self.live };
        match self.host.open(el, spec, Box::new(editor), &mut self.shared, &mut self.events) {
            Ok(id) => self.editor = Some(id),
            Err(e) => self.tell("Couldn't open the editor", e),
        }
    }

    /// Opens the window that makes a video smaller.
    pub(crate) fn compress(&mut self, path: PathBuf, el: &ActiveEventLoop) {
        let compressor = match Compressor::open(path, self.proxy.clone()) {
            Ok(mut c) => {
                if let Some(goal) = self.compress_goal {
                    c.goal = goal;
                }
                c.start_first = self.play_editor;
                c
            }
            Err(e) => {
                self.tell("Couldn't open the video", e);
                return;
            }
        };
        let (rect, min_size) = in_the_middle(COMPRESSOR_SIZE, COMPRESSOR_SIZE);
        let spec = WindowSpec { title: "Compress a Video".into(), rect, kind: WindowKind::Normal { min_size, resizable: false }, focus: self.live };
        match self.host.open(el, spec, Box::new(compressor), &mut self.shared, &mut self.events) {
            Ok(id) => self.editor = Some(id),
            Err(e) => self.tell("Couldn't open the window", e),
        }
    }

    fn open_folder(&mut self) {
        let folder = self.shared.settings.save_folder.clone();
        if let Err(e) = std::fs::create_dir_all(&folder).map_err(|e| e.to_string()).and_then(|()| files::open(&folder)) {
            self.tell("Couldn't open the recordings folder", e);
        }
    }

    /// Asks for a video to edit, or to make smaller.
    fn choose_file(&mut self, compress: bool) {
        if std::mem::replace(&mut self.choosing, true) {
            return;
        }
        let (folder, proxy) = (self.shared.settings.save_folder.clone(), self.proxy.clone());
        std::thread::spawn(move || {
            let (title, kinds): (_, &[&str]) = if compress { ("Compress a Video", &["mp4", "mov", "m4v"]) } else { ("Edit a Recording", &["mp4"]) };
            let dialog = rfd::AsyncFileDialog::new().set_title(title).set_directory(&folder).add_filter("Videos", kinds);
            let path = pollster::block_on(dialog.pick_file()).map(|f| f.path().to_path_buf());
            let _ = proxy.send_event(if compress { RecEvent::CompressFile(path) } else { RecEvent::EditFile(path) });
        });
    }

    pub(crate) fn open_panel(&mut self, finished: Finished, el: &ActiveEventLoop) {
        self.close_panel();
        let (x, y) = input::cursor_position();
        let (work, scale) = input::work_area_at(x, y);
        let (w, h, gap) = ((PANEL_SIZE.0 * scale).round(), (PANEL_SIZE.1 * scale).round(), (16.0 * scale) as i32);
        let rect = PixelRect { x: work.right - w as i32 - gap, y: work.bottom - h as i32 - gap, w: w as u32, h: h as u32 };
        let spec = WindowSpec { title: "Screenmark recording".into(), rect, kind: WindowKind::Panel, focus: false };
        let path = finished.path.clone();
        match self.host.open(el, spec, Box::new(Panel::new(finished)), &mut self.shared, &mut self.events) {
            Ok(id) => self.panel = Some((id, path)),
            Err(_) => self.tell("Recording saved", path.display().to_string()),
        }
    }

    fn close_panel(&mut self) {
        if let Some((id, _)) = self.panel.take() {
            self.host.close(id);
        }
    }

    fn with_panel(&mut self, failed: &str, act: impl Fn(&Path) -> Result<(), String>) {
        if let Some((_, path)) = &self.panel
            && let Err(e) = act(path)
        {
            self.tell(failed, e);
        }
    }

    /// Handles what's queued, and says when it wants to run again.
    pub fn update(&mut self, el: &ActiveEventLoop) -> Option<Instant> {
        let due = self.scheduler.pop_due(Instant::now());
        self.events.extend(due);
        while !self.events.is_empty() {
            for event in std::mem::take(&mut self.events) {
                self.handle(event, el);
            }
        }
        // One panel at a time: a recovered recording waits until the last one's is closed.
        if self.panel.is_none() && self.session.is_none() && !self.finished.is_empty() {
            let next = self.finished.remove(0);
            // One that was made to be polished has no pointer yet: it goes to the editor.
            if beside(&next.path).exists() && !next.rescued {
                self.edit(next.path, el);
            } else {
                self.open_panel(next, el);
            }
        }
        self.update_camera();
        let effects = self.effects().and_then(|(e, ..)| e.tick());
        self.save_if_changed();
        self.host.repaint_due();
        self.harness_checks();
        [effects, self.host.next_repaint(), self.scheduler.next(), self.grab_at, self.quit_at].into_iter().flatten().min()
    }

    /// The harness: does this `seconds` from now. `clear`ed with the timers, so `record` comes first.
    pub(crate) fn later(&mut self, seconds: f32, event: RecEvent) {
        let (proxy, wait) = (self.proxy.clone(), Duration::from_secs_f32(seconds));
        std::thread::spawn(move || {
            std::thread::sleep(wait);
            let _ = proxy.send_event(event);
        });
    }

    fn harness_checks(&mut self) {
        let window = self.pickers.first().copied().or(self.session.as_ref().and_then(|s| s.bar)).or(self.panel.as_ref().map(|p| p.0)).or(self.editor);
        if let (Some(id), true, None) = (window, self.grab_to.is_some(), self.grab_at)
            && self.host.shown_after(id).is_some()
        {
            let r = self.host.outer_rect(id).unwrap_or_default();
            println!("WINDOW {},{},{},{}", r.x, r.y, r.w, r.h);
            self.grab_at = Some(Instant::now() + Duration::from_millis(if self.play_editor { 3000 } else if self.gif_editor { 9000 } else { 500 }));
        }
        if self.grab_at.is_some_and(|at| Instant::now() >= at) {
            self.grab_at = None;
            if let (Some(path), Some(hwnd)) = (self.grab_to.take(), window.and_then(|id| self.host.hwnd(id))) {
                match drawer_win::grab::own_window(hwnd).and_then(|img| img.save(&path).map_err(|e| e.to_string())) {
                    Ok(()) => println!("GRABBED {}", path.display()),
                    Err(e) => println!("GRAB_FAILED {e}"),
                }
            }
        }
    }

    fn after(&mut self, el: &ActiveEventLoop) {
        let wake = self.update(el);
        if self.quit_at.is_some_and(|t| Instant::now() >= t) {
            el.exit();
            el.set_control_flow(ControlFlow::Poll);
            return;
        }
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// Quitting Drawer while recording keeps the recording.
impl Drop for App {
    fn drop(&mut self) {
        if let Some(recording) = self.session.as_mut().and_then(|s| s.recording.take()) {
            let _ = recording.stop();
        }
        if let Some(saving) = self.saving.take() {
            let _ = saving.join();
        }
        let compressing = std::mem::take(&mut self.shared.compressing);
        compressing.iter().for_each(|(progress, _)| progress.cancelled.store(true, std::sync::atomic::Ordering::Relaxed));
        for (_, thread) in compressing {
            let _ = thread.join();
        }
    }
}

/// Where a window of this size goes on the screen the pointer is on, and its smallest size there.
fn in_the_middle(size: (f32, f32), min: (f32, f32)) -> (PixelRect, (u32, u32)) {
    let (x, y) = input::cursor_position();
    let (work, scale) = input::work_area_at(x, y);
    let (ww, wh) = (work.right - work.left, work.bottom - work.top);
    let fit = |(w, h): (f32, f32)| (((w * scale) as i32).min(ww) as u32, ((h * scale) as i32).min(wh - (32.0 * scale) as i32) as u32);
    let (w, h) = fit(size);
    (PixelRect { x: work.left + (ww - w as i32) / 2, y: work.top + ((wh - h as i32) / 2 - (16.0 * scale) as i32).max(0), w, h }, fit(min))
}

/// Stops a recording and deletes its file. Takes a moment.
fn throw_away(recording: Recording) {
    let path = recording.path.clone();
    let saved = recording.stop().is_ok();
    let _ = std::fs::remove_file(if saved { path } else { unfinished(&path) });
}

/// What the panel shows of a file.
pub(crate) fn describe(path: &Path, rescued: bool) -> Result<Finished, String> {
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    if crate::panel::is_gif(path) {
        return describe_gif(path, bytes);
    }
    let (large, small) = ((u32::MAX, u32::MAX), (640, 640));
    let mut frames = Frames::open(path, small).map_err(|e| e.to_string())?;
    let size = Frames::open(path, large).map(|f| f.size).unwrap_or(frames.size);
    let seconds = frames.length as f64 / SECOND as f64;
    Ok(Finished { path: path.into(), seconds, size, bytes, picture: frames.at(0).ok().flatten(), rescued, edited: false, was: None })
}

fn describe_gif(path: &Path, bytes: u64) -> Result<Finished, String> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut gif = options.read_info(std::io::BufReader::new(std::fs::File::open(path).map_err(|e| e.to_string())?)).map_err(|e| e.to_string())?;
    let size = (gif.width() as u32, gif.height() as u32);
    // The first frame is a whole picture.
    let first = gif.read_next_frame().map_err(|e| e.to_string())?.ok_or("it's empty")?;
    let (picture, mut time) = (image::RgbaImage::from_raw(size.0, size.1, first.buffer.to_vec()), first.delay as u64);
    while let Some(frame) = gif.next_frame_info().map_err(|e| e.to_string())? {
        time += frame.delay as u64;
    }
    Ok(Finished { path: path.into(), seconds: time as f64 / 100.0, size, bytes, picture, rescued: false, edited: true, was: None })
}

/// Only the harness runs Screenmark on its own; Drawer calls the same methods itself.
impl ApplicationHandler<RecEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            self.start();
            if let Some(show) = self.show_at_start.take() {
                crate::debug::show(self, show, el);
            }
        }
        self.after(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        App::window_event(self, id, event);
        self.after(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: RecEvent) {
        self.events.push(event);
        self.after(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.after(el);
    }
}
