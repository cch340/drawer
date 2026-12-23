//! The app: the keyboard watcher, expanding what it finds, and the Snippets window.
//!
//! - While on and not paused, a thread watches the keyboard (`engine`). When the last
//!   characters typed are an abbreviation, it holds the last key back and sends `Expand`.
//! - `Expand` checks the focus is still there and isn't a password field, deletes the
//!   abbreviation with Backspace and types the text. Text with line breaks, or long text, is
//!   pasted instead (Enter would send a chat message), and the clipboard is put back after.
//! - A snippet with blanks (`{ask:…}`) opens the fill-in form first (`form`). Its answer
//!   gives the focus back to the app it was typed in, and the text goes in a moment later
//!   (`FinishFill`), once that app has the focus.
//! - The Snippets window copies a snippet too (`Copy`), blanks and all: the way to use one kept
//!   without an abbreviation.
//!
//! Typemark runs inside Drawer: Drawer owns the event loop, the tray icon (Typemark adds its
//! items, `append_menu`) and the Settings window, and passes Typemark its events.

use crate::engine::{self, Rules};
use crate::events::{Pending, TypeEvent};
use crate::form::{FillForm, WIDTH as FORM_WIDTH, estimated_height};
use crate::host::{GpuPool, Host, Shared, WindowKind, WindowSpec, new_host};
use crate::library::{Library, Snippet};
use crate::manager::{MIN_SIZE as MANAGER_MIN, SIZE as MANAGER_SIZE, SnippetsWindow};
use crate::matcher::{apply_case, entries};
use crate::render::{Formats, fields, render};
use crate::search::{SIZE as SEARCH_SIZE, SearchPopup};
use crate::rich;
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
use tray_icon::menu::{MenuId, Submenu};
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
/// How long the app the abbreviation was typed in gets to take the focus back from the
/// fill-in form before the text is typed.
const REFOCUS_AFTER: Duration = Duration::from_millis(150);
/// The group Clipmark's Save as snippet adds to.
const FROM_CLIPMARK: &str = "From Clipmark";

/// A snippet with blanks, waiting for the fill-in form and then for its app to have the focus
/// again.
struct Fill {
    /// The form, while it's open.
    window: Option<WindowId>,
    pending: Pending,
    /// The snippet's abbreviation, for the log.
    name: String,
    /// Its text with the snippets it puts in written out.
    text: String,
    formatted: bool,
    /// What the form said: the values, or `None` to leave the abbreviation as typed.
    values: Option<HashMap<String, String>>,
    /// Copied to the clipboard, rather than put in where `pending` says.
    copy: bool,
}

