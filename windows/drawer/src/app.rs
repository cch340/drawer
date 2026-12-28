//! Drawer's event loop: one tray icon, one Settings window, and every tool.
//!
//! Each tool runs its own windows and logic (`cropmark::app::App`, `clipmark::app::App`).
//! Drawer owns what they share: the event loop (tool events arrive wrapped in `DrawerEvent`),
//! the graphics device (`GpuPool`), single-instance handling and links, the tray, and Settings.
//! After every event Drawer lets each tool catch up (`update`) and takes the tools' requests.

use crate::events::{AppEvent, ClipEvent, DrawerEvent, RecEvent, ShellEvent, TypeEvent};
use crate::host::{Host, LoginStore, Tools, WindowKind, WindowSpec, new_host};
use crate::migrate::{self, MUTEX, WINDOW_CLASS};
use crate::settings::{DrawerSettings, Step};
use crate::settings_window::{HEIGHT as SETTINGS_HEIGHT, MIN_SIZE as SETTINGS_MIN, Page, SettingsWindow, WIDTH as SETTINGS_WIDTH};
use crate::tray::{Tray, TrayAction};
use crate::launcher::{Answer, Feature, Item, Launcher, PREVIEW_W, SIZE as LAUNCHER_SIZE};
use crate::panel::{Panel, apps::AppList, files::FileList, preview::Previews, texts::Sources, usage::{self, Used}};
use crate::welcome::{SIZE as WELCOME_SIZE, WelcomeWindow};
use clipmark::store::Store;
use drawer_shell::Proxy;
use drawer_shell::host::GpuPool;
use drawer_shell::tool::ToolRequest;
use drawer_win::hotkeys::HotKeys;
use drawer_win::instance::{self, Instance, MessageWindow, ShellMessage};
use drawer_win::registry::{self, SOFTWARE};
use drawer_win::scheduler::Scheduler;
use drawer_win::{input, winkeys};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

/// How long the app in front gets to take the focus back before a feature chosen in the panel
/// starts over it.
const FOCUS_DELAY: Duration = Duration::from_millis(80);
/// How long Windows gets to take the panel off the screen before a picture of it is taken.
const SCREEN_DELAY: Duration = Duration::from_millis(200);

/// Runs Drawer: one instance, in the tray, until Quit.
pub fn run(args: &[String]) -> i32 {
    let link = args.iter().skip(1).find(|a| a.to_ascii_lowercase().starts_with("cropmark:")).cloned();
    if let Some(pid) = crate::install::after_pid(args) {
        // Started by the copy that just installed this one: let it quit first. It may have a
        // recording to finish.
        drawer_win::access::wait_for_exit(pid, 120_000);
    }
    let signed_in = args.iter().any(|a| a == migrate::SIGNED_IN_FLAG);
    let _guard = match instance::acquire(MUTEX) {
        Instance::Primary(guard) => guard,
        Instance::Secondary => {
            if !signed_in {
                instance::forward_to_primary(WINDOW_CLASS, link.as_deref());
            }
            return 0;
        }
    };
    let _old_names = match migrate::claim_old_names() {
        Ok(held) => held,
        Err(name) => {
            migrate::message_box(&format!(
                "{name} is running on its own. Drawer runs it now.\n\nQuit {name} (right-click its tray icon, then Quit {name}), then start Drawer again."
            ));
            return 1;
        }
    };
    drawer_win::access::allow_messages_from_ordinary_apps();
    if let Ok(exe) = std::env::current_exe() {
        crate::install::settle_in(&exe);
        let _ = cropmark::app::registry::register_link_protocol(&exe);
        if let Err(e) = migrate::move_sign_in(SOFTWARE, &exe) {
            eprintln!("couldn't move the sign-in entries to Drawer: {e}");
        }
    }
    let event_loop = match EventLoop::<DrawerEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("couldn't start: {e}");
            return 1;
        }
    };
    if drawer_win::access::has_ui_access()
        && let Err(e) = drawer_win::access::allow_com_calls_from_ordinary_apps()
    {
        // Dragging a capture out into ordinary apps won't work.
        eprintln!("couldn't let ordinary apps read what's dragged out: {e}");
    }
    let mut drawer = Drawer::new(event_loop.create_proxy(), true);
    // Opened by the person, not by Windows at sign-in, a link, or a copy that just updated.
    drawer.open_panel_at_start = !signed_in && link.is_none() && crate::install::after_pid(args).is_none();
    drawer.pending_link = link;
    match event_loop.run_app(&mut drawer) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// The tools with their real settings and history.
fn live_tools(proxy: &EventLoopProxy<DrawerEvent>, pool: &GpuPool) -> (Tools, Option<String>) {
    // Before the tools: a settings or snippets file that can't be read is replaced as they start.
    let sync = crate::sync::runner::Sync::load(Proxy::mapped(proxy.clone(), DrawerEvent::Shell));
    let crop = Proxy::mapped(proxy.clone(), DrawerEvent::Cropmark);
    let clip = Proxy::mapped(proxy.clone(), DrawerEvent::Clipmark);
    let cropmark = cropmark::app::App::new(crop, pool.clone());
    let (clipmark, problem) = match clipmark::app::App::open(clip.clone(), pool.clone()) {
        Ok(app) => (app, None),
        // Still useful: this session's clips are kept in memory.
        Err(e) => {
            let app = clipmark::app::App::new(clip, pool.clone(), Store::open_in_memory(), clipmark::settings::Settings::path(false), true);
            (app, Some(e))
        }
    };
    let typemark = typemark::app::App::open(Proxy::mapped(proxy.clone(), DrawerEvent::Typemark), pool.clone());
    let screenmark = screenmark::app::App::open(Proxy::mapped(proxy.clone(), DrawerEvent::Screenmark), pool.clone());
    let settings = DrawerSettings::load(&DrawerSettings::path(false));
    let shell = || Proxy::mapped(proxy.clone(), DrawerEvent::Shell);
    let used = Used::load(&Used::path(), &settings.recent);
    let panel = Panel { apps: AppList::new(shell()), files: FileList::new(shell()), previews: Previews::new(shell()), used, ..Default::default() };
    (Tools { cropmark, clipmark, typemark, screenmark, panel, settings, login: LoginStore::Registry, updates: crate::updates::Updates::new(), open_key: Default::default(), sync }, problem)
}

/// Tools for the harness and tests: Cropmark's and Typemark's settings in `dir`, a sample
/// history in memory, the example snippets, and a local "Open at login". Nothing touches the
/// real settings, history, snippets or registry, and nothing watches the keyboard.
pub(crate) fn harness_tools_with(
    crop: Proxy<AppEvent>,
    clip: Proxy<ClipEvent>,
    typ: Proxy<TypeEvent>,
    rec: Proxy<RecEvent>,
    pool: GpuPool,
    settings: DrawerSettings,
    dir: &Path,
) -> Tools {
    let cropmark = cropmark::app::App::with_settings(crop, pool.clone(), dir.join("cropmark.json"));
    let clipmark = clipmark::app::App::new(clip, pool.clone(), clipmark::debug::sample_store(), dir.join("clipmark.json"), false);
    let typemark = typemark::app::App::new(typ, pool.clone(), dir.join("typemark.json"), dir.join("snippets.json"), false);
    let screenmark = screenmark::app::App::new(rec, pool, dir.join("screenmark.json"), false);
    Tools { cropmark, clipmark, typemark, screenmark, settings, login: LoginStore::Local(false), updates: Default::default(), open_key: Default::default(), sync: Default::default(), panel: Default::default() }
}

