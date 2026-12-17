//! Cropmark's interactive windows (overlay, editor, Settings, scrolling panel) run in the
//! shared window host (`drawer_shell::host`). This file says what they work with: Cropmark's
//! settings, its `AppEvent`s and the annotation fonts.

use super::events::AppEvent;
use crate::annotations::text::Fonts;
use crate::settings::Settings;
use drawer_shell::host::{HostApp, HostOptions};
use drawer_shell::Proxy;
use winit::window::WindowId;

pub use drawer_shell::host::{GpuPool, HostSignal, WindowKind, WindowSpec, hwnd_of};

/// Cropmark, as the shared host sees it.
pub struct Cropmark;

/// The host for Cropmark's windows.
pub type Host = drawer_shell::host::Host<Cropmark>;

/// The content of one of Cropmark's windows: implement `UiWindow<Cropmark>`.
pub use drawer_shell::host::UiWindow;

/// What a window's content can reach while it draws or handles an event.
pub struct AppCtx<'a> {
    pub window: WindowId,
    pub settings: &'a mut Settings,
    pub events: &'a mut Vec<AppEvent>,
    pub fonts: &'static Fonts,
}

impl HostApp for Cropmark {
    type State = Settings;
    type Event = AppEvent;
    type Ctx<'a> = AppCtx<'a>;

    fn ctx<'a>(window: WindowId, settings: &'a mut Settings, events: &'a mut Vec<AppEvent>) -> AppCtx<'a> {
        AppCtx { window, settings, events, fonts: Fonts::shared() }
    }
}

/// The host, with Cropmark's look, icon and graphics label, drawing with `pool`'s device.
pub fn new_host(proxy: Proxy<AppEvent>, pool: GpuPool) -> Host {
    Host::with_pool(
        proxy,
        HostOptions {
            install_style: crate::ui::theme::install,
            icon_png: Some(include_bytes!("../../assets/app-icon-256.png")),
            label: "cropmark",
            // Toasts, pins and editors must never appear in Cropmark's own captures.
            exclude_from_capture: true,
        },
        pool,
    )
}
