//! The app: watching the clipboard, keeping the history, and the popup.
//!
//! - A clipboard change is read, judged (`capture::decide`) and kept in the store.
//! - The shortcut opens the popup over the app in front, remembering that app.
//! - Pasting puts the clip on the clipboard, gives the focus back to that app, then types
//!   Ctrl+V once it has the focus.
//! - Text actions work on what's selected in the app in front (`selection`).
//!
//! Clipmark runs inside Drawer: Drawer owns the event loop, the tray icon (Clipmark adds its
//! items, `append_menu`), the Settings window and single-instance handling, and passes
//! Clipmark its events. The debug harness runs `App` on an event loop of its own.

mod selection;

use crate::actions::Action;
use crate::capture::{Decision, OWN_MARKER, decide};
use crate::events::ClipEvent;
use crate::host::{GpuPool, Host, Shared, WindowKind, WindowSpec, hwnd_of, new_host};
use crate::model::{Clip, NewClip};
use crate::popup::{Popup, SIZE as POPUP_SIZE};
use crate::settings::{Settings, WIN_V};
use crate::store::{Added, Store};
use crate::tray::{MenuState, TrayAction};
use drawer_shell::PixelRect;
use drawer_shell::Proxy;
use drawer_shell::tool::ToolRequest;
use drawer_win::hotkeys::HotKeys;
use drawer_win::instance::{self, MessageWindow, ShellMessage};
use drawer_win::scheduler::Scheduler;
use drawer_win::winkeys::{self, EXPLORER_ADVANCED};
use drawer_win::{clipboard, input};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tray_icon::menu::{MenuId, Submenu};
use windows::Win32::Foundation::HWND;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::WindowId;

/// The class of Clipmark's message window. An older standalone Clipmark.exe, started while
/// Drawer runs, finds it and hands over (which shows the history).
const WINDOW_CLASS: &str = "ClipmarkMessageWindow";
/// How long the app gets to take the focus back before Ctrl+V is typed.
const PASTE_DELAY: Duration = Duration::from_millis(80);
/// Reading a busy clipboard is tried again this often, this many times.
const READ_RETRY: Duration = Duration::from_millis(60);
const READ_ATTEMPTS: u32 = 5;

/// How long after a paste before the next row goes on the clipboard.
const QUEUE_SETTLE: Duration = Duration::from_millis(250);

/// Paste in order: the collection's rows, which one is on the clipboard, its name.
struct Queue {
    ids: Vec<i64>,
    index: usize,
    name: String,
}

/// Clipmark's shortcuts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipKey {
    /// Opens the history: the one in Settings (Ctrl+Alt+V unless changed).
    History,
    /// Win+V, which opens it too when turned on.
    WinV,
    /// Text actions (Ctrl+Alt+T unless changed).
    Actions,
    /// One text action, straight away (none unless given in Settings).
    Run(Action),
}

/// Something to tell the person; Drawer shows it as a toast.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Message {
    pub title: String,
    pub detail: String,
    /// It's about something copied, not something that couldn't be done.
    pub copied: bool,
}

pub struct App {
    pub(crate) host: Host,
    pub(crate) shared: Shared,
    settings_path: PathBuf,
    saved_settings: Settings,
    pub(crate) events: Vec<ClipEvent>,
    /// Receives the shortcut, clipboard changes, and launches of an older Clipmark.exe.
    message_window: MessageWindow,
    hotkeys: HotKeys<ClipKey>,
    /// The shortcuts another app (or Windows) already has.
    unavailable: Vec<ClipKey>,
    scheduler: Scheduler<ClipEvent>,
    pub(crate) popup: Option<WindowId>,
    /// For the keyboard hook's events (paste in order).
    proxy: Proxy<ClipEvent>,
    /// Paste in order, while it runs.
    queue: Option<Queue>,
    /// Watches for Ctrl+V and Esc while pasting in order.
    hook: Option<drawer_win::keyhook::KeyHook>,
    queue_panel: Option<WindowId>,
    popup_visible: bool,
    /// Text actions, while they're under way.
    actions: Option<selection::Stage>,
    /// What was on the clipboard before a result was pasted, and the clipboard's sequence
    /// number then.
    saved_clipboard: Option<(clipboard::Snapshot, u32)>,
    /// The app Text actions had copy its selection, in case it writes that copy late or twice.
    asked_to_copy: Option<selection::Asked>,
    /// The window the popup opened over: where pastes go.
    target: Option<HWND>,
    /// The last clipboard change handled (Windows can report one twice).
    last_sequence: u32,
    /// Watching the clipboard (`clipboard::add_listener`).
    listening: bool,
    started: bool,
    /// False for the debug harness: no shortcut, clipboard watching or saved settings.
    live: bool,
    /// Off in Drawer's Settings: not watching the clipboard, no shortcut, no menu items.
    enabled: bool,
    /// Settings is recording a shortcut: the global shortcuts are paused.
    shortcuts_paused: bool,
    /// What Clipmark's tray menu items do (`append_menu`).
    menu_actions: HashMap<MenuId, TrayAction>,
    /// For Drawer (`take_requests`).
    requests: Vec<ToolRequest>,
    /// For Drawer to show (`take_messages`).
    messages: Vec<Message>,
    /// Collections whose rows to read again (`take_rereads`).
    rereads: Vec<i64>,
    /// Images to open in Cropmark's editor (`take_image_edits`).
    image_edits: Vec<(i64, image::RgbaImage)>,
    /// Text to make snippets of in Typemark (`take_snippet_saves`).
    snippet_saves: Vec<String>,
    /// Harness: quit at this time.
    pub(crate) quit_at: Option<Instant>,
    /// Harness: open the popup at start, at this rect.
    pub(crate) open_at_start: Option<PixelRect>,
    /// Harness: print the popup's `WINDOW` line once it's shown.
    pub(crate) report_window: bool,
    /// Harness: the search to start with.
    pub(crate) start_query: Option<String>,
    /// Harness: the filter to start with.
    pub(crate) start_filter: Option<crate::popup::Filter>,
    /// Harness: show the paste-in-order panel (with sample progress) and grab it.
    pub(crate) debug_queue: bool,
    /// Harness: open Text actions over this text at start (from the clipboard when false).
    pub(crate) debug_actions: Option<(String, bool)>,
    /// Harness: save an image of the popup here, at `grab_at` (set once it's shown).
    pub(crate) grab_to: Option<PathBuf>,
    grab_at: Option<Instant>,
}