/// [`harness_tools_with`] for tests, with no event loop to send to.
#[cfg(test)]
pub(crate) fn harness_tools(settings: DrawerSettings, dir: &Path) -> Tools {
    harness_tools_with(Proxy::from_fn(|_| true), Proxy::from_fn(|_| true), Proxy::from_fn(|_| true), Proxy::from_fn(|_| true), GpuPool::default(), settings, dir)
}

pub struct Drawer {
    host: Host,
    pub(crate) tools: Tools,
    events: Vec<ShellEvent>,
    shell_proxy: Proxy<ShellEvent>,
    /// Receives links and launches from second copies, and theme changes.
    _message_window: Option<MessageWindow>,
    tray: Option<Tray>,
    settings_path: PathBuf,
    saved_settings: DrawerSettings,
    pub(crate) pending_link: Option<String>,
    /// Shown once the loop runs (the history couldn't be opened).
    pending_problem: Option<String>,
    scheduler: Scheduler<ShellEvent>,
    settings_window: Option<WindowId>,
    /// The panel, while it's open, and the window it opened over.
    launcher: Option<(WindowId, Option<HWND>)>,
    /// Where the panel was before a preview made it wider.
    panel_x: Option<i32>,
    /// The window a new install starts with, while it's open.
    welcome_window: Option<WindowId>,
    /// Harness: open it at start, at this position.
    pub(crate) welcome_at_start: Option<(i32, i32)>,
    /// Show the panel once Drawer has started.
    pub(crate) open_panel_at_start: bool,
    /// Harness: open this panel at start, at this position.
    pub(crate) launcher_at_start: Option<(Launcher, (i32, i32))>,
    /// Harness: list the text actions on the Shortcuts page (`--actions`).
    pub(crate) show_actions_at_start: bool,
    /// Settings › Sync opens asking to disconnect (`leaving`), or with the earlier versions.
    pub(crate) sync_at_start: Option<String>,
    /// Harness: start scrolled down this far (`--scroll`, in points).
    pub(crate) scroll_at_start: Option<f32>,
    started: bool,
    /// False for the harness: no tray, message window, saved settings or shortcuts.
    live: bool,
    menu_dirty: bool,
    /// The collections last given to Cropmark (share_collections).
    shared_collections: Vec<cropmark::split::Collection>,
    /// Harness: open Settings on this page at start, at this position.
    pub(crate) open_at_start: Option<(Page, (i32, i32))>,
    /// The harness: open Settings' Export panel (`None`) or Import on a file's bytes.
    pub(crate) transfer_at_start: Option<Option<Vec<u8>>>,
    /// Harness: print Settings' `WINDOW` line once it's shown.
    pub(crate) report_window: bool,
    /// Harness: save an image of Settings here, at `grab_at` (set once it's shown).
    pub(crate) grab_to: Option<PathBuf>,
    grab_at: Option<Instant>,
    /// Harness: quit at this time.
    pub(crate) quit_at: Option<Instant>,
    /// Harness: destroy the graphics device at this time (`--lose-gpu-after`).
    pub(crate) lose_gpu_at: Option<Instant>,
    /// Harness: the device generation last printed.
    gpu_generation: Option<u64>,
}

impl Drawer {
    pub(crate) fn new(proxy: EventLoopProxy<DrawerEvent>, live: bool) -> Drawer {
        let pool = GpuPool::default();
        let shell_proxy = Proxy::mapped(proxy.clone(), DrawerEvent::Shell);
        // Before the tools make their folders.
        let new_here = live && crate::install::is_new_here();
        let (tools, problem) = if live {
            live_tools(&proxy, &pool)
        } else {
            let crop = Proxy::mapped(proxy.clone(), DrawerEvent::Cropmark);
            let clip = Proxy::mapped(proxy.clone(), DrawerEvent::Clipmark);
            let typ = Proxy::mapped(proxy.clone(), DrawerEvent::Typemark);
            let rec = Proxy::mapped(proxy.clone(), DrawerEvent::Screenmark);
            let dir = std::env::temp_dir().join("drawer-harness");
            let _ = std::fs::remove_dir_all(&dir);
            (harness_tools_with(crop, clip, typ, rec, pool.clone(), DrawerSettings::default(), &dir), None)
        };
        // Before any window is styled.
        drawer_shell::theme::set_appearance(tools.settings.appearance());
        let message_window = live.then(|| {
            let proxy = shell_proxy.clone();
            instance::create_message_window(WINDOW_CLASS, "Drawer", move |message| {
                let event = match message {
                    ShellMessage::Link(link) => ShellEvent::Link(link),
                    ShellMessage::AlreadyRunning => ShellEvent::AlreadyRunning,
                    ShellMessage::ThemeChanged => ShellEvent::ThemeChanged,
                    ShellMessage::Quit => ShellEvent::Quit,
                    ShellMessage::HotKey(_) => ShellEvent::HotKey,
                    // Drawer itself doesn't watch the clipboard.
                    ShellMessage::ClipboardChanged => return,
                };
                let _ = proxy.send_event(event);
            })
        });
        let mut drawer = Drawer {
            host: new_host(shell_proxy.clone(), pool),
            saved_settings: tools.settings.clone(),
            tools,
            events: Vec::new(),
            shell_proxy,
            _message_window: message_window,
            tray: None,
            settings_path: DrawerSettings::path(false),
            pending_link: None,
            pending_problem: problem,
            scheduler: Scheduler::new(),
            settings_window: None,
            launcher: None,
            panel_x: None,
            welcome_window: None,
            welcome_at_start: None,
            open_panel_at_start: false,
            launcher_at_start: None,
            show_actions_at_start: false,
            sync_at_start: None,
            scroll_at_start: None,
            started: false,
            live,
            menu_dirty: false,
            shared_collections: Vec::new(),
            open_at_start: None,
            transfer_at_start: None,
            report_window: false,
            grab_to: None,
            grab_at: None,
            quit_at: None,
            lose_gpu_at: None,
            gpu_generation: None,
        };
        if new_here {
            // Differs from `saved_settings`, so it's saved, and a restart comes back to it.
            drawer.tools.settings.welcome = Some(Step::Welcome);
        }
        let on = drawer.tools.settings.clone();
        drawer.tools.set_cropmark_enabled(on.cropmark);
        drawer.tools.set_clipmark_enabled(on.clipmark);
        drawer.tools.set_typemark_enabled(on.typemark);
        drawer.tools.set_screenmark_enabled(on.screenmark);
        drawer
    }

