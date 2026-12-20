//! Typemark's windows (the Snippets window) run in the shared window host. They change the
//! library and settings directly; the app saves them and tells the keyboard watcher.

use crate::events::TypeEvent;
use crate::library::Library;
use crate::render::Formats;
use crate::settings::Settings;
use drawer_shell::Proxy;
use drawer_shell::host::{HostApp, HostOptions};
use winit::window::WindowId;

/// Typemark, as the shared host sees it.
pub struct Typemark;

pub type Host = drawer_shell::host::Host<Typemark>;
pub use drawer_shell::host::{GpuPool, UiWindow, WindowKind, WindowSpec};

/// The snippets and settings, as windows see them.
pub struct Shared {
    pub library: Library,
    pub settings: Settings,
    /// Windows' date and time formats, for previews.
    pub formats: Formats,
    /// Sentences typed again and again, offered as snippets (memory only).
    pub suggestions: Vec<Suggestion>,
    /// Suggestions dismissed or made into snippets, not offered again until Drawer restarts.
    pub dismissed: std::collections::HashSet<String>,
}

/// A sentence typed again and again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    pub text: String,
    pub count: u32,
}

/// What a window's content can reach.
pub struct TypeCtx<'a> {
    pub window: WindowId,
    pub shared: &'a mut Shared,
    pub events: &'a mut Vec<TypeEvent>,
}

impl HostApp for Typemark {
    type State = Shared;
    type Event = TypeEvent;
    type Ctx<'a> = TypeCtx<'a>;

    fn ctx<'a>(window: WindowId, shared: &'a mut Shared, events: &'a mut Vec<TypeEvent>) -> TypeCtx<'a> {
        TypeCtx { window, shared, events }
    }
}

fn install_style(ctx: &egui::Context) {
    drawer_shell::theme::install(ctx);
}

pub fn new_host(proxy: Proxy<TypeEvent>, pool: GpuPool) -> Host {
    Host::with_pool(proxy, HostOptions { install_style, icon_png: None, label: "typemark", exclude_from_capture: false }, pool)
}