impl App {
    /// Clipmark with the history in `store` and the settings in `settings_path`. `live` is
    /// false for the harness. Its windows draw with `pool`'s device.
    pub fn new(proxy: Proxy<ClipEvent>, pool: GpuPool, store: Store, settings_path: PathBuf, live: bool) -> App {
        let settings = Settings::load(&settings_path);
        let window_proxy = proxy.clone();
        let message_window = instance::create_message_window(WINDOW_CLASS, "Clipmark", move |message| {
            let _ = window_proxy.send_event(match message {
                ShellMessage::Quit => return,
                ShellMessage::HotKey(id) => ClipEvent::HotKey(id),
                ShellMessage::Link(_) | ShellMessage::AlreadyRunning => ClipEvent::AlreadyRunning,
                ShellMessage::ThemeChanged => ClipEvent::ThemeChanged,
                ShellMessage::ClipboardChanged => ClipEvent::ClipboardChanged,
            });
        });
        let hotkeys = HotKeys::new(message_window.hwnd());
        App {
            host: new_host(proxy.clone(), pool),
            proxy,
            queue: None,
            hook: None,
            queue_panel: None,
            saved_settings: settings.clone(),
            shared: Shared::new(store, settings),
            settings_path,
            events: Vec::new(),
            message_window,
            hotkeys,
            unavailable: Vec::new(),
            scheduler: Scheduler::new(),
            popup: None,
            popup_visible: false,
            actions: None,
            saved_clipboard: None,
            asked_to_copy: None,
            target: None,
            last_sequence: 0,
            listening: false,
            started: false,
            live,
            enabled: true,
            shortcuts_paused: false,
            menu_actions: HashMap::new(),
            requests: Vec::new(),
            messages: Vec::new(),
            rereads: Vec::new(),
            image_edits: Vec::new(),
            snippet_saves: Vec::new(),
            quit_at: None,
            open_at_start: None,
            report_window: false,
            start_query: None,
            start_filter: None,
            debug_queue: false,
            debug_actions: None,
            grab_to: None,
            grab_at: None,
        }
    }

    /// Clipmark with its real history and settings. Fails if the history can't be opened.
    pub fn open(proxy: Proxy<ClipEvent>, pool: GpuPool) -> Result<App, String> {
        let store = Store::open(&Store::default_path())?;
        Ok(App::new(proxy, pool, store, Settings::path(false), true))
    }

    /// Starts watching the clipboard and registers the shortcuts. Call once, from the event loop.
    pub fn start(&mut self) {
        self.started = true;
        self.host.warm_up();
        self.apply_enabled();
        self.prune();
    }

    // ---- what Drawer uses ----

    /// Whether `id` is one of Clipmark's windows.
    pub fn owns(&self, id: WindowId) -> bool {
        self.host.is_open(id)
    }

    /// An event for one of Clipmark's windows.
    pub fn window_event(&mut self, id: WindowId, event: WindowEvent) {
        self.host.window_event(id, event, &mut self.shared, &mut self.events);
    }

    /// Queues an event; it's handled at the next `update`.
    pub fn push(&mut self, event: ClipEvent) {
        self.events.push(event);
    }