    fn start(&mut self, el: &ActiveEventLoop) {
        self.started = true;
        self.tools.cropmark.start();
        self.tools.clipmark.start();
        self.tools.typemark.start();
        self.tools.screenmark.start();
        if self.live {
            self.tools.panel.apps.refresh();
            if self.tools.settings.panel_files {
                self.tools.panel.files.refresh();
            }
            match Tray::new(&mut self.tools, registry::taskbar_is_light()) {
                Ok(tray) => self.tray = Some(tray),
                Err(e) => eprintln!("{e}"),
            }
            install_menu_handler(self.shell_proxy.clone());
            // After the tools have theirs.
            self.tools.open_key.keys = self._message_window.as_ref().map(|w| HotKeys::new(w.hwnd()));
            self.tools.open_key.register(&self.tools.settings);
            // The menu shows it.
            self.menu_dirty = true;
            let asked = self.start_updates();
            // Also at sign-in and after the restart a permission needs, but not over a capture
            // that a link starts: it then opens with the panel.
            if self.tools.settings.welcome.is_some() && self.pending_link.is_none() {
                self.open_panel_at_start = false;
                self.open_welcome(None, el);
            }
            if std::mem::take(&mut self.open_panel_at_start) && !asked {
                self.open_launcher(Launcher::default(), None, None, el);
            }
        }
        if let Some(at) = self.welcome_at_start.take() {
            self.open_welcome(Some(at), el);
            if self.sync_at_start.is_some()
                && let Some(win) = self.welcome_window.and_then(|id| self.host.content_mut::<WelcomeWindow>(id))
            {
                win.show_sync();
            }
            let proxy = self.shell_proxy.clone();
            if let (Some(id), Some(data)) = (self.welcome_window, self.transfer_at_start.take().flatten())
                && let Some(transfer) = self.transfer_in(id)
            {
                transfer.file_read(Ok(data), Some(&proxy), id);
            }
        }
        if let Some((launcher, at)) = self.launcher_at_start.take() {
            self.open_launcher(launcher, None, Some(at), el);
        }
        if let Some(link) = self.pending_link.take() {
            self.route_link(link);
        }
        if let Some(problem) = self.pending_problem.take() {
            use cropmark::ui::toast::{ToastContent, glyphs};
            let toast = ToastContent::new("Couldn't open the clipboard history", glyphs::WARNING).detail(format!("{problem}. Clips are kept until Drawer quits."));
            self.tools.cropmark.toast(toast);
        }
        if let Some((page, (x, y))) = self.open_at_start.take() {
            self.open_settings(page, Some((x, y)), el);
            if let Some(win) = self.settings_window.and_then(|id| self.host.content_mut::<SettingsWindow>(id)) {
                win.show_actions = self.show_actions_at_start;
                match self.sync_at_start.as_deref() {
                    Some("leaving") => win.sync.leaving = Some(false),
                    Some("versions") => win.sync.versions = Some(self.tools.sync.versions()),
                    _ => {}
                }
                win.scroll_to = self.scroll_at_start;
            }
            if let Some(start) = self.transfer_at_start.take()
                && let Some(id) = self.settings_window
            {
                let proxy = self.shell_proxy.clone();
                if let Some(win) = self.host.content_mut::<SettingsWindow>(id) {
                    match start {
                        None => win.transfer.start_export(),
                        Some(data) => win.transfer.file_read(Ok(data), Some(&proxy), id),
                    }
                }
            }
        }
    }