/// The shortcuts Typemark registers.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TypeKey {
    Pause,
    Search,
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
    /// What was on the clipboard before a snippet was pasted, and the clipboard's sequence
    /// number once the snippet was on it.
    saved_clipboard: Option<(clipboard::Snapshot, u32)>,
    pub(crate) manager: Option<WindowId>,
    fill: Option<Fill>,
    /// How often each finished sentence was typed (suggestions on; memory only).
    phrases: HashMap<String, u32>,
    /// The search popup, while it's open, and the window that was in front (an HWND).
    search: Option<(WindowId, isize)>,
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
    /// Harness: open the fill-in form for this snippet (its abbreviation) at start, here.
    pub(crate) form_at_start: Option<(PixelRect, String)>,
    /// Harness: open the search popup at start, here.
    pub(crate) search_at_start: Option<PixelRect>,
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
            shared: Shared { library, settings, formats: if live { Formats::from_windows() } else { Formats::default() }, suggestions: Vec::new(), dismissed: Default::default() },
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
            fill: None,
            phrases: HashMap::new(),
            search: None,
            started: false,
            live,
            enabled: true,
            shortcuts_paused: false,
            menu_actions: HashMap::new(),
            requests: Vec::new(),
            quit_at: None,
            open_at_start: None,
            form_at_start: None,
            search_at_start: None,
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

    /// Fills Typemark's submenu in Drawer's tray menu (nothing while it's off).
    pub fn append_menu(&mut self, menu: &Submenu) {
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

    /// Changes are saved, and take effect, at the next `update` (Drawer's Import).
    pub fn library_mut(&mut self) -> &mut Library {
        &mut self.shared.library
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

    /// Makes a snippet of `text` (Clipmark's Save as snippet) in the group "From Clipmark",
    /// and opens it in the Snippets window to give it an abbreviation. Braces in the text are
    /// doubled, so it types exactly as it was copied.
    pub fn new_snippet_from(&mut self, el: &ActiveEventLoop, text: &str) {
        if !self.enabled {
            return;
        }
        let library = &mut self.shared.library;
        let group = match library.groups.iter().find(|g| g.name == FROM_CLIPMARK) {
            Some(g) => g.id,
            None => library.add_group(FROM_CLIPMARK),
        };
        let id = library.add_snippet(group);
        if let Some(s) = library.snippet_mut(id) {
            s.text = text.replace('{', "{{").replace('}', "}}");
        }
        self.open_manager(el, None, None);
        if let Some(window) = self.manager
            && let Some(content) = self.host.content_mut::<SnippetsWindow>(window)
        {
            content.edit_new(id);
            self.host.request_repaint(window);
        }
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
            let wanted = [(TypeKey::Pause, self.shared.settings.pause_shortcut.map(|s| s.key())), (TypeKey::Search, self.shared.settings.search_shortcut.map(|s| s.key()))];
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
            suggest: self.shared.settings.suggest,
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
                match self.hotkeys.action_for(id).filter(|_| self.enabled) {
                    Some(TypeKey::Pause) => self.toggle_pause(),
                    Some(TypeKey::Search) => self.open_search(el, None),
                    None => {}
                }
            }
            TypeEvent::Picked { id, refocus } => self.picked(el, id, refocus),
            TypeEvent::Phrase(text) => self.notice_phrase(text),
            TypeEvent::ImportBeeftext => match crate::import::beeftext_file() {
                Some(path) => self.import_file(&path),
                None => self.tell_manager("Beeftext's snippets weren't found".into()),
            },
            TypeEvent::ChooseImport => self.choose_file(false),
            TypeEvent::ChooseExport => self.choose_file(true),
            TypeEvent::ImportFrom(Some(path)) => self.import_file(&path),
            TypeEvent::ExportTo(Some(path)) => self.export_file(&path),
            TypeEvent::ImportFrom(None) | TypeEvent::ExportTo(None) => {}
            TypeEvent::Menu(id) => match self.menu_actions.get(&id).copied() {
                Some(TrayAction::Snippets) => self.open_manager(el, None, None),
                Some(TrayAction::TogglePause) => self.toggle_pause(),
                None => {}
            },
            TypeEvent::Expand(pending) => self.expand(pending, el),
            TypeEvent::FormDone { values, refocus } => self.form_done(values, refocus),
            TypeEvent::FinishFill => self.finish_fill(),
            TypeEvent::Copy(id) => self.copy_snippet(el, id),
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

    /// Replaces the abbreviation just typed with its snippet's text, first asking for its
    /// blanks if it has any.
    fn expand(&mut self, pending: Pending, el: &ActiveEventLoop) {
        let name = self.shared.library.snippet(pending.found.snippet).map_or(String::new(), |s| s.abbreviation.clone());
        // Focus moved on in the meantime: the held key went nowhere, so there's nothing to fix.
        if input::foreground_window().map(|h| h.0 as isize) != Some(pending.window) {
            self.log(format_args!("found {name:?}, not expanded: another window has the focus now"));
            return;
        }
        // Typed into the search popup's box: that's searching, not a place to put text.
        if self.search.and_then(|(id, _)| self.host.hwnd(id)).is_some_and(|h| h.0 as isize == pending.window) {
            give_back(&pending);
            return;
        }
        let password = drawer_win::focus::focus_is_password();
        let snippet = self.shared.library.snippet(pending.found.snippet).cloned();
        let Some(snippet) = snippet.filter(|_| self.enabled && !self.shared.settings.paused && !password) else {
            let why = if password { "a password field" } else { "paused, off, or the snippet is gone" };
            self.log(format_args!("found {name:?}, not expanded: {why}"));
            give_back(&pending);
            return;
        };
        self.use_snippet(el, pending, &snippet);
    }

    /// Puts `snippet` in where `pending` says: right away, or after the fill-in form when it
    /// has blanks.
    fn use_snippet(&mut self, el: &ActiveEventLoop, pending: Pending, snippet: &Snippet) {
        let fill = self.fill_for(snippet, pending, false);
        if fields(&fill.text).is_empty() {
            self.insert(&fill, &HashMap::new());
        } else if self.fill.is_some() {
            self.log(format_args!("found {:?}, not expanded: a fill-in form is already open", fill.name));
            give_back(&fill.pending);
        } else {
            self.log(format_args!("found {:?}: asking for its blanks", fill.name));
            self.open_form(el, fill, None);
        }
    }

    fn fill_for(&self, snippet: &Snippet, pending: Pending, copy: bool) -> Fill {
        Fill { window: None, pending, name: snippet.abbreviation.clone(), text: self.shared.library.full_text(snippet), formatted: snippet.formatted, values: None, copy }
    }

    /// Copies a snippet's text (the Snippets window's Copy), first asking for its blanks if it
    /// has any.
    fn copy_snippet(&mut self, el: &ActiveEventLoop, id: u64) {
        if self.fill.is_some() {
            return;
        }
        let Some(snippet) = self.shared.library.snippet(id).cloned() else { return };
        let fill = self.fill_for(&snippet, chosen(id, 0), true);
        if fields(&fill.text).is_empty() {
            self.copy(&fill, &HashMap::new());
        } else {
            self.open_form(el, fill, None);
        }
    }

    /// Puts the text on the clipboard as an ordinary copy, so Clipmark keeps it like any other.
    fn copy(&mut self, fill: &Fill, values: &HashMap<String, String>) {
        let id = fill.pending.found.snippet;
        // The harness leaves the clipboard alone.
        let done = if self.live {
            let text = render(&fill.text, &LocalTime::now(), &self.shared.formats, &mut || clipboard::read(None, 0).ok().and_then(|s| s.text), values).text;
            if let Some(path) = rich::only_image(&text) {
                image::open(&path).map_err(|e| format!("{}: {e}", path.display())).and_then(|img| clipboard::copy_image(&img.to_rgba8(), 1.0))
            } else if fill.formatted {
                clipboard::write(&[Data::Text(&rich::to_plain(&text)), Data::Named(HTML_FORMAT, &rich::cf_html(&rich::to_html(&text)))])
            } else if rich::has_image(&text) {
                clipboard::write(&[Data::Text(&rich::strip_images(&text)), Data::Named(HTML_FORMAT, &rich::cf_html(&rich::plain_to_html(&text)))])
            } else {
                clipboard::copy_text(&text)
            }
        } else {
            println!("COPIED {id}");
            Ok(())
        };
        match done {
            Ok(()) => {
                if let Some(window) = self.manager {
                    if let Some(content) = self.host.content_mut::<SnippetsWindow>(window) {
                        content.set_copied(id);
                    }
                    self.host.request_repaint(window);
                }
            }
            Err(e) => self.tell_manager(format!("Couldn't copy: {e}")),
        }
    }

    /// Harness: a snippet with emoji and no abbreviation.
    pub(crate) fn sample_kept(&mut self) {
        let library = &mut self.shared.library;
        let id = library.add_snippet(library.groups.first().map_or(0, |g| g.id));
        if let Some(s) = library.snippet_mut(id) {
            s.text = "🔵CLAIM FORM🔵\n\n🍜 Claim application\n\n🏘 1.\nDate: {date}\n\n📊 2.（For checking sales)\n💰 Total：\n• Food:\n📍 Address\n\n📎 Attach the receipts.\n⏱️ Takes 5–7 days. 👍🏽 👨‍👩‍👧 ❤️".into();
        }
    }

    /// Harness: two sample suggestions.
    pub(crate) fn sample_suggestions(&mut self) {
        self.shared.suggestions = vec![
            crate::host::Suggestion { text: "Please provide marketing video or photo for the claim".into(), count: 5 },
            crate::host::Suggestion { text: "Submitted for processing, will update you soon.".into(), count: 3 },
        ];
    }

    /// Counts a finished sentence; typed three times, it's offered as a snippet (unless a
    /// snippet already types it, or it was dismissed). At most 500 are counted.
    fn notice_phrase(&mut self, text: String) {
        if !self.shared.settings.suggest || self.shared.dismissed.contains(&text) || self.shared.library.all().any(|(_, s)| s.text.trim() == text) {
            return;
        }
        if self.phrases.len() >= 500 && !self.phrases.contains_key(&text) {
            // Forget the ones typed least.
            let least = self.phrases.values().copied().min().unwrap_or(0);
            self.phrases.retain(|_, n| *n > least);
        }
        let count = self.phrases.entry(text.clone()).or_insert(0);
        *count += 1;
        let count = *count;
        if count < 3 {
            return;
        }
        match self.shared.suggestions.iter_mut().find(|s| s.text == text) {
            Some(s) => s.count = count,
            None => {
                self.shared.suggestions.push(crate::host::Suggestion { text, count });
                self.log(format_args!("a sentence typed {count} times is offered as a snippet"));
            }
        }
        self.shared.suggestions.sort_by_key(|s| std::cmp::Reverse(s.count));
        if let Some(id) = self.manager {
            self.host.request_repaint(id);
        }
    }

    /// Asks where to import from or export to, over the Snippets window, on a thread of its
    /// own so the other windows keep working.
    fn choose_file(&mut self, export: bool) {
        let Some(window) = self.manager.and_then(|id| self.host.hwnd(id)) else { return };
        let parent = window.0 as isize;
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let parent = Parent(parent);
            let dialog = rfd::AsyncFileDialog::new().set_parent(&parent);
            let path = if export {
                let dialog = dialog.set_file_name("Typemark snippets.csv").add_filter("CSV", &["csv"]);
                pollster::block_on(dialog.save_file()).map(|f| f.path().to_path_buf())
            } else {
                let dialog = dialog.add_filter("Beeftext, Espanso or CSV", &["json", "yml", "yaml", "csv"]);
                pollster::block_on(dialog.pick_file()).map(|f| f.path().to_path_buf())
            };
            let _ = proxy.send_event(if export { TypeEvent::ExportTo(path) } else { TypeEvent::ImportFrom(path) });
        });
    }

    /// Imports the snippets in `path` and says how it went in the Snippets window.
    fn import_file(&mut self, path: &std::path::Path) {
        let notice = match crate::import::read_file(path) {
            Ok((found, source)) => {
                let result = self.shared.library.import(found, source);
                let plural = |n: usize| if n == 1 { "" } else { "s" };
                let mut notice = format!("Imported {} snippet{} from {source}", result.added, plural(result.added));
                if result.skipped > 0 {
                    notice.push_str(&format!("; {} left out (already here, or empty)", result.skipped));
                }
                self.log(format_args!("imported {} snippets from {source}, {} left out", result.added, result.skipped));
                notice
            }
            Err(e) => e,
        };
        self.tell_manager(notice);
    }

    fn export_file(&mut self, path: &std::path::Path) {
        let notice = match std::fs::write(path, crate::import::to_csv(&self.shared.library)) {
            Ok(()) => format!("Exported {} snippets to {}", self.shared.library.all().count(), path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())),
            Err(e) => format!("Couldn't export: {e}"),
        };
        self.tell_manager(notice);
    }

    fn tell_manager(&mut self, notice: String) {
        if let Some(id) = self.manager {
            if let Some(content) = self.host.content_mut::<SnippetsWindow>(id) {
                content.set_notice(notice);
            }
            self.host.request_repaint(id);
        }
    }

    /// Opens the search popup over the app in front (or brings it forward), in the middle of
    /// the screen under the mouse pointer. `at` places it exactly (the harness).
    pub(crate) fn open_search(&mut self, el: &ActiveEventLoop, at: Option<PixelRect>) {
        if let Some((id, _)) = self.search {
            if let Some(hwnd) = self.host.hwnd(id) {
                input::bring_to_front(hwnd);
            }
            return;
        }
        if self.fill.is_some() {
            return;
        }
        let target = input::foreground_window().map_or(0, |h| h.0 as isize);
        let rect = at.unwrap_or_else(|| {
            let (x, y) = input::cursor_position();
            let (area, scale) = input::work_area_at(x, y);
            let (w, h) = ((SEARCH_SIZE.0 * scale).round() as i32, (SEARCH_SIZE.1 * scale).round() as i32);
            PixelRect { x: area.left + (area.right - area.left - w) / 2, y: area.top + ((area.bottom - area.top - h) / 3).max(0), w: w as u32, h: h as u32 }
        });
        let spec = WindowSpec { title: "Typemark: search snippets".into(), rect, kind: WindowKind::Panel, focus: true };
        match self.host.open(el, spec, Box::new(SearchPopup::new()), &mut self.shared, &mut self.events) {
            Ok(id) => {
                if self.live
                    && let Some(hwnd) = self.host.hwnd(id)
                {
                    input::bring_to_front(hwnd);
                }
                self.search = Some((id, target));
            }
            Err(e) => self.log(format_args!("couldn't open the search popup: {e}")),
        }
    }

    /// A snippet was chosen in the search popup (or it was closed): it goes into the app that
    /// was in front, through the fill-in form when it has blanks.
    fn picked(&mut self, el: &ActiveEventLoop, id: Option<u64>, refocus: bool) {
        let Some((window, target)) = self.search.take() else { return };
        self.host.close(window);
        let snippet = id.and_then(|id| self.shared.library.snippet(id)).cloned();
        if !self.live {
            println!("PICKED {}", snippet.as_ref().map_or("nothing", |s| if s.abbreviation.is_empty() { "one without an abbreviation" } else { &s.abbreviation }));
            return;
        }
        let back_to = windows::Win32::Foundation::HWND(target as *mut _);
        let Some(snippet) = snippet else {
            if target != 0 && refocus {
                input::bring_to_front(back_to);
            }
            return;
        };
        if target == 0 {
            self.log(format_args!("{:?} not put in: no window to put it in", snippet.abbreviation));
            return;
        }
        let fill = self.fill_for(&snippet, chosen(snippet.id, target), false);
        self.log(format_args!("chose {:?} in the search popup", fill.name));
        if fields(&fill.text).is_empty() {
            self.refocus_then_finish(Fill { values: Some(HashMap::new()), ..fill });
        } else {
            self.open_form(el, fill, None);
        }
    }

    /// Opens the fill-in form, next to the text cursor if the app shows where it is,
    /// otherwise in the middle of the screen under the mouse pointer.
    fn open_form(&mut self, el: &ActiveEventLoop, mut fill: Fill, at: Option<PixelRect>) {
        let n = fields(&fill.text).len();
        let rect = at.unwrap_or_else(|| {
            let caret = input::caret_position();
            let (x, y) = caret.map_or_else(input::cursor_position, |(x, y, _)| (x, y));
            let (area, scale) = input::work_area_at(x, y);
            let (w, h) = ((FORM_WIDTH * scale).round() as i32, (estimated_height(n) * scale).round() as i32);
            let (left, top) = match caret {
                Some((x, y, bottom)) => input::place_popup(x, y, bottom, w, h, area),
                None => (area.left + (area.right - area.left - w) / 2, area.top + ((area.bottom - area.top - h) / 3).max(0)),
            };
            PixelRect { x: left, y: top, w: w as u32, h: h as u32 }
        });
        let spec = WindowSpec { title: "Typemark: fill in".into(), rect, kind: WindowKind::Panel, focus: true };
        let content = FillForm::new(&fill.name, &fill.text, fill.pending.found.capture_values(), fill.copy);
        match self.host.open(el, spec, Box::new(content), &mut self.shared, &mut self.events) {
            Ok(id) => {
                if self.live
                    && let Some(hwnd) = self.host.hwnd(id)
                {
                    input::bring_to_front(hwnd);
                }
                fill.window = Some(id);
                self.fill = Some(fill);
            }
            Err(e) => {
                self.log(format_args!("couldn't open the fill-in form: {e}"));
                give_back(&fill.pending);
            }
        }
    }

    /// The form was answered: close it, go back to the app (unless another window was
    /// clicked), and finish once that app has the focus.
    fn form_done(&mut self, values: Option<HashMap<String, String>>, refocus: bool) {
        let Some(mut fill) = self.fill.take() else { return };
        if let Some(id) = fill.window.take() {
            self.host.close(id);
        }
        if !self.live {
            println!("FORM {} {}", fill.name, values.as_ref().map_or("cancelled".to_string(), |v| format!("{:?}", values_sorted(v))));
            return;
        }
        if fill.copy {
            if let Some(values) = values {
                self.copy(&fill, &values);
            }
            if refocus && let Some(hwnd) = self.manager.and_then(|id| self.host.hwnd(id)) {
                input::bring_to_front(hwnd);
            }
            return;
        }
        if !refocus {
            self.log(format_args!("{:?} not expanded: another window was clicked while the form was open", fill.name));
            return;
        }
        fill.values = values;
        self.refocus_then_finish(fill);
    }

    /// Gives the focus back to the window `fill` came from, and finishes a moment later.
    fn refocus_then_finish(&mut self, fill: Fill) {
        input::bring_to_front(windows::Win32::Foundation::HWND(fill.pending.window as *mut _));
        self.fill = Some(fill);
        self.scheduler.add(Instant::now() + REFOCUS_AFTER, TypeEvent::FinishFill);
    }

    /// Types the snippet with the values from the form, or puts back the held key if the form
    /// was cancelled, once the app it was typed in has the focus again.
    fn finish_fill(&mut self) {
        let Some(fill) = self.fill.take_if(|f| f.window.is_none()) else { return };
        if input::foreground_window().map(|h| h.0 as isize) != Some(fill.pending.window) {
            self.log(format_args!("{:?} not expanded: its window didn't take the focus back", fill.name));
            return;
        }
        if drawer_win::focus::focus_is_password() {
            self.log(format_args!("{:?} not expanded: a password field", fill.name));
            return;
        }
        match &fill.values {
            Some(values) => self.insert(&fill, values),
            None => {
                self.log(format_args!("{:?} left as typed: the form was cancelled", fill.name));
                give_back(&fill.pending);
            }
        }
    }

    /// Deletes the abbreviation and types (or pastes) the snippet's text.
    fn insert(&mut self, fill: &Fill, values: &HashMap<String, String>) {
        let pending = &fill.pending;
        let name = &fill.name;
        let mut values = values.clone();
        values.extend(pending.found.capture_values());
        let rendered = render(&fill.text, &LocalTime::now(), &self.shared.formats, &mut || clipboard::read(None, 0).ok().and_then(|s| s.text), &values);
        let text = apply_case(&rendered.text, pending.found.case);
        // Right away, the held key was the abbreviation's last character: it never arrived.
        let typed = pending.found.chars.saturating_sub(usize::from(pending.found.separator.is_none() && pending.held.is_some()));
        let deleted = typing::press(VK_BACK, typed);
        let mut back = rendered.cursor_back;
        let how = if let Some(path) = rich::only_image(&text) {
            back = 0;
            match image::open(&path) {
                Ok(img) if self.paste(vec![Data::Image(&img.to_rgba8(), 1.0)]) => "pasted a picture".to_string(),
                Ok(_) => "couldn't use the clipboard for the picture".to_string(),
                Err(e) => format!("couldn't open the picture {}: {e}", path.display()),
            }
        } else if fill.formatted || rich::has_image(&text) {
            // Where the cursor goes is marked, then found again in the plain text.
            let at = text.chars().count() - back.min(text.chars().count());
            let marked: String = text.chars().take(at).chain((back > 0).then_some(rich::CURSOR_MARK)).chain(text.chars().skip(at)).collect();
            let (plain, html) = if fill.formatted { (rich::to_plain(&marked), rich::to_html(&marked)) } else { (rich::strip_images(&marked), rich::plain_to_html(&marked)) };
            back = plain.find(rich::CURSOR_MARK).map_or(0, |i| plain[i..].chars().count() - 1 - plain[i..].matches('\r').count());
            let plain = plain.replace(rich::CURSOR_MARK, "");
            let html = rich::cf_html(&html.replace(rich::CURSOR_MARK, ""));
            if self.paste(vec![Data::Text(&plain), Data::Named(HTML_FORMAT, &html)]) { "pasted formatted text".to_string() } else { "couldn't use the clipboard".to_string() }
        } else {
            let paste = text.contains('\n') || text.chars().count() > TYPE_AT_MOST;
            if paste && self.paste(vec![Data::Text(&text)]) {
                "pasted".to_string()
            } else {
                let ok = typing::type_text(&text);
                format!("typed {} characters{}", text.chars().count(), if ok { "" } else { ", but Windows refused the keys" })
            }
        };
        self.log(format_args!("expanded {name:?}: deleted {typed}{}, {how}", if deleted { "" } else { " (Windows refused the keys)" }));
        // The space or punctuation that ended the abbreviation goes after the text.
        if let Some(separator) = pending.found.separator.filter(|_| pending.held.is_some()) {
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

    /// Pastes `items` (with Clipmark's marker), keeping what was on the clipboard to put back after. False if the
    /// clipboard couldn't be used (the text is typed instead).
    fn paste(&mut self, mut items: Vec<Data>) -> bool {
        let saved = match clipboard::read(None, 64 * 1024 * 1024) {
            Ok(snapshot) => snapshot,
            Err(_) => return false,
        };
        items.push(Data::Marker(crate::CLIPMARK_MARKER));
        if clipboard::write(&items).is_err() {
            return false;
        }
        input::send_paste();
        // A second paste before the first was put back keeps the first one's saved copy.
        let written = clipboard::sequence_number();
        let saved = self.saved_clipboard.take().map_or(saved, |(first, _)| first);
        self.saved_clipboard = Some((saved, written));
        self.scheduler.add(Instant::now() + RESTORE_AFTER, TypeEvent::RestoreClipboard);
        true
    }

    /// Puts back what was on the clipboard before a snippet was pasted, unless something new
    /// was copied since. A copy marked private isn't put back: the clipboard is left empty.
    fn restore_clipboard(&mut self) {
        let Some((saved, written)) = self.saved_clipboard.take() else { return };
        if clipboard::sequence_number() != written {
            return;
        }
        let image = saved.image();
        let mut items = to_put_back(&saved, image.as_ref());
        if !items.is_empty() {
            items.push(Data::Marker(crate::CLIPMARK_MARKER));
        }
        // Nothing to put back empties the clipboard, so the snippet doesn't stay on it.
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
            if abbreviation == "suggestions" {
                content.show_suggestions();
            } else if abbreviation == "kept" {
                content.select_abbreviation(&self.shared.library, "");
            } else {
                content.select_abbreviation(&self.shared.library, &abbreviation);
            }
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
        if before.suggest && !self.shared.settings.suggest {
            // Off: what was noticed is forgotten.
            self.phrases.clear();
            self.shared.suggestions.clear();
        }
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

    /// The window the harness reports and grabs: the fill-in form if it's open, otherwise the
    /// Snippets window.
    fn harness_window(&self) -> Option<WindowId> {
        self.fill.as_ref().and_then(|f| f.window).or(self.search.map(|(id, _)| id)).or(self.manager)
    }

    fn harness_checks(&mut self) {
        if self.report_window
            && let Some(id) = self.harness_window()
            && let Some(shown) = self.host.shown_after(id)
        {
            self.report_window = false;
            let r = self.host.outer_rect(id).unwrap_or_default();
            let hwnd = self.host.hwnd(id).map_or(0, |h| h.0 as isize);
            println!("WINDOW {},{},{},{} SHOWN_MS {} HWND {hwnd}", r.x, r.y, r.w, r.h, shown.as_millis());
            if self.grab_to.is_some() {
                self.grab_at = Some(Instant::now() + Duration::from_millis(600));
            }
        }
        if let Some(at) = self.grab_at
            && Instant::now() >= at
        {
            self.grab_at = None;
            if let (Some(path), Some(hwnd)) = (self.grab_to.take(), self.harness_window().and_then(|id| self.host.hwnd(id))) {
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

/// The values sorted by name, for the harness's output.
fn values_sorted(values: &HashMap<String, String>) -> Vec<(&String, &String)> {
    let mut list: Vec<_> = values.iter().collect();
    list.sort();
    list
}

/// A snippet chosen from a list rather than typed, for the window `window` (an HWND).
fn chosen(snippet: u64, window: isize) -> Pending {
    let found = crate::matcher::Match { snippet, chars: 0, separator: None, case: crate::matcher::Case::AsIs, captures: Vec::new() };
    Pending { found, held: None, window }
}

/// Types the key held back from the app, if there was one.
fn give_back(pending: &Pending) {
    if let Some((ch, _)) = pending.held {
        retype(ch);
    }
}

/// Types a key that was held back from the app, after all.
fn retype(ch: char) -> bool {
    match ch {
        '\n' => typing::press(VK_RETURN, 1),
        '\t' => typing::press(VK_TAB, 1),
        _ => typing::type_text(&ch.to_string()),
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
            if let Some(rect) = self.search_at_start.take() {
                self.open_search(el, Some(rect));
            }
            if let Some((rect, abbreviation)) = self.form_at_start.take() {
                let snippet = self.shared.library.all().map(|(_, s)| s).find(|s| s.abbreviation == abbreviation).cloned();
                match snippet {
                    Some(snippet) => {
                        let found = crate::matcher::Match { snippet: snippet.id, chars: abbreviation.chars().count(), separator: Some(' '), case: crate::matcher::Case::AsIs, captures: Vec::new() };
                        let pending = Pending { found, held: Some((' ', 0x20)), window: 0 };
                        let fill = self.fill_for(&snippet, pending, false);
                        self.open_form(el, fill, Some(rect));
                    }
                    None => {
                        eprintln!("no snippet {abbreviation:?}");
                        el.exit();
                    }
                }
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

/// A window handle for a file dialog's owner.
struct Parent(isize);

impl winit::raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<winit::raw_window_handle::WindowHandle<'_>, winit::raw_window_handle::HandleError> {
        use winit::raw_window_handle::{HandleError, RawWindowHandle, Win32WindowHandle, WindowHandle};
        let hwnd = std::num::NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        // SAFETY: nothing is borrowed: rfd copies the raw HWND out at once (`set_parent`), and
        // a window that has since closed only makes Windows show the dialog without an owner.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(Win32WindowHandle::new(hwnd))) })
    }
}

impl winit::raw_window_handle::HasDisplayHandle for Parent {
    fn display_handle(&self) -> Result<winit::raw_window_handle::DisplayHandle<'_>, winit::raw_window_handle::HandleError> {
        Ok(winit::raw_window_handle::DisplayHandle::windows())
    }
}

/// What to put back on the clipboard after a paste: what `saved` held (`image` is its picture).
/// Nothing when an app marked it private: a password manager clears what it copied after a
/// while, but only if the clipboard hasn't changed since, so a password put back would stay,
/// and without its mark other clipboard histories would keep it.
fn to_put_back<'a>(saved: &'a clipboard::Snapshot, image: Option<&'a image::RgbaImage>) -> Vec<Data<'a>> {
    let mut items = Vec::new();
    if saved.private {
        return items;
    }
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
    if let Some(image) = image {
        items.push(Data::Image(image, 1.0));
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_copy_is_not_put_back() {
        let ordinary = clipboard::Snapshot { text: Some("hello".into()), ..Default::default() };
        assert!(matches!(to_put_back(&ordinary, None).as_slice(), [Data::Text("hello")]), "an ordinary copy is put back");
        // `clipboard::read` sets `private` for each mark (tested there) and reads nothing then;
        // even with text, a private copy gives nothing to put back.
        let private = clipboard::Snapshot { private: true, text: Some("hunter2".into()), ..Default::default() };
        assert!(to_put_back(&private, None).is_empty());
    }
}