    /// Fills Clipmark's submenu in Drawer's tray menu (nothing while it's off).
    pub fn append_menu(&mut self, menu: &Submenu) {
        if !self.enabled {
            self.menu_actions.clear();
            return;
        }
        let shortcut = self
            .shared
            .settings
            .shortcut
            .filter(|_| self.hotkeys.registered(ClipKey::History))
            .or(self.hotkeys.registered(ClipKey::WinV).then_some(WIN_V));
        let state = MenuState {
            shortcut: shortcut.map(|s| s.display()),
            paused: self.shared.settings.paused,
            clips: self.shared.clips.iter().filter(|c| !c.pinned && c.collection.is_none()).count(),
        };
        self.menu_actions = crate::tray::append_menu(menu, &state);
    }

    /// Styles open windows again after the appearance changed (Drawer's Settings).
    pub fn restyle(&self) {
        self.host.restyle();
    }

    /// What Clipmark asked of Drawer since the last call.
    pub fn take_requests(&mut self) -> Vec<ToolRequest> {
        std::mem::take(&mut self.requests)
    }

    /// What to tell the person since the last call.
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

    /// Changes are saved, and take effect, at the next `update`. After changing the shortcut,
    /// call `shortcuts_changed`.
    pub fn settings_mut(&mut self) -> &mut Settings {
        &mut self.shared.settings
    }

    /// Whether another app (or Windows) already has `key`, so it couldn't be registered.
    pub fn is_taken(&self, key: ClipKey) -> bool {
        self.unavailable.contains(&key)
    }

    /// Pauses the global shortcuts while Settings records one, or brings them back.
    pub fn pause_shortcuts(&mut self, paused: bool) {
        self.shortcuts_paused = paused;
        self.register_hotkeys();
    }

    /// The shortcut in the settings changed: register it again and update the tray menu.
    pub fn shortcuts_changed(&mut self) {
        self.save_if_changed();
        self.register_hotkeys();
    }

    /// Turns Win+V on or off: tells Explorer to leave Win+V alone (or to take it back, from
    /// its next start), then registers the shortcuts again.
    pub fn set_win_v(&mut self, on: bool) -> std::io::Result<()> {
        if self.live {
            winkeys::set_released_in(EXPLORER_ADVANCED, 'V', on)?;
        }
        self.shared.settings.win_v = on;
        self.shortcuts_changed();
        Ok(())
    }

    /// Whether Explorer is told to leave Win+V alone (so it's free after Explorer restarts).
    pub fn win_v_released(&self) -> bool {
        winkeys::is_released_in(EXPLORER_ADVANCED, 'V')
    }

    /// Deletes every unpinned clip.
    pub fn clear_history(&mut self) {
        self.shared.store.clear_unpinned();
        self.reload();
        self.requests.push(ToolRequest::MenuChanged);
    }

    /// The history as it lists it: pinned clips, then the newest, then the collections' rows.
    pub fn clips(&self) -> &[crate::model::Clip] {
        &self.shared.clips
    }

