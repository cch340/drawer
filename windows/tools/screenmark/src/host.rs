//! Screenmark's windows (choosing an area, the bar, the finished recording) run in the shared
//! window host. None of them shows up in the recording.

use crate::clock::{self, SECOND, Timeline};
use crate::events::RecEvent;
use crate::settings::Settings;
use drawer_shell::Proxy;
use drawer_shell::host::{HostApp, HostOptions};
use winit::window::WindowId;

/// Screenmark, as the shared host sees it.
pub struct Screenmark;

pub type Host = drawer_shell::host::Host<Screenmark>;
pub use drawer_shell::host::{GpuPool, UiWindow, WindowKind, WindowSpec};

/// How far along a recording is; the bar shows it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    /// An area is chosen; what to record can still be changed.
    Ready,
    /// This many seconds to go.
    Counting(u32),
    Starting,
    Recording,
    /// The file is being finished.
    Saving,
}

pub struct Shared {
    pub settings: Settings,
    pub stage: Stage,
    /// The recording's clock, while there is one.
    pub timeline: Option<Timeline>,
    /// The shortcuts, for the bar's hints.
    pub stop_keys: Option<String>,
    /// Videos being made smaller. Quitting ends them, so that no half of one is left behind.
    pub compressing: Vec<(std::sync::Arc<crate::export::Progress>, std::thread::JoinHandle<()>)>,
}

impl Shared {
    pub fn is_paused(&self) -> bool {
        self.timeline.as_ref().is_some_and(Timeline::is_paused)
    }

    /// Seconds recorded so far.
    pub fn seconds(&self) -> f64 {
        self.timeline.as_ref().map_or(0.0, |t| t.length(clock::now()) as f64 / SECOND as f64)
    }
}

/// What a window's content can reach.
pub struct RecCtx<'a> {
    pub window: WindowId,
    pub shared: &'a mut Shared,
    pub events: &'a mut Vec<RecEvent>,
}

impl HostApp for Screenmark {
    type State = Shared;
    type Event = RecEvent;
    type Ctx<'a> = RecCtx<'a>;

    fn ctx<'a>(window: WindowId, shared: &'a mut Shared, events: &'a mut Vec<RecEvent>) -> RecCtx<'a> {
        RecCtx { window, shared, events }
    }
}

fn install_style(ctx: &egui::Context) {
    drawer_shell::theme::install(ctx);
}

pub fn new_host(proxy: Proxy<RecEvent>, pool: GpuPool) -> Host {
    Host::with_pool(proxy, HostOptions { install_style, icon_png: None, label: "screenmark", exclude_from_capture: true }, pool)
}
