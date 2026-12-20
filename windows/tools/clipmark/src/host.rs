//! Clipmark's windows run in the shared window host (`drawer_shell::host`). They work with the
//! history (`Shared`) and queue `ClipEvent`s.

use crate::events::ClipEvent;
use crate::model::Clip;
use crate::settings::Settings;
use crate::store::Store;
use drawer_shell::host::{HostApp, HostOptions};
use egui::Color32;
use drawer_shell::Proxy;
use winit::window::WindowId;

/// Process cyan, Clipmark's own color (its half of Drawer's icon). Windows use the shared
/// accent (`drawer_shell::theme::accent`) instead.
pub const CYAN: Color32 = Color32::from_rgb(0x00, 0x98, 0xDA);

/// Clipmark, as the shared host sees it.
pub struct Clipmark;

pub type Host = drawer_shell::host::Host<Clipmark>;
pub use drawer_shell::host::{GpuPool, UiWindow, WindowKind, WindowSpec, hwnd_of};

/// The history and settings, as windows see them.
pub struct Shared {
    pub store: Store,
    pub settings: Settings,
    /// The clips the popup lists, newest first, pinned ones on top.
    pub clips: Vec<Clip>,
    /// Goes up whenever `clips` is reloaded, so windows know to search again.
    pub revision: u64,
    /// The collections of table rows (from Cropmark), newest first.
    pub collections: Vec<crate::store::Collection>,
    /// Paste in order, while it runs: what the panel shows.
    pub queue: Option<QueueStatus>,
    /// Typemark is on, so a text clip can be saved as a snippet (Drawer says).
    pub snippets: bool,
}

/// Paste in order's progress.
#[derive(Clone, PartialEq, Debug)]
pub struct QueueStatus {
    pub collection: String,
    /// The row on the clipboard now (from 1), and how many there are.
    pub row: usize,
    pub total: usize,
}

impl Shared {
    pub fn new(store: Store, settings: Settings) -> Shared {
        let mut shared = Shared { store, settings, clips: Vec::new(), revision: 0, collections: Vec::new(), queue: None, snippets: false };
        shared.reload();
        shared
    }

    /// Reads the list again from the store.
    pub fn reload(&mut self) {
        // Room for every pinned clip too, within reason.
        self.clips = self.store.list(self.settings.max_clips + 1000);
        self.collections = self.store.collections();
        self.revision += 1;
    }
}

/// What a window's content can reach.
pub struct ClipCtx<'a> {
    pub window: WindowId,
    pub shared: &'a mut Shared,
    pub events: &'a mut Vec<ClipEvent>,
}

impl HostApp for Clipmark {
    type State = Shared;
    type Event = ClipEvent;
    type Ctx<'a> = ClipCtx<'a>;

    fn ctx<'a>(window: WindowId, shared: &'a mut Shared, events: &'a mut Vec<ClipEvent>) -> ClipCtx<'a> {
        ClipCtx { window, shared, events }
    }
}

fn install_style(ctx: &egui::Context) {
    drawer_shell::theme::install(ctx);
}

/// The host for Clipmark's windows, drawing with `pool`'s device. Whether the history shows in
/// screenshots and screen shares is a setting, applied by the app (`hide_from_capture`).
pub fn new_host(proxy: Proxy<ClipEvent>, pool: GpuPool) -> Host {
    Host::with_pool(proxy, HostOptions { install_style, icon_png: None, label: "clipmark", exclude_from_capture: false }, pool)
}