    /// Unpinned clips in the history (not counting collections, which Clear leaves alone).
    pub fn unpinned_clips(&self) -> usize {
        self.shared.clips.iter().filter(|c| !c.pinned && c.collection.is_none()).count()
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Switches Clipmark on or off (Drawer's Settings). Off, it doesn't watch the clipboard,
    /// has no shortcut and no menu items, and the history is hidden. The history is kept.
    pub fn set_enabled(&mut self, on: bool) {
        if self.enabled != on {
            self.enabled = on;
            if !on {
                self.hide_popup(false);
                self.stop_queue();
                self.stop_actions();
            }
            self.apply_enabled();
        }
    }

    // ---- inside ----

    /// Watches the clipboard and registers the shortcuts while on; stops both while off.
    fn apply_enabled(&mut self) {
        if !self.live || !self.started {
            return;
        }
        let hwnd = self.message_window.hwnd();
        if self.enabled && !self.listening {
            match clipboard::add_listener(hwnd) {
                Ok(()) => self.listening = true,
                Err(e) => eprintln!("{e}"),
            }
            // Changes while off aren't kept.
            self.last_sequence = clipboard::sequence_number();
        } else if !self.enabled && self.listening {
            clipboard::remove_listener(hwnd);
            self.listening = false;
        }
        self.register_hotkeys();
    }

    /// Registers the shortcuts as the settings say (none while off or paused), and asks
    /// Drawer to rebuild the tray menu, which shows them.
    fn register_hotkeys(&mut self) {
        if !self.live || !self.started {
            return;
        }
        if self.enabled && !self.shortcuts_paused {
            let settings = &self.shared.settings;
            let mut wanted = vec![
                (ClipKey::History, settings.shortcut.map(|s| s.key())),
                (ClipKey::WinV, settings.win_v.then(|| WIN_V.key())),
                (ClipKey::Actions, settings.actions_shortcut.filter(|_| settings.text_actions).map(|s| s.key())),
            ];
            if settings.text_actions {
                wanted.extend(settings.action_shortcuts.iter().map(|(a, s)| (ClipKey::Run(*a), Some(s.key()))));
            }
            self.unavailable = self.hotkeys.register_all(wanted);
        } else {
            self.hotkeys.unregister_all();
            if !self.enabled {
                self.unavailable.clear();
            }
        }
        self.requests.push(ToolRequest::MenuChanged);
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
                if matches!(self.actions, Some(selection::Stage::Open { window, .. }) if window == id) {
                    self.actions = None;
                }
            }
            ClipEvent::Repaint(id) => self.host.request_repaint(id),
            ClipEvent::GpuLost(generation) => self.host.gpu_lost(generation),
            ClipEvent::HotKey(id) if self.hotkeys.action_for(id) == Some(ClipKey::Actions) => self.start_actions(None),
            ClipEvent::HotKey(id) if let Some(ClipKey::Run(action)) = self.hotkeys.action_for(id) => self.start_actions(Some(action)),
            ClipEvent::HotKey(_) | ClipEvent::AlreadyRunning | ClipEvent::ShowPopup => {
                if !self.enabled {
                    return;
                }
                if self.popup_visible {
                    self.hide_popup(true);
                } else {
                    self.show_popup(el, None);
                }
            }
            // Drawer redraws the tray icon; the popup follows the theme when it opens.
            ClipEvent::ThemeChanged => {}
            ClipEvent::ClipboardChanged => self.read_clipboard(1),
            ClipEvent::ReadAgain(attempt) => self.read_clipboard(attempt),
            ClipEvent::Menu(id) => match self.menu_actions.get(&id).copied() {
                Some(TrayAction::Show) => self.show_popup(el, None),
                Some(TrayAction::TogglePause) => {
                    self.shared.settings.paused = !self.shared.settings.paused;
                    self.requests.push(ToolRequest::MenuChanged);
                }
                Some(TrayAction::Clear) => self.clear_history(),
                None => {}
            },
            ClipEvent::HidePopup { refocus } => self.hide_popup(refocus),
            ClipEvent::Paste { id, plain } => {
                self.paste(id, plain);
            }
            ClipEvent::PasteInto { id, target } if self.enabled => {
                self.target = target.map(|t| HWND(t as *mut _));
                if self.paste(id, false) && target.is_none() {
                    self.messages.push(Message { title: "Copied".into(), detail: "Paste it where you want it".into(), copied: true });
                }
            }
            ClipEvent::SearchFor { text, target } if self.enabled => self.search_clips(el, target.map(|t| HWND(t as *mut _)), &text),
            ClipEvent::PasteInto { .. } | ClipEvent::SearchFor { .. } => {}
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
                self.requests.push(ToolRequest::MenuChanged);
            }
            ClipEvent::Delete(id) => {
                self.shared.store.delete(id);
                self.reload();
                self.requests.push(ToolRequest::MenuChanged);
            }
            ClipEvent::MoveInCollection { id, by } => {
                if self.shared.store.move_in_collection(id, by) {
                    self.reload();
                }
            }
            ClipEvent::StartQueue { from } => self.start_queue(from, el),
            ClipEvent::QueueKey(drawer_win::keyhook::HookKey::Paste) => {
                // The app has read the clipboard by the time the V comes up; give it a moment more.
                if self.queue.is_some() {
                    self.scheduler.add(Instant::now() + QUEUE_SETTLE, ClipEvent::QueueNext);
                }
            }
            ClipEvent::QueueKey(drawer_win::keyhook::HookKey::Escape) | ClipEvent::StopQueue => self.stop_queue(),
            ClipEvent::QueueNext => self.queue_next(),
            ClipEvent::EditText { id, text } => {
                if let Err(e) = self.shared.store.update_text(id, &text) {
                    eprintln!("couldn't change the clip: {e}");
                }
                self.reload();
                self.requests.push(ToolRequest::MenuChanged);
            }
            ClipEvent::EditImage(id) => {
                let image = self.shared.store.image_png(id).and_then(|png| image::load_from_memory(&png).ok()).map(|i| i.to_rgba8());
                if let Some(image) = image {
                    self.image_edits.push((id, image));
                    self.hide_popup(false);
                }
            }
            ClipEvent::SaveAsSnippet(id) => {
                if let Some(clip) = self.shared.clips.iter().find(|c| c.id == id && !c.text.trim().is_empty()) {
                    self.snippet_saves.push(clip.text.clone());
                    self.hide_popup(false);
                }
            }
            ClipEvent::RereadCollection(id) => self.rereads.push(id),
            ClipEvent::StartActions if self.enabled && self.shared.settings.text_actions => self.start_actions(None),
            ClipEvent::StartActions => {}
            ClipEvent::ActionStep => self.action_step(el),
            ClipEvent::ActionDone { answer, refocus } => self.action_done(answer, refocus, el),
            ClipEvent::RestoreClipboard => self.restore_clipboard(),
            ClipEvent::DeleteCollection(id) => {
                let rows: Vec<i64> = self.shared.clips.iter().filter(|c| c.collection == Some(id)).map(|c| c.id).collect();
                if self.queue.as_ref().is_some_and(|q| q.ids.iter().any(|r| rows.contains(r))) {
                    self.stop_queue();
                }
                self.delete_collection(id);
                self.requests.push(ToolRequest::MenuChanged);
            }
        }
    }

    /// Images to open in Cropmark's editor (clip id and picture), asked for since the last
    /// call. Drawer passes them on; the edited picture comes back through `replace_image`.
    pub fn take_image_edits(&mut self) -> Vec<(i64, image::RgbaImage)> {
        std::mem::take(&mut self.image_edits)
    }

    /// Collections whose rows to read again, asked for since the last call. Drawer has Cropmark
    /// read them (`collection_pictures`); the text comes back through `correct_rows`.
    pub fn take_rereads(&mut self) -> Vec<i64> {
        std::mem::take(&mut self.rereads)
    }

    /// Each image row of collection `id`: its clip id, picture (PNG) and text.
    pub fn collection_pictures(&self, id: i64) -> Vec<(i64, Vec<u8>, String)> {
        let rows = self.shared.clips.iter().filter(|c| c.collection == Some(id) && c.kind == crate::model::Kind::Image);
        rows.filter_map(|c| Some((c.id, self.shared.store.image_png(c.id)?, c.text.clone()))).collect()
    }

    /// Gives collection rows their corrected text (clip id, the text it was, the new text);
    /// returns how many took it.
    pub fn correct_rows(&mut self, rows: &[(i64, String, String)]) -> Result<usize, String> {
        let n = self.shared.store.correct_rows(rows)?;
        self.reload();
        Ok(n)
    }

    /// Text clips to make Typemark snippets of, asked for since the last call.
    pub fn take_snippet_saves(&mut self) -> Vec<String> {
        std::mem::take(&mut self.snippet_saves)
    }

    /// Whether the popup offers Save as snippet (Typemark is on).
    pub fn set_snippets_available(&mut self, on: bool) {
        self.shared.snippets = on;
    }

    /// The picture edited in Cropmark's editor replaces image clip `id`.
    pub fn replace_image(&mut self, id: i64, image: &image::RgbaImage) -> Result<(), String> {
        self.shared.store.update_image(id, image)?;
        self.reload();
        Ok(())
    }

    /// Paste in order from row `from`: pastes it now, then each Ctrl+V the person presses
    /// pastes the next row of its collection, until the last one or Esc.
    fn start_queue(&mut self, from: i64, el: &ActiveEventLoop) {
        let Some(clip) = self.shared.clips.iter().find(|c| c.id == from).cloned() else { return };
        let Some(collection) = clip.collection else { return };
        let mut rows: Vec<&Clip> = self.shared.clips.iter().filter(|c| c.collection == Some(collection)).collect();
        rows.sort_by_key(|c| c.position);
        let ids: Vec<i64> = rows.iter().map(|c| c.id).collect();
        let Some(start) = ids.iter().position(|id| *id == from) else { return };
        let name = self.shared.collections.iter().find(|c| c.id == collection).map(|c| c.name.clone()).unwrap_or_default();
        self.stop_queue();
        self.queue = Some(Queue { ids, index: start, name });
        self.paste(from, false);
        if self.live {
            let proxy = self.proxy.clone();
            match drawer_win::keyhook::install(move |key| {
                let _ = proxy.send_event(ClipEvent::QueueKey(key));
            }) {
                Ok(hook) => self.hook = Some(hook),
                Err(e) => eprintln!("{e}"),
            }
        }
        // The next row goes on once Clipmark's own Ctrl+V has been read.
        self.scheduler.add(Instant::now() + PASTE_DELAY + QUEUE_SETTLE * 2, ClipEvent::QueueNext);
        self.update_queue_status();
        self.open_queue_panel(el);
    }

    /// The next row onto the clipboard; past the last one, paste in order ends.
    fn queue_next(&mut self) {
        let Some(q) = &mut self.queue else { return };
        q.index += 1;
        let Some(&id) = q.ids.get(q.index) else {
            self.stop_queue();
            return;
        };
        if let Some(clip) = self.shared.store.get(id)
            && let Err(e) = crate::paste::put_on_clipboard(&self.shared.store, &clip, false, self.shared.settings.rows_as)
        {
            eprintln!("couldn't put the next row on the clipboard: {e}");
        }
        self.update_queue_status();
    }

    fn stop_queue(&mut self) {
        self.queue = None;
        self.hook = None;
        self.shared.queue = None;
        if let Some(id) = self.queue_panel.take() {
            self.host.close(id);
        }
    }

    fn update_queue_status(&mut self) {
        self.shared.queue = self.queue.as_ref().map(|q| crate::host::QueueStatus { collection: q.name.clone(), row: q.index + 1, total: q.ids.len() });
        if let Some(id) = self.queue_panel {
            self.host.request_repaint(id);
        }
    }

    /// The panel at the bottom of the screen under the pointer, without taking the focus.
    fn open_queue_panel(&mut self, el: &ActiveEventLoop) {
        if self.queue_panel.is_some_and(|id| self.host.is_open(id)) {
            return;
        }
        let (x, y) = input::cursor_position();
        let (area, scale) = input::work_area_at(x, y);
        let (w, h) = ((crate::queue_panel::SIZE.0 * scale).round() as i32, (crate::queue_panel::SIZE.1 * scale).round() as i32);
        let rect = PixelRect { x: area.left + (area.right - area.left - w) / 2, y: area.bottom - h - (24.0 * scale) as i32, w: w as u32, h: h as u32 };
        let spec = WindowSpec { title: "Clipmark: pasting in order".into(), rect, kind: WindowKind::Panel, focus: false };
        match self.host.open(el, spec, Box::new(crate::queue_panel::QueuePanel::default()), &mut self.shared, &mut self.events) {
            Ok(id) => self.queue_panel = Some(id),
            Err(e) => eprintln!("couldn't show the paste-in-order panel: {e}"),
        }
    }

    /// Keeps the rows Cropmark split from a table as a new collection named `name`. Each row
    /// is an image with the row's text (searchable, and pasted as the settings say). Returns
    /// how many were kept.
    pub fn add_collection(&mut self, name: &str, rows: Vec<(image::RgbaImage, String)>) -> Result<usize, String> {
        let clips = row_clips(&rows);
        self.shared.store.add_collection(name, &clips)?;
        self.reload();
        self.requests.push(ToolRequest::MenuChanged);
        Ok(clips.len())
    }

    /// Keeps the rows Cropmark split from a table as ordinary clips in the history (when
    /// Settings › Cropmark › Split Rows says not to make a collection), the first row on top.
    /// A row the history already has moves up instead. Returns how many were sent.
    pub fn add_rows_to_history(&mut self, rows: Vec<(image::RgbaImage, String)>) -> Result<usize, String> {
        let clips = row_clips(&rows);
        self.shared.store.add_rows(&clips)?;
        self.prune();
        self.requests.push(ToolRequest::MenuChanged);
        Ok(clips.len())
    }

    /// Adds rows to the end of an existing collection (Cropmark's Split into rows, for the
    /// next page of a table); returns how many rows it holds now.
    pub fn append_to_collection(&mut self, id: i64, rows: Vec<(image::RgbaImage, String)>) -> Result<usize, String> {
        let clips = row_clips(&rows);
        let total = self.shared.store.append_to_collection(id, &clips)?;
        self.reload();
        Ok(total)
    }

    /// Deletes a collection and its rows (Drawer's Settings).
    pub fn delete_collection(&mut self, id: i64) {
        self.shared.store.delete_collection(id);
        self.reload();
    }

    /// The collections, newest first.
    pub fn collections(&self) -> &[crate::store::Collection] {
        &self.shared.collections
    }

    /// The history (for Drawer's Export and Import).
    pub fn store(&self) -> &Store {
        &self.shared.store
    }

    /// Adds clips and collections from another Drawer's export (see `Store::restore`), then
    /// shows them.
    pub fn restore(&mut self, clips: &[Option<crate::store::SavedClip>], collections: &[crate::store::SavedCollection]) -> Result<(usize, usize), String> {
        let result = self.shared.store.restore(clips, collections)?;
        self.reload();
        self.requests.push(ToolRequest::MenuChanged);
        Ok(result)
    }

    fn read_clipboard(&mut self, attempt: u32) {
        // Reading the selection for Text actions isn't a copy the person made.
        if self.shared.settings.paused || !self.enabled || self.is_reading_selection() {
            return;
        }
        let sequence = clipboard::sequence_number();
        if attempt == 1 && sequence == self.last_sequence {
            return;
        }
        let max_bytes = self.shared.settings.max_image_mb as usize * 1024 * 1024;
        let snap = match clipboard::read(Some(OWN_MARKER), max_bytes) {
            Ok(snap) => snap,
            // Another app has the clipboard open, or hasn't finished writing: try again shortly.
            Err(e) if attempt < READ_ATTEMPTS => {
                self.log(format_args!("seq {sequence} try {attempt}: {e}"));
                self.scheduler.add(Instant::now() + READ_RETRY, ClipEvent::ReadAgain(attempt + 1));
                return;
            }
            Err(e) => {
                self.log(format_args!("seq {sequence} gave up after {attempt} tries: {e}"));
                return;
            }
        };
        self.last_sequence = sequence;
        let source = clipboard::owner_app().or_else(|| input::foreground_window().and_then(input::process_name)).unwrap_or_default();
        let what = format!(
            "seq {sequence} try {attempt} from {source:?}: formats {:?}, text {} chars, html {} bytes",
            snap.formats,
            snap.text.as_ref().map_or(0, |t| t.chars().count()),
            snap.html.as_ref().map_or(0, Vec::len)
        );
        if self.asked_to_copy.as_ref().is_some_and(|asked| asked.explains(&source, snap.text.as_deref(), Instant::now())) {
            self.log(format_args!("{what}: skipped, the selection Text actions read"));
            return;
        }
        match decide(&snap, &source, &self.shared.settings) {
            Decision::Keep(clip) => match self.shared.store.add(&clip) {
                Ok(Added::New(id)) => {
                    self.log(format_args!("{what}: kept as {id}"));
                    self.prune();
                    self.requests.push(ToolRequest::MenuChanged);
                }
                Ok(Added::Again(id)) => {
                    self.log(format_args!("{what}: same as {id}"));
                    self.reload();
                }
                Err(e) => self.log(format_args!("{what}: couldn't keep it: {e}")),
            },
            Decision::Skip(why) => self.log(format_args!("{what}: skipped, {why}")),
        }
    }

    /// Notes what became of a clipboard change in `capture.log` next to the history: never
    /// the content, only its formats and sizes and the decision. The log restarts past 256 KB.
    fn log(&self, line: std::fmt::Arguments) {
        if !self.live {
            return;
        }
        use std::io::Write;
        let path = Store::default_path().with_file_name("capture.log");
        let start_over = std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024);
        let file = std::fs::OpenOptions::new().create(true).write(true).append(!start_over).truncate(start_over).open(&path);
        if let Ok(mut file) = file {
            let t = drawer_win::files::LocalTime::now();
            let _ = writeln!(file, "{:02}:{:02}:{:02} {line}", t.hour, t.minute, t.second);
        }
    }

    /// Hides the popup from captures, or not, as the settings say.
    fn apply_capture_setting(&self) {
        if let Some(hwnd) = self.popup.and_then(|id| self.host.hwnd(id)) {
            drawer_win::exclude::set_excluded(hwnd, self.shared.settings.hide_from_capture);
        }
    }

    /// Opens the popup over the app in front, centered on the screen under the mouse pointer
    /// (always in the same place, like Cropmark's editor). `at` places it exactly (the harness).
    pub(crate) fn show_popup(&mut self, el: &ActiveEventLoop, at: Option<PixelRect>) {
        let popup_hwnd = self.popup.and_then(|id| self.host.winit(id)).and_then(hwnd_of);
        self.target = input::foreground_window().filter(|fg| Some(*fg) != popup_hwnd);
        let rect = at.unwrap_or_else(|| {
            let (x, y) = input::cursor_position();
            let (area, scale) = input::work_area_at(x, y);
            let (w, h) = ((POPUP_SIZE.0 * scale).round() as i32, (POPUP_SIZE.1 * scale).round() as i32);
            let (left, top) = centered(w, h, (area.left, area.top, area.right, area.bottom));
            PixelRect { x: left, y: top, w: w as u32, h: h as u32 }
        });
        match self.popup.filter(|id| self.host.is_open(*id)) {
            Some(id) => {
                if let Some(popup) = self.host.content_mut::<Popup>(id) {
                    popup.reset();
                }
                self.apply_capture_setting();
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
                // Hidden from captures before it's first shown, if the settings say so.
                let spec = WindowSpec { title: "Clipmark".into(), rect, kind: WindowKind::Panel, focus: true };
                let hide = self.shared.settings.hide_from_capture;
                let content = Box::new(Popup::new());
                match self.host.open_with(el, spec, content, &mut self.shared, &mut self.events, |hwnd| {
                    drawer_win::exclude::set_excluded(hwnd, hide)
                }) {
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

    /// Puts a clip on the clipboard, and then into the app the history opened over. Whether it's
    /// on the clipboard.
    fn paste(&mut self, id: i64, plain: bool) -> bool {
        let Some(clip) = self.shared.store.get(id) else { return false };
        self.hide_popup(false);
        if let Err(e) = crate::paste::put_on_clipboard(&self.shared.store, &clip, plain, self.shared.settings.rows_as) {
            eprintln!("couldn't paste: {e}");
            return false;
        }
        self.shared.store.touch(id);
        self.reload();
        if let Some(target) = self.target.filter(|t| input::is_window(*t))
            && input::bring_to_front(target)
        {
            self.scheduler.add(Instant::now() + PASTE_DELAY, ClipEvent::SendPaste);
        }
        true
    }

    /// Saves changed settings and applies the ones that take effect at once.
    fn save_if_changed(&mut self) {
        if self.shared.settings == self.saved_settings {
            return;
        }
        let before = std::mem::replace(&mut self.saved_settings, self.shared.settings.clone());
        let now = self.shared.settings.clone();
        if now.hide_from_capture != before.hide_from_capture {
            self.apply_capture_setting();
        }
        if now.max_clips < before.max_clips {
            self.prune();
        }
        if now.text_actions != before.text_actions {
            if !now.text_actions {
                self.stop_actions();
            }
            self.register_hotkeys();
        }
        if now.paused != before.paused {
            self.requests.push(ToolRequest::MenuChanged);
        }
        if self.live
            && let Err(e) = self.shared.settings.save(&self.settings_path)
        {
            eprintln!("couldn't save settings: {e}");
        }
    }

    /// Handles what's queued (and timers that are due), saves changed settings, and repaints
    /// windows that asked. Returns when it wants to run again.
    pub fn update(&mut self, el: &ActiveEventLoop) -> Option<Instant> {
        let due = self.scheduler.pop_due(Instant::now());
        self.events.extend(due);
        self.process(el);
        self.save_if_changed();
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
        wake
    }

    /// The harness's own loop: `update`, then wait until it wants to run again.
    fn after(&mut self, el: &ActiveEventLoop) {
        let wake = self.update(el);
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

/// The top-left of a `w` × `h` window centered in `area` (left, top, right, bottom), a little
/// above the middle as Settings sits, and never above or left of the area.
pub fn centered(w: i32, h: i32, area: (i32, i32, i32, i32)) -> (i32, i32) {
    let (left, top, right, bottom) = area;
    let x = left + ((right - left - w) / 2).max(0);
    let y = top + ((bottom - top - h) / 2 - (bottom - top) / 20).max(0);
    (x, y)
}

impl Drop for App {
    fn drop(&mut self) {
        if self.listening {
            clipboard::remove_listener(self.message_window.hwnd());
        }
    }
}

/// Only the harness runs `App` on a loop of its own; in Drawer, Drawer's loop calls it.
impl ApplicationHandler<ClipEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            self.start();
            if self.debug_queue {
                self.shared.queue = Some(crate::host::QueueStatus { collection: "Invoices, 18 Dec".into(), row: 4, total: 100 });
                self.open_queue_panel(el);
                self.popup = self.queue_panel;
            } else if let (Some((text, selected)), Some(rect)) = (self.debug_actions.take(), self.open_at_start) {
                use crate::actions_panel::{ActionsPanel, Source};
                self.open_actions(el, HWND::default(), if selected { Source::Selection } else { Source::Clipboard }, &text, Some(rect));
                if let Some(selection::Stage::Open { window, .. }) = self.actions {
                    self.popup = Some(window);
                    if let (Some(query), Some(panel)) = (self.start_query.take(), self.host.content_mut::<ActionsPanel>(window)) {
                        panel.set_query(&query);
                    }
                }
            } else if let Some(rect) = self.open_at_start.take() {
                self.show_popup(el, Some(rect));
                let (query, filter) = (self.start_query.take(), self.start_filter.take());
                if let Some(id) = self.popup
                    && let Some(popup) = self.host.content_mut::<Popup>(id)
                {
                    if let Some(query) = query {
                        if std::env::args().any(|a| a == "--from-selection") { popup.search_for(&query) } else { popup.set_query(&query) }
                    }
                    if let Some(filter) = filter {
                        // `Collection(-1)`: the first collection.
                        let filter = match filter {
                            crate::popup::Filter::Collection(-1) => self.shared.collections.first().map_or(crate::popup::Filter::All, |c| crate::popup::Filter::Collection(c.id)),
                            f => f,
                        };
                        popup.set_filter(filter);
                    }
                    if std::env::args().any(|a| a == "--edit") {
                        popup.edit_soon();
                    }
                    self.host.request_repaint(id);
                }
            }
        }
        self.after(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        App::window_event(self, id, event);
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

/// Clips for table rows: each row's picture, with its text to search and paste.
fn row_clips(rows: &[(image::RgbaImage, String)]) -> Vec<NewClip> {
    rows.iter()
        .map(|(img, text)| {
            let mut c = crate::capture::image_clip(img, "Cropmark");
            c.text = text.clone();
            c
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popup_is_centered_a_little_high() {
        // A 1920 × 1040 work area (taskbar below), a 600 × 700 popup.
        assert_eq!(centered(600, 700, (0, 0, 1920, 1040)), (660, 118));
        // On a second monitor to the left.
        assert_eq!(centered(600, 700, (-1920, 0, 0, 1040)), (-1260, 118));
        // Bigger than the area: pinned to its top-left.
        assert_eq!(centered(600, 700, (0, 0, 500, 600)), (0, 0));
    }
}