    /// The second time Drawer starts, it asks whether to look for new versions once a day.
    /// Returns whether it's asking.
    fn start_updates(&mut self) -> bool {
        if !self.tools.updates.on {
            return false;
        }
        // Not while the PC is still busy signing in.
        self.scheduler.add(Instant::now() + Duration::from_secs(60), ShellEvent::DailyCheck);
        // The welcome window asks, and may restart Drawer.
        if self.tools.settings.welcome.is_some() {
            return false;
        }
        if !std::mem::replace(&mut self.tools.settings.started_before, true) || self.tools.settings.daily_updates.is_some() {
            return false;
        }
        let proxy = self.shell_proxy.clone();
        std::thread::spawn(move || {
            use windows::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONQUESTION, MB_YESNO};
            let yes = migrate::ask(
                "Look for a new version of Drawer once a day?\n\nIt asks GitHub for the newest version and sends nothing about you. Nothing is installed until you say so. You can change this in Settings › About.",
                MB_YESNO | MB_ICONQUESTION,
            ) == IDYES;
            let _ = proxy.send_event(ShellEvent::DailyUpdates(yes));
        });
        true
    }

    /// Sync works on all the tools, and is kept with them for Settings to show.
    fn with_sync<R>(&mut self, act: impl FnOnce(&mut crate::sync::runner::Sync, &mut Tools) -> R) -> R {
        let mut sync = std::mem::take(&mut self.tools.sync);
        let result = act(&mut sync, &mut self.tools);
        self.tools.sync = sync;
        result
    }

    /// Settings, and the welcome window, which shows some of the same.
    fn repaint_settings(&self) {
        for id in [self.settings_window, self.welcome_window].into_iter().flatten() {
            self.host.request_repaint(id);
        }
    }

    fn route_link(&mut self, link: String) {
        if link.to_ascii_lowercase().starts_with("cropmark:") {
            self.tools.cropmark.push(AppEvent::Link(link));
        }
    }

    fn handle(&mut self, event: ShellEvent, el: &ActiveEventLoop) {
        match event {
            ShellEvent::Wake => {}
            ShellEvent::CloseWindow(id) => {
                self.host.close(id);
                if self.settings_window == Some(id) {
                    self.settings_window = None;
                }
                self.launcher.take_if(|(open, _)| *open == id);
                if self.welcome_window.take_if(|open| *open == id).is_some() {
                    // Clipmark and Typemark may have started.
                    self.menu_dirty = true;
                }
            }
            ShellEvent::Repaint(id) => self.host.request_repaint(id),
            ShellEvent::GpuLost(generation) => self.host.gpu_lost(generation),
            ShellEvent::Menu(id) => match self.tray.as_ref().and_then(|t| t.action(&id)) {
                Some(TrayAction::Open) => self.open_launcher(Launcher::default(), None, None, el),
                Some(TrayAction::Settings) => self.open_settings(Page::General, None, el),
                Some(TrayAction::About) => self.open_settings(Page::About, None, el),
                Some(TrayAction::Quit) => el.exit(),
                Some(TrayAction::CheckForUpdates) => {
                    self.open_settings(Page::About, None, el);
                    self.events.push(ShellEvent::CheckForUpdates);
                }
                Some(TrayAction::Update) => self.open_settings(Page::About, None, el),
                // A tool's item (or a Cropmark pin's): each tool knows its own.
                None => {
                    self.tools.cropmark.push(AppEvent::Menu(id.clone()));
                    self.tools.clipmark.push(ClipEvent::Menu(id.clone()));
                    self.tools.typemark.push(TypeEvent::Menu(id.clone()));
                    self.tools.screenmark.push(RecEvent::Menu(id));
                }
            },
            ShellEvent::Link(link) => self.route_link(link),
            // What's in front is what Drawer was opened from (Start, a folder), not an app to go back to.
            ShellEvent::AlreadyRunning => self.open_launcher(Launcher::default(), None, None, el),
            ShellEvent::HotKey if self.launcher.is_some() => self.launcher_done(None, true, el),
            ShellEvent::HotKey => self.open_launcher(Launcher::default(), input::foreground_window(), None, el),
            ShellEvent::LauncherDone { answer, refocus } => self.launcher_done(answer.map(|a| *a), refocus, el),
            ShellEvent::PanelPreview(on) => self.widen_panel(on),
            ShellEvent::PanelChanged => {
                if let Some((id, _)) = self.launcher {
                    self.host.request_repaint(id);
                }
            }
            ShellEvent::OpenFailed { name, why } => {
                use cropmark::ui::toast::{ToastContent, glyphs};
                self.tools.cropmark.toast(ToastContent::new(format!("Couldn't open {name}"), glyphs::WARNING).detail(why));
            }
            ShellEvent::Start(feature) => self.start_feature(feature, el),
            ShellEvent::ThemeChanged => {
                if let Some(tray) = &mut self.tray {
                    tray.set_light_taskbar(registry::taskbar_is_light());
                }
                // Windows' light or dark mode, or its accent color, may be what windows follow.
                self.apply_appearance();
            }
            ShellEvent::FolderChosen { window, path } => {
                if self.host.is_open(window)
                    && let Some(win) = self.host.content_mut::<SettingsWindow>(window)
                {
                    win.folder_picked(path, &mut self.tools);
                    self.host.request_repaint(window);
                }
            }
            ShellEvent::TransferRead { window, data } => {
                let proxy = self.shell_proxy.clone();
                if let Some(transfer) = self.transfer_in(window) {
                    transfer.file_read(data, Some(&proxy), window);
                    self.host.request_repaint(window);
                }
            }
            ShellEvent::TransferOpened { window, result } => {
                if let Some(transfer) = self.transfer_in(window) {
                    transfer.opened(*result);
                    self.host.request_repaint(window);
                }
            }
            ShellEvent::TransferWritten { window, result } => {
                if self.host.is_open(window)
                    && let Some(win) = self.host.content_mut::<SettingsWindow>(window)
                {
                    win.transfer.written(result);
                    self.host.request_repaint(window);
                }
            }
            ShellEvent::SetUpAccess => {
                let proxy = self.shell_proxy.clone();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(ShellEvent::AccessSetUp(crate::install::set_up_as_administrator()));
                });
            }
            ShellEvent::AccessSetUp(result) => {
                // Installed: hand over to the copy in Program Files, which waits for this one.
                let result = result.and_then(|()| crate::install::start_installed().map_err(Some));
                match result {
                    Ok(()) => el.exit(),
                    Err(why) => {
                        if let Some(id) = self.welcome_window
                            && let Some(win) = self.host.content_mut::<WelcomeWindow>(id)
                        {
                            win.access_failed(why.clone());
                            self.host.request_repaint(id);
                        }
                        if let Some(id) = self.settings_window
                            && let Some(win) = self.host.content_mut::<SettingsWindow>(id)
                        {
                            win.access_failed(why);
                            self.host.request_repaint(id);
                        }
                    }
                }
            }
            ShellEvent::Quit => el.exit(),
            ShellEvent::Sync(ask) => {
                self.with_sync(|sync, tools| sync.asked(ask, tools));
                self.repaint_settings();
            }
            ShellEvent::SyncAnswered(job, answer) => {
                self.with_sync(|sync, tools| sync.answered(job, *answer, tools));
                self.repaint_settings();
            }
            ShellEvent::CheckForUpdates => {
                self.tools.updates.check(false, self.shell_proxy.clone());
                self.repaint_settings();
            }
            // The next look at whether it's due is within the hour.
            ShellEvent::DailyUpdates(on) => self.tools.settings.daily_updates = Some(on),
            ShellEvent::DailyCheck => {
                self.scheduler.add(Instant::now() + Duration::from_secs(60 * 60), ShellEvent::DailyCheck);
                let now = crate::updates::now();
                let settings = &mut self.tools.settings;
                if settings.daily_updates == Some(true) && crate::updates::is_due(settings.last_update_check, now) && !self.tools.updates.busy() {
                    settings.last_update_check = now;
                    self.tools.updates.check(true, self.shell_proxy.clone());
                }
            }
            ShellEvent::UpdateChecked { daily, result } => {
                if let Some(version) = self.tools.updates.checked(daily, *result) {
                    use cropmark::ui::toast::{ToastContent, glyphs};
                    let toast = ToastContent::new(format!("Drawer {version} is available"), glyphs::INFO).detail("Update from Drawer's menu, when it suits you");
                    self.tools.cropmark.toast(toast.duration(Duration::from_secs(5)));
                }
                self.menu_dirty = true;
                self.repaint_settings();
            }
            ShellEvent::InstallUpdate => {
                self.tools.updates.install(self.shell_proxy.clone());
                self.repaint_settings();
            }
            ShellEvent::UpdateProgress(p) => {
                self.tools.updates.progress(p);
                self.repaint_settings();
            }
            ShellEvent::UpdateInstalled(result) => match result {
                // The new one has started, and waits for this one to quit.
                Ok(()) => el.exit(),
                Err(why) => {
                    self.tools.updates.failed(why);
                    self.repaint_settings();
                }
            },
            ShellEvent::RestartExplorer => {
                winkeys::restart_explorer();
                // Explorer lets go of Win+V and Win+S as it quits; try again while it comes back.
                for seconds in [2, 4, 7, 12] {
                    self.scheduler.add(Instant::now() + Duration::from_secs(seconds), ShellEvent::RegisterAgain);
                }
            }
            ShellEvent::RegisterAgain => self.tools.retry_win_keys(),
        }
    }

    /// Opens Settings on `page` (centered on the monitor under the pointer, or at `at`), or
    /// brings the open one forward on that page.
    fn open_settings(&mut self, page: Page, at: Option<(i32, i32)>, el: &ActiveEventLoop) {
        if let Some(id) = self.settings_window.filter(|id| self.host.is_open(*id)) {
            if let Some(win) = self.host.content_mut::<SettingsWindow>(id) {
                win.set_page(page);
            }
            if let Some(w) = self.host.winit(id) {
                w.set_minimized(false);
                w.focus_window();
            }
            self.host.request_repaint(id);
            return;
        }
        let (cx, cy) = input::cursor_position();
        let (area, scale) = input::work_area_at(cx, cy);
        // Never bigger than the work area (a small or zoomed screen).
        let w = ((SETTINGS_WIDTH * scale).round() as i32).min(area.right - area.left);
        let h = ((SETTINGS_HEIGHT * scale).round() as i32).min(area.bottom - area.top);
        let (x, y) = at.unwrap_or((
            area.left + (area.right - area.left - w) / 2,
            area.top + ((area.bottom - area.top - h) / 2 - (30.0 * scale) as i32).max(0),
        ));
        let spec = WindowSpec {
            title: "Drawer Settings".into(),
            rect: drawer_shell::PixelRect { x, y, w: w as u32, h: h as u32 },
            kind: WindowKind::Normal {
                min_size: (((SETTINGS_MIN.0 * scale).round() as i32).min(w) as u32, ((SETTINGS_MIN.1 * scale).round() as i32).min(h) as u32),
                resizable: true,
            },
            focus: self.live,
        };
        let content = SettingsWindow::new(page).with_proxy(self.shell_proxy.clone());
        match self.host.open(el, spec, Box::new(content), &mut self.tools, &mut self.events) {
            Ok(id) => self.settings_window = Some(id),
            Err(e) => {
                use cropmark::ui::toast::{ToastContent, glyphs};
                self.tools.cropmark.toast(ToastContent::new("Couldn't open Settings", glyphs::WARNING).detail(e));
            }
        }
    }

    /// Import, in whichever window it was started: Settings or the welcome window.
    fn transfer_in(&mut self, window: WindowId) -> Option<&mut crate::transfer_ui::TransferUi> {
        if self.welcome_window == Some(window) {
            return self.host.content_mut::<WelcomeWindow>(window).map(|w| &mut w.transfer);
        }
        self.host.content_mut::<SettingsWindow>(window).map(|w| &mut w.transfer)
    }

    /// Opens the window a new install starts with, in the middle of the screen (or at `at`), or
    /// brings it forward.
    fn open_welcome(&mut self, at: Option<(i32, i32)>, el: &ActiveEventLoop) {
        if let Some(id) = self.welcome_window {
            if let Some(w) = self.host.winit(id) {
                w.set_minimized(false);
            }
            if let Some(hwnd) = self.host.hwnd(id) {
                input::bring_to_front(hwnd);
            }
            return;
        }
        let (cx, cy) = input::cursor_position();
        let (area, scale) = input::work_area_at(cx, cy);
        let w = ((WELCOME_SIZE.0 * scale).round() as i32).min(area.right - area.left);
        let h = ((WELCOME_SIZE.1 * scale).round() as i32).min(area.bottom - area.top);
        let (x, y) = at.unwrap_or((area.left + (area.right - area.left - w) / 2, area.top + ((area.bottom - area.top - h) / 2 - (30.0 * scale) as i32).max(0)));
        let spec = WindowSpec {
            title: "Drawer".into(),
            rect: drawer_shell::PixelRect { x, y, w: w as u32, h: h as u32 },
            kind: WindowKind::Normal { min_size: (w as u32, h as u32), resizable: false },
            focus: self.live,
        };
        let content = WelcomeWindow::new(self.shell_proxy.clone());
        match self.host.open(el, spec, Box::new(content), &mut self.tools, &mut self.events) {
            Ok(id) => {
                self.welcome_window = Some(id);
                if self.live
                    && let Some(hwnd) = self.host.hwnd(id)
                {
                    input::bring_to_front(hwnd);
                }
            }
            Err(e) => {
                // Drawer mustn't wait for a window nobody can see.
                eprintln!("couldn't open the welcome window: {e}");
                self.tools.finish_welcome();
            }
        }
    }

    /// Makes room beside the panel's list for a preview, or takes it away. The list stays where it
    /// is, unless the preview would go off the screen.
    fn widen_panel(&mut self, on: bool) {
        let Some((id, _)) = self.launcher else { return };
        let (Some(window), Some(now)) = (self.host.winit(id), self.host.outer_rect(id)) else { return };
        let (area, scale) = input::work_area_at(now.x + now.w as i32 / 2, now.y);
        let x = if on { now.x } else { self.panel_x.take().unwrap_or(now.x) };
        if on {
            self.panel_x = Some(now.x);
        }
        let wide = ((LAUNCHER_SIZE.0 + if on { PREVIEW_W } else { 0.0 }) * scale).round() as i32;
        let wide = wide.min(area.right - area.left);
        let x = if on { x.min(area.right - wide).max(area.left) } else { x };
        window.set_outer_position(winit::dpi::PhysicalPosition::new(x, now.y));
        let _ = window.request_inner_size(winit::dpi::PhysicalSize::new(wide as u32, now.h));
        self.host.request_repaint(id);
    }

    /// Reads what the panel finds: apps and files for this time and the next, and the texts that are
    /// on in Settings for this time only.
    fn read_for_panel(&mut self) {
        let Tools { settings, clipmark, typemark, panel, .. } = &mut self.tools;
        panel.apps.refresh();
        if settings.panel_files {
            panel.files.refresh();
        }
        let snippets = (settings.typemark && settings.panel_snippets).then(|| typemark.library());
        let clips = (settings.clipmark && settings.panel_clips).then(|| clipmark.clips());
        panel.texts.prepare(Sources::new(snippets, clips), self.shell_proxy.clone());
    }

    /// Opens the panel on the monitor under the pointer (or at `at`), above the middle. `target`
    /// is the window that gets the focus back.
    fn open_launcher(&mut self, content: Launcher, target: Option<HWND>, at: Option<(i32, i32)>, el: &ActiveEventLoop) {
        if let Some(hwnd) = self.launcher.and_then(|(id, _)| self.host.hwnd(id)) {
            input::bring_to_front(hwnd);
            return;
        }
        // A new install is set up first.
        if self.tools.settings.welcome.is_some() {
            self.open_welcome(None, el);
            return;
        }
        let (cx, cy) = input::cursor_position();
        let (area, scale) = input::work_area_at(cx, cy);
        let (w, h) = ((LAUNCHER_SIZE.0 * scale).round() as i32, (LAUNCHER_SIZE.1 * scale).round() as i32);
        let (x, y) = at.unwrap_or((area.left + (area.right - area.left - w) / 2, area.top + ((area.bottom - area.top - h) / 3).max(0)));
        let spec = WindowSpec {
            title: "Drawer".into(),
            rect: drawer_shell::PixelRect { x, y, w: w as u32, h: h as u32 },
            kind: WindowKind::Panel,
            focus: self.live,
        };
        self.read_for_panel();
        // A recording that's running mustn't show it, nor captures the clips in it.
        let hidden = self.tools.screenmark.recording().is_some() || self.tools.panel_hides_clips();
        match self.host.open_with(el, spec, Box::new(content), &mut self.tools, &mut self.events, |hwnd| drawer_win::exclude::set_excluded(hwnd, hidden)) {
            Ok(id) => {
                self.launcher = Some((id, target));
                self.panel_x = None;
                self.tools.typemark.set_panel(self.host.hwnd(id).map(|h| h.0 as isize));
                if self.live
                    && let Some(hwnd) = self.host.hwnd(id)
                {
                    input::bring_to_front(hwnd);
                }
            }
            Err(e) => {
                use cropmark::ui::toast::{ToastContent, glyphs};
                self.tools.cropmark.toast(ToastContent::new("Couldn't open Drawer's panel", glyphs::WARNING).detail(e));
            }
        }
    }

    /// The panel was answered: closes it, gives the focus back if that's needed, and starts or
    /// opens what was chosen.
    fn launcher_done(&mut self, answer: Option<Answer>, refocus: bool, el: &ActiveEventLoop) {
        let Some((id, target)) = self.launcher.take() else { return };
        self.tools.typemark.set_panel(None);
        self.tools.panel.texts.clear();
        self.tools.panel.previews.clear();
        if !self.live {
            println!(
                "CHOSE {}",
                match answer {
                    None => "nothing".into(),
                    Some(Answer::Show { name, .. }) => format!("to show {name}"),
                    Some(Answer::Choose(Item::Feature(entry))) => entry.feature.key(),
                    Some(Answer::Choose(item)) => item.name(),
                }
            );
            self.host.close(id);
            return;
        }
        if let Some(Answer::Choose(item)) = &answer
            && let Some(key) = item.key()
        {
            self.tools.panel.used.note(&key, usage::now());
        }
        let mut copy = None;
        let feature = match answer {
            Some(Answer::Choose(Item::Feature(entry))) => Some(entry.feature),
            Some(Answer::Choose(Item::Answer { copied, .. })) => {
                copy = Some(copied);
                None
            }
            Some(Answer::Choose(item @ (Item::Snippet(_) | Item::Clip(_) | Item::SearchClips(_)))) => {
                self.host.close(id);
                self.put_in(item, target.filter(|t| input::is_window(*t)));
                return;
            }
            Some(answer) => {
                self.open_chosen(answer);
                // What was opened comes forward, not the app behind.
                self.host.close(id);
                return;
            }
            None => None,
        };
        if let Some(feature) = feature {
            if feature.sees_screen()
                && let Some(hwnd) = self.host.hwnd(id)
            {
                // In case Windows is still fading it out when the picture is taken.
                drawer_win::exclude::set_excluded(hwnd, true);
            }
            if !feature.over_app() {
                // While the panel still has the focus, so the new window may take it.
                self.start_feature(feature, el);
                self.host.close(id);
                return;
            }
        }
        self.host.close(id);
        if refocus && let Some(target) = target.filter(|t| input::is_window(*t)) {
            input::bring_to_front(target);
        }
        if let Some(text) = copy {
            use cropmark::ui::toast::{ToastContent, glyphs};
            let toast = match drawer_win::clipboard::copy_text(&text) {
                Ok(()) => ToastContent::new(format!("Copied {text}"), glyphs::COPY),
                Err(e) => ToastContent::new(format!("Couldn't copy {text}"), glyphs::WARNING).detail(e),
            };
            self.tools.cropmark.toast(toast);
        }
        if let Some(feature) = feature {
            let wait = if feature.sees_screen() { SCREEN_DELAY } else { FOCUS_DELAY };
            self.scheduler.add(Instant::now() + wait, ShellEvent::Start(feature));
        }
    }

    /// Has Typemark or Clipmark put what was chosen into `target`, which each gives the focus back
    /// to itself. Without one (the panel was opened from the tray), it's copied.
    fn put_in(&mut self, item: Item, target: Option<HWND>) {
        let target = target.map(|t| t.0 as isize);
        let Tools { clipmark, typemark, cropmark, .. } = &mut self.tools;
        match item {
            Item::Clip(clip) => clipmark.push(ClipEvent::PasteInto { id: clip.id, target }),
            Item::SearchClips(text) => clipmark.push(ClipEvent::SearchFor { text, target }),
            Item::Snippet(snippet) => match target {
                Some(target) => typemark.push(TypeEvent::PutIn { id: snippet.id, target }),
                None => {
                    typemark.push(TypeEvent::Copy(snippet.id));
                    // Its form says so itself.
                    if !typemark.has_blanks(snippet.id) {
                        use cropmark::ui::toast::{ToastContent, glyphs};
                        cropmark.toast(ToastContent::new("Copied the snippet", glyphs::COPY).detail("Paste it where you want it"));
                    }
                }
            },
            _ => {}
        }
    }

    /// Opens an app, a file or a web page chosen in the panel. Call it while the panel still has the
    /// focus, so that what opens may take it.
    fn open_chosen(&mut self, answer: Answer) {
        use drawer_win::apps;
        apps::let_others_come_forward();
        let proxy = self.shell_proxy.clone();
        // On a thread of its own: Explorer may take a moment, and Typemark's keyboard hook can't wait.
        std::thread::spawn(move || {
            let (name, result) = match answer {
                Answer::Show { name, path } => (name, apps::show_in_folder(&path)),
                Answer::Choose(Item::File(file)) => (file.name().into(), drawer_win::search::open(file.path.as_ref())),
                Answer::Choose(Item::App(app)) => (app.name, apps::open(&app.id)),
                Answer::Choose(Item::Open { url, typed }) => (typed, apps::open_address(&url)),
                Answer::Choose(Item::Search(text, web)) => (web.title().into(), apps::open_address(&web.url(&text))),
                Answer::Choose(_) => return,
            };
            if let Err(why) = result {
                let _ = proxy.send_event(ShellEvent::OpenFailed { name, why });
            }
        });
    }

    fn start_feature(&mut self, feature: Feature, el: &ActiveEventLoop) {
        let tools = &mut self.tools;
        match feature {
            Feature::Capture(command) => tools.cropmark.push(AppEvent::Run { command, delay: Duration::ZERO, countdown: 0 }),
            Feature::History => tools.clipmark.push(ClipEvent::ShowPopup),
            Feature::TextActions => tools.clipmark.push(ClipEvent::StartActions),
            Feature::FindSnippet => tools.typemark.push(TypeEvent::OpenSearch),
            Feature::EditSnippets => tools.typemark.push(TypeEvent::OpenSnippets),
            Feature::RecordArea => tools.screenmark.push(RecEvent::Begin { full_screen: false }),
            Feature::RecordScreen => tools.screenmark.push(RecEvent::Begin { full_screen: true }),
            Feature::StopRecording => tools.screenmark.push(RecEvent::Stop),
            Feature::PauseRecording => tools.screenmark.push(RecEvent::TogglePause),
            Feature::EditRecording => tools.screenmark.push(RecEvent::ChooseFile),
            Feature::CompressVideo => tools.screenmark.push(RecEvent::ChooseToCompress),
            Feature::RecordingsFolder => tools.screenmark.push(RecEvent::OpenFolder),
            Feature::Settings => self.open_settings(Page::General, None, el),
        }
    }

    /// Sets the look from the settings and restyles every open window, in every tool.
    fn apply_appearance(&mut self) {
        let appearance = self.tools.settings.appearance();
        if appearance == drawer_shell::theme::appearance() && self.tools.settings.theme != drawer_shell::theme::ThemeChoice::System {
            return;
        }
        drawer_shell::theme::set_appearance(appearance);
        self.host.restyle();
        self.tools.cropmark.restyle();
        self.tools.clipmark.restyle();
        self.tools.typemark.restyle();
        self.tools.screenmark.restyle();
    }

    /// Rows Cropmark split from a table go to Clipmark as a collection, or into its history
    /// when Settings › Cropmark › Split Rows says not to make one.
    fn hand_over_rows(&mut self) {
        use cropmark::ui::toast::{ToastContent, glyphs};
        for batch in self.tools.cropmark.take_row_batches() {
            if !self.tools.settings.clipmark {
                self.tools.cropmark.toast(ToastContent::new("Clipmark is off", glyphs::INFO).detail("Turn it on in Settings › General to keep rows"));
                continue;
            }
            let shortcut = self.tools.clipmark.settings().shortcut.map(|s| s.display()).unwrap_or_else(|| "the tray menu".into());
            let plural = |n: usize| if n == 1 { "" } else { "s" };
            let sent = batch.rows.len();
            if !batch.collection {
                let toast = match self.tools.clipmark.add_rows_to_history(batch.rows) {
                    Ok(n) => ToastContent::new(format!("Sent {n} row{} to Clipmark", plural(n)), glyphs::COPY)
                        .detail(format!("They're at the top of the history ({shortcut})"))
                        .duration(Duration::from_secs(4)),
                    Err(e) => ToastContent::new("Couldn't keep the rows", glyphs::WARNING).detail(e),
                };
                self.tools.cropmark.toast(toast);
                continue;
            }
            let into = batch.into.and_then(|id| self.tools.clipmark.collections().iter().find(|c| c.id == id).map(|c| (id, c.name.clone())));
            let result = match &into {
                Some((id, _)) => self.tools.clipmark.append_to_collection(*id, batch.rows),
                None => self.tools.clipmark.add_collection(&batch.name, batch.rows),
            };
            let toast = match (result, into) {
                (Ok(total), Some((_, name))) => ToastContent::new(format!("Added {sent} row{} to “{name}”", plural(sent)), glyphs::COPY)
                    .detail(format!("It has {total} row{} now · open the history ({shortcut})", plural(total)))
                    .duration(Duration::from_secs(4)),
                (Ok(n), None) => ToastContent::new(format!("Sent {n} row{} to Clipmark", plural(n)), glyphs::COPY)
                    .detail(format!("Open the history ({shortcut}) and choose “{}”", batch.name))
                    .duration(Duration::from_secs(4)),
                (Err(e), _) => ToastContent::new("Couldn't keep the rows", glyphs::WARNING).detail(e),
            };
            self.tools.cropmark.toast(toast);
        }
        self.share_collections();
    }

    /// Clipmark's Read the text again: Cropmark reads the collection's pictures, and the
    /// corrected text goes back to Clipmark.
    fn hand_over_rereads(&mut self) {
        use cropmark::ui::toast::{ToastContent, glyphs};
        for collection in self.tools.clipmark.take_rereads() {
            let Some(name) = self.tools.clipmark.collections().iter().find(|c| c.id == collection).map(|c| c.name.clone()) else { continue };
            let rows = self.tools.clipmark.collection_pictures(collection);
            self.tools.cropmark.reread_rows(cropmark::reread::Job { collection, name, rows });
        }
        for done in self.tools.cropmark.take_rereads() {
            let toast = match self.tools.clipmark.correct_rows(&done.changed) {
                Ok(0) => ToastContent::new(format!("Read “{}” again", done.name), glyphs::TEXT).detail("Nothing to correct"),
                Ok(n) => ToastContent::new(format!("Read “{}” again", done.name), glyphs::TEXT).detail(format!("Corrected the text of {n} row{}", if n == 1 { "" } else { "s" })),
                Err(e) => ToastContent::new("Couldn't correct the rows", glyphs::WARNING).detail(e),
            };
            self.tools.cropmark.toast(toast.duration(Duration::from_secs(4)));
        }
    }

    /// Clipmark's Edit on an image opens it in Cropmark's editor; the editor's Update Clip
    /// sends the finished picture back to replace the clip.
    fn hand_over_image_edits(&mut self) {
        use cropmark::ui::toast::{ToastContent, glyphs};
        for (clip, image) in self.tools.clipmark.take_image_edits() {
            if self.tools.settings.cropmark {
                self.tools.cropmark.edit_clip(clip, image);
            } else {
                self.tools.cropmark.toast(ToastContent::new("Cropmark is off", glyphs::INFO).detail("Turn it on in Settings › General to edit images"));
            }
        }
        for (clip, image) in self.tools.cropmark.take_clip_edits() {
            let toast = match self.tools.clipmark.replace_image(clip, &image) {
                Ok(()) => ToastContent::new("Updated the clip", glyphs::COPY).detail("The edited picture is in Clipmark").duration(Duration::from_secs(3)),
                Err(e) => ToastContent::new("Couldn't update the clip", glyphs::WARNING).detail(e),
            };
            self.tools.cropmark.toast(toast);
        }
    }

    /// Clipmark's Save as snippet makes a Typemark snippet of the clip's text; Clipmark offers
    /// it only while Typemark is on.
    fn hand_over_snippets(&mut self, el: &ActiveEventLoop) {
        self.tools.clipmark.set_snippets_available(self.tools.settings.typemark);
        for text in self.tools.clipmark.take_snippet_saves() {
            if self.tools.settings.typemark {
                self.tools.typemark.new_snippet_from(el, &text);
            }
        }
    }

    /// What Screenmark and Text actions have to say shows as a toast.
    fn show_messages(&mut self) {
        use cropmark::ui::toast::{ToastContent, glyphs};
        for m in self.tools.screenmark.take_messages() {
            self.tools.cropmark.toast(ToastContent::new(m.title, glyphs::WARNING).detail(m.detail).duration(Duration::from_secs(5)));
        }
        for m in self.tools.clipmark.take_messages() {
            let glyph = if m.copied { glyphs::COPY } else { glyphs::INFO };
            self.tools.cropmark.toast(ToastContent::new(m.title, glyph).detail(m.detail).duration(Duration::from_secs(3)));
        }
    }

    /// Tells Cropmark's Split into rows which collections it can add to.
    fn share_collections(&mut self) {
        let list: Vec<cropmark::split::Collection> = if self.tools.settings.clipmark {
            self.tools.clipmark.collections().iter().map(|c| cropmark::split::Collection { id: c.id, name: c.name.clone(), rows: c.rows }).collect()
        } else {
            Vec::new()
        };
        if list != self.shared_collections {
            cropmark::split::set_collections(list.clone());
            self.shared_collections = list;
        }
    }

    fn take_requests(&mut self, el: &ActiveEventLoop) {
        let crop = self.tools.cropmark.take_requests().into_iter().map(|r| (r, Page::Cropmark));
        let clip: Vec<_> = self.tools.clipmark.take_requests().into_iter().map(|r| (r, Page::Clipmark)).collect();
        let typ: Vec<_> = self.tools.typemark.take_requests().into_iter().map(|r| (r, Page::Typemark)).collect();
        let rec: Vec<_> = self.tools.screenmark.take_requests().into_iter().map(|r| (r, Page::Screenmark)).collect();
        for (request, page) in crop.collect::<Vec<_>>().into_iter().chain(clip).chain(typ).chain(rec) {
            match request {
                ToolRequest::OpenSettings => self.open_settings(page, None, el),
                ToolRequest::MenuChanged => self.menu_dirty = true,
            }
        }
    }

    fn after(&mut self, el: &ActiveEventLoop) {
        let mut tool_wake = [None; 4];
        // Handling one side's events can queue the other's; a few rounds settle it.
        for _ in 0..8 {
            let due = self.scheduler.pop_due(Instant::now());
            self.events.extend(due);
            for event in std::mem::take(&mut self.events) {
                self.handle(event, el);
            }
            tool_wake = [self.tools.cropmark.update(el), self.tools.clipmark.update(el), self.tools.typemark.update(el), self.tools.screenmark.update(el)];
            self.take_requests(el);
            self.hand_over_rows();
            self.hand_over_image_edits();
            self.hand_over_rereads();
            self.hand_over_snippets(el);
            self.show_messages();
            if self.events.is_empty() {
                break;
            }
        }
        let (sync_wake, sync_changed) = self.with_sync(|sync, tools| sync.tick(tools, Instant::now()));
        if sync_changed {
            self.repaint_settings();
        }
        if self.tools.settings != self.saved_settings {
            if self.tools.settings.appearance() != self.saved_settings.appearance() {
                self.apply_appearance();
            }
            self.saved_settings = self.tools.settings.clone();
            self.menu_dirty = true;
            if self.live
                && let Err(e) = self.tools.settings.save(&self.settings_path)
            {
                eprintln!("couldn't save Drawer's settings: {e}");
            }
        }
        if std::mem::take(&mut self.menu_dirty) {
            if let Some(tray) = &mut self.tray {
                tray.rebuild_menu(&mut self.tools);
            }
            // Settings shows the same state (shortcuts, pause).
            if let Some(id) = self.settings_window {
                self.host.request_repaint(id);
            }
        }
        self.host.repaint_due();
        self.harness_checks();
        let wake = [self.host.next_repaint(), self.scheduler.next(), self.grab_at, self.quit_at, self.lose_gpu_at, sync_wake]
            .into_iter()
            .chain(tool_wake)
            .flatten()
            .min();
        if self.quit_at.is_some_and(|t| Instant::now() >= t) {
            el.exit();
            // winit only notices the exit when it next wakes: don't wait for an event first.
            el.set_control_flow(ControlFlow::Poll);
            return;
        }
        el.set_control_flow(wake.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }

    /// Harness: print Settings' `WINDOW` line once it's shown, and grab it if asked. Prints
    /// `GPU generation N` when Settings' device changes (the tools made generation 0 as they
    /// started, so Settings shows 0 when it shares their device).
    fn harness_checks(&mut self) {
        if self.live {
            return;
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
        let window = self.launcher.map(|(id, _)| id).or(self.welcome_window).or(self.settings_window);
        if self.report_window
            && let Some(id) = window
            && let Some(shown) = self.host.shown_after(id)
        {
            self.report_window = false;
            let r = self.host.outer_rect(id).unwrap_or_default();
            let hwnd = self.host.hwnd(id).map_or(0, |h| h.0 as isize);
            let name = if self.launcher.is_some() || self.welcome_window.is_some() { "Drawer" } else { "Drawer Settings" };
            println!("WINDOW {},{},{},{} \"{name}\" SHOWN_MS {} HWND {hwnd}", r.x, r.y, r.w, r.h, shown.as_millis());
            if self.grab_to.is_some() {
                // A few frames later, once it has sized itself to its page.
                self.grab_at = Some(Instant::now() + Duration::from_millis(700));
            }
        }
        if let Some(at) = self.grab_at
            && Instant::now() >= at
        {
            self.grab_at = None;
            if let (Some(path), Some(hwnd)) = (self.grab_to.take(), window.and_then(|id| self.host.hwnd(id))) {
                match drawer_win::grab::own_window(hwnd).and_then(|img| img.save(&path).map_err(|e| e.to_string())) {
                    Ok(()) => println!("GRABBED {}", path.display()),
                    Err(e) => println!("GRAB_FAILED {e}"),
                }
            }
        }
    }
}

/// Menu choices arrive on muda's own channel; forward them into the event loop.
fn install_menu_handler(proxy: Proxy<ShellEvent>) {
    tray_icon::menu::MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: tray_icon::menu::MenuEvent| {
        let _ = proxy.send_event(ShellEvent::Menu(event.id));
    })));
}

