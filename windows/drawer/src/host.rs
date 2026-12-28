//! Drawer's own windows (Settings) run in the shared window host, like each tool's. They work
//! with the tools themselves (`Tools`), so Settings can change any tool's settings.

use crate::events::ShellEvent;
use crate::settings::{DrawerSettings, WIN_S};
use drawer_shell::Proxy;
use drawer_shell::host::{GpuPool, HostApp, HostOptions};
use drawer_win::hotkeys::HotKeys;
use drawer_win::shortcut::Shortcut;
use drawer_win::winkeys;
use winit::window::WindowId;

pub use drawer_shell::host::{UiWindow, WindowKind, WindowSpec};

/// Drawer, as the shared host sees it.
pub struct DrawerUi;

pub type Host = drawer_shell::host::Host<DrawerUi>;

/// Where "Open at login" reads and writes. The debug harness uses `Local`, so it never
/// touches the real registry.
#[derive(Clone, Copy, Debug)]
pub enum LoginStore {
    Registry,
    Local(bool),
}

impl LoginStore {
    pub fn get(&self) -> bool {
        match self {
            LoginStore::Registry => drawer_win::registry::run_value_exists_in(drawer_win::registry::SOFTWARE, crate::migrate::RUN_VALUE),
            LoginStore::Local(on) => *on,
        }
    }

    pub fn set(&mut self, on: bool) -> std::io::Result<()> {
        match self {
            LoginStore::Registry => {
                let exe = std::env::current_exe()?;
                crate::migrate::set_sign_in(drawer_win::registry::SOFTWARE, &exe, on)
            }
            LoginStore::Local(value) => {
                *value = on;
                Ok(())
            }
        }
    }
}

/// The keys that open Drawer's panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OpenWith {
    Shortcut,
    WinS,
}

/// Drawer's own global shortcut, which opens its panel, and Win+S. Without `keys` (the harness, or
/// before Drawer has started) nothing is registered.
#[derive(Default)]
pub struct OpenKey {
    pub keys: Option<HotKeys<OpenWith>>,
    taken: Vec<OpenWith>,
    paused: bool,
}

impl OpenKey {
    /// Whether another app, a tool or Windows already has the shortcut.
    pub fn is_taken(&self) -> bool {
        self.taken.contains(&OpenWith::Shortcut)
    }

    /// Whether Windows still has Win+S.
    pub fn win_s_is_taken(&self) -> bool {
        self.taken.contains(&OpenWith::WinS)
    }

    pub fn register(&mut self, settings: &DrawerSettings) {
        if let Some(keys) = &mut self.keys {
            let wanted = |shortcut: Option<Shortcut>| shortcut.filter(|_| !self.paused).map(|s| s.key());
            self.taken = keys.register_all([(OpenWith::Shortcut, wanted(settings.open_shortcut)), (OpenWith::WinS, wanted(settings.win_s.then_some(WIN_S)))]);
        }
    }
}

/// The tools, and Drawer's settings: what Drawer's windows can change.
pub struct Tools {
    pub cropmark: cropmark::app::App,
    pub clipmark: clipmark::app::App,
    pub typemark: typemark::app::App,
    pub screenmark: screenmark::app::App,
    pub settings: DrawerSettings,
    pub login: LoginStore,
    pub updates: crate::updates::Updates,
    pub open_key: OpenKey,
    pub sync: crate::sync::runner::Sync,
    pub panel: crate::panel::Panel,
}

impl Tools {
    pub fn set_cropmark_enabled(&mut self, on: bool) {
        self.settings.cropmark = on;
        self.cropmark.set_enabled(on);
    }

    pub fn set_clipmark_enabled(&mut self, on: bool) {
        self.settings.clipmark = on;
        self.clipmark.set_enabled(on && self.settings.welcome.is_none());
    }

    pub fn set_typemark_enabled(&mut self, on: bool) {
        self.settings.typemark = on;
        self.typemark.set_enabled(on && self.settings.welcome.is_none());
    }

    pub fn set_screenmark_enabled(&mut self, on: bool) {
        self.settings.screenmark = on;
        self.screenmark.set_enabled(on);
    }

    /// The welcome window is done or was closed: Clipmark and Typemark, which watch what's
    /// copied and typed, start now if they're on.
    pub fn finish_welcome(&mut self) {
        self.settings.welcome = None;
        self.set_clipmark_enabled(self.settings.clipmark);
        self.set_typemark_enabled(self.settings.typemark);
    }

    /// Whether the panel lists clips that Clipmark keeps out of captures: then it stays out too.
    pub fn panel_hides_clips(&self) -> bool {
        self.settings.clipmark && self.settings.panel_clips && self.clipmark.settings().hide_from_capture
    }

    /// Pauses every tool's global shortcuts while Settings records one, or brings them back.
    pub fn pause_shortcuts(&mut self, paused: bool) {
        self.cropmark.pause_shortcuts(paused);
        self.clipmark.pause_shortcuts(paused);
        self.typemark.pause_shortcuts(paused);
        self.screenmark.pause_shortcuts(paused);
        self.open_key.paused = paused;
        self.open_key.register(&self.settings);
    }

    /// Has Win+S open the panel, or not: tells Explorer to leave it alone (or to take it back, from
    /// its next start), as for Clipmark's Win+V.
    pub fn set_win_s(&mut self, on: bool) -> std::io::Result<()> {
        // Not from the harness or a test.
        if self.open_key.keys.is_some() {
            winkeys::set_released_in(winkeys::EXPLORER_ADVANCED, 'S', on)?;
        }
        self.settings.win_s = on;
        self.open_key.register(&self.settings);
        Ok(())
    }

    /// Explorer may have let go of Win+V or Win+S: tries again to have the one that's wanted.
    pub fn retry_win_keys(&mut self) {
        if self.clipmark.settings().win_v && self.clipmark.is_taken(clipmark::app::ClipKey::WinV) {
            self.clipmark.shortcuts_changed();
        }
        if self.settings.win_s && self.open_key.win_s_is_taken() {
            self.open_key.register(&self.settings);
        }
    }

    /// A shortcut changed in some tool: each registers its own again.
    pub fn shortcuts_changed(&mut self) {
        self.cropmark.shortcuts_changed();
        self.clipmark.shortcuts_changed();
        self.typemark.shortcuts_changed();
        self.screenmark.shortcuts_changed();
        // Last: a tool that was given the same keys keeps them.
        self.open_key.register(&self.settings);
    }
}

/// What a Drawer window's content can reach.
pub struct DrawerCtx<'a> {
    pub window: WindowId,
    pub tools: &'a mut Tools,
    pub events: &'a mut Vec<ShellEvent>,
}

impl HostApp for DrawerUi {
    type State = Tools;
    type Event = ShellEvent;
    type Ctx<'a> = DrawerCtx<'a>;

    fn ctx<'a>(window: WindowId, tools: &'a mut Tools, events: &'a mut Vec<ShellEvent>) -> DrawerCtx<'a> {
        DrawerCtx { window, tools, events }
    }
}

fn install_style(ctx: &egui::Context) {
    drawer_shell::theme::install(ctx);
}

pub fn new_host(proxy: Proxy<ShellEvent>, pool: GpuPool) -> Host {
    Host::with_pool(
        proxy,
        HostOptions { install_style, icon_png: Some(include_bytes!("../assets/app-icon-256.png")), label: "drawer", exclude_from_capture: false },
        pool,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harness_login_store_never_touches_the_registry() {
        let mut store = LoginStore::Local(false);
        store.set(true).unwrap();
        assert!(store.get());
        store.set(false).unwrap();
        assert!(!store.get());
    }
}