impl ApplicationHandler<DrawerEvent> for Drawer {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if !self.started {
            self.start(el);
        }
        self.after(el);
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.tools.cropmark.owns(id) {
            self.tools.cropmark.window_event(id, event);
        } else if self.tools.typemark.owns(id) {
            self.tools.typemark.window_event(id, event);
        } else if self.tools.screenmark.owns(id) {
            self.tools.screenmark.window_event(id, event);
        } else if self.tools.clipmark.owns(id) {
            self.tools.clipmark.window_event(id, event);
        } else {
            self.host.window_event(id, event, &mut self.tools, &mut self.events);
        }
        self.after(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: DrawerEvent) {
        match event {
            DrawerEvent::Cropmark(e) => self.tools.cropmark.push(e),
            DrawerEvent::Clipmark(e) => self.tools.clipmark.push(e),
            DrawerEvent::Typemark(e) => self.tools.typemark.push(e),
            DrawerEvent::Screenmark(e) => self.tools.screenmark.push(e),
            DrawerEvent::Shell(e) => self.events.push(e),
        }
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
    fn switching_a_tool_off_and_on() {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("app-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut tools = harness_tools(DrawerSettings::default(), &dir);
        tools.set_clipmark_enabled(false);
        assert!(!tools.settings.clipmark && !tools.clipmark.enabled());
        tools.set_cropmark_enabled(false);
        assert!(!tools.cropmark.enabled());
        tools.set_clipmark_enabled(true);
        assert!(tools.clipmark.enabled() && tools.settings.clipmark);
        assert!(tools.typemark.enabled(), "Typemark is on by default");
        tools.set_typemark_enabled(false);
        assert!(!tools.typemark.enabled() && !tools.settings.typemark);
        tools.set_screenmark_enabled(false);
        assert!(!tools.screenmark.enabled() && !tools.settings.screenmark);
    }

    #[test]
    fn nothing_is_watched_until_the_welcome_window_is_done() {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("welcome-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut tools = harness_tools(DrawerSettings { welcome: Some(Step::Tools), ..Default::default() }, &dir);
        tools.set_clipmark_enabled(true);
        tools.set_typemark_enabled(true);
        assert!(tools.settings.clipmark && tools.settings.typemark, "chosen");
        assert!(!tools.clipmark.enabled() && !tools.typemark.enabled(), "but not started");
        tools.set_typemark_enabled(false);
        tools.finish_welcome();
        assert!(tools.clipmark.enabled() && !tools.typemark.enabled());
        assert_eq!(tools.settings.welcome, None);
    }

    #[test]
    fn typemark_pastes_with_the_marker_clipmark_skips() {
        assert_eq!(typemark::CLIPMARK_MARKER, clipmark::capture::OWN_MARKER);
    }
}
