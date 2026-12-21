//! Hosts a tool's interactive egui windows (in Cropmark: the overlay, editor, Settings and
//! scrolling panel).
//!
//! The host is generic over the tool ([`HostApp`]): the tool names the state its windows can
//! change, its event type (which the host also uses to wake the loop, see [`HostSignal`]) and
//! the context its windows' content receives.
//!
//! Each window has its own `egui::Context`, `egui_winit::State`, wgpu surface and
//! `egui_wgpu::Renderer`; all windows share one wgpu device. (egui texture ids are per
//! context, so contexts can't share a renderer.) There's no hidden root window: windows are
//! created on demand, drawn once while hidden, then shown, so they never flash empty.
//!
//! Several hosts can share one device through a [`GpuPool`]: Drawer runs each tool's windows
//! in that tool's own host, all on one device.
//!
//! The device is kept for the app's life, so it must survive losing it: a driver update or a
//! GPU reset removes every D3D device. When wgpu reports the loss, or a window keeps failing to
//! get a frame, the host drops every window's surface and renderer, then its hold on the
//! device, and makes a new device (or takes the one another host already made). Each window
//! then makes its surface, renderer and egui context again on its next frame, and its content
//! loads its textures again (`UiWindow::gpu_reset`).

use crate::{PixelRect, Proxy};
use egui_wgpu::wgpu;
use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::platform::windows::WindowAttributesExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowButtons, WindowId, WindowLevel};

/// What a tool's hosted windows work with.
pub trait HostApp: 'static {
    /// The state windows can read and change while they draw or handle an event (Cropmark's
    /// settings, for example). The tool lends it to each [`Host`] call that runs content.
    type State;
    /// The tool's event-loop event. Windows queue them; the host also sends
    /// [`HostSignal`]s as this type through the event loop's proxy.
    type Event: From<HostSignal> + Send + 'static;
    /// What a window's content receives: made by [`HostApp::ctx`] for each call.
    type Ctx<'a>;
    /// The context for window `window`'s content, lending it the state and the event queue.
    fn ctx<'a>(window: WindowId, state: &'a mut Self::State, events: &'a mut Vec<Self::Event>) -> Self::Ctx<'a>;
}

/// What the host itself tells the tool, through the tool's event type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HostSignal {
    /// A window's close was asked for and its content agreed: the tool should close it
    /// (`Host::close`), and forget it.
    CloseWindow(WindowId),
    /// Repaint a window soon (egui asked for an immediate repaint): wake the loop so it calls
    /// `Host::repaint_due`.
    Repaint(WindowId),
    /// wgpu reported a graphics device lost: pass the generation to `Host::gpu_lost`.
    GpuLost(u64),
}

/// How a tool's windows look, chosen when it makes its [`Host`].
pub struct HostOptions {
    /// Sets up each new egui context (fonts, colors): usually [`crate::theme::install`] with
    /// the tool's accent.
    pub install_style: fn(&egui::Context),
    /// PNG bytes for title bars and the taskbar.
    pub icon_png: Option<&'static [u8]>,
    /// The wgpu label for the device and command encoders (shows up in graphics debuggers).
    pub label: &'static str,
    /// Keep the windows out of screenshots and screen sharing (`drawer_win::exclude`).
    pub exclude_from_capture: bool,
}

/// The content of one hosted window.
pub trait UiWindow<A: HostApp>: Any {
    /// Draws one frame into the window's root `Ui`.
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut A::Ctx<'_>);
    /// Sees every winit event first; return true to keep it from egui.
    fn raw_event(&mut self, _event: &WindowEvent, _app: &mut A::Ctx<'_>) -> bool {
        false
    }
    /// The close button was pressed; return false to stay open (for example, to ask first).
    fn close_requested(&mut self, _app: &mut A::Ctx<'_>) -> bool {
        true
    }
    /// What shows where egui draws nothing (sRGB, 0–1).
    fn clear_color(&self) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
    /// The client size, in points, this window wants (a window whose height follows its
    /// content). The host resizes it to match after each frame.
    fn wanted_inner_size(&mut self) -> Option<(f32, f32)> {
        None
    }
    /// After each frame: the time spent making it (the UI, tessellation, texture uploads and
    /// GPU submission), without the waits for the display.
    fn frame_done(&mut self, _work: Duration) {}
    /// The graphics device was made again and the window has a new egui context: drop every
    /// `TextureHandle` (they belong to the old one), so the next frame loads them again.
    fn gpu_reset(&mut self) {}
}

pub enum WindowKind {
    /// A normal window with a title bar, on the taskbar and in Alt+Tab. One that isn't
    /// `resizable` has only the Minimize and Close buttons (its content sets its size).
    Normal { min_size: (u32, u32), resizable: bool },
    /// Borderless, always on top, off the taskbar and out of Alt+Tab.
    Overlay,
    /// Like `Overlay`, for small floating panels.
    Panel,
}

pub struct WindowSpec {
    pub title: String,
    /// Outer top-left position and client size, in physical pixels.
    pub rect: PixelRect,
    pub kind: WindowKind,
    /// Take keyboard focus when shown.
    pub focus: bool,
}

struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    /// Which device this is (they're counted from 0). `HostSignal::GpuLost` names it, so a late
    /// report about a device already replaced changes nothing.
    generation: u64,
    /// Set when wgpu reports the device lost: from inside the call that found out, on this
    /// thread, so it's already set when that call returns. Also set to ask for a new device.
    lost: Arc<AtomicBool>,
}

impl Gpu {
    fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }
}

/// A window's drawing objects on the current device.
struct Gfx {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
}

struct Hosted<A: HostApp> {
    window: Arc<Window>,
    /// `None` from losing a device until the window's next frame makes them on the new one.
    gfx: Option<Gfx>,
    ctx: egui::Context,
    state: egui_winit::State,
    content: Box<dyn UiWindow<A>>,
    focus: bool,
    opened: Instant,
    shown_after: Option<Duration>,
    repaint_at: Arc<Mutex<Option<Instant>>>,
    /// Frames in a row that got no swap-chain image.
    failures: u32,
    /// After a failed frame, no frame before this, whoever asks (content that animates asks
    /// at once, which would skip the wait).
    retry_at: Option<Instant>,
}

impl<A: HostApp> Hosted<A> {
    /// Asks for a frame at `at`, unless one is wanted sooner.
    fn repaint_by(&self, at: Instant) {
        let mut slot = self.repaint_at.lock().expect("repaint lock");
        if slot.is_none_or(|current| at < current) {
            *slot = Some(at);
        }
    }
}

/// At most one new device this often, whether making the last one worked or not (a device lost
/// again at once, during a driver install, mustn't make the host rebuild nonstop).
const GPU_RETRY: Duration = Duration::from_secs(2);

type LostListeners = Arc<Mutex<Vec<Box<dyn Fn(u64) + Send + Sync>>>>;

/// The graphics device that hosts share. Clone it to share it; a host made with
/// [`Host::new`] has a pool of its own.
#[derive(Clone, Default)]
pub struct GpuPool(Rc<RefCell<Pool>>);

#[derive(Default)]
struct Pool {
    gpu: Option<Rc<Gpu>>,
    /// The last device replaced. A new one is made only once no host holds it any more: while
    /// the old device lives, so do the swap chains of windows that used it, and a window can't
    /// have a second one.
    replaced: std::rc::Weak<Gpu>,
    /// Devices made so far: the next one's generation.
    generations: u64,
    /// No new device is made before this.
    next_try: Option<Instant>,
    /// Told when a device is lost, from the thread that found out: one per host, each telling
    /// its own tool (`HostSignal::GpuLost`).
    listeners: LostListeners,
}

/// How soon to try again while another host still holds a lost device.
const RELEASE_WAIT: Duration = Duration::from_millis(100);

impl GpuPool {
    /// The current device, unless it's lost.
    fn current(&self) -> Option<Rc<Gpu>> {
        self.0.borrow().gpu.clone().filter(|g| !g.is_lost())
    }

    /// Makes a new device, at most every `GPU_RETRY`, once every host has let go of the old
    /// one (they're asked to, with `HostSignal::GpuLost`). On failure, says when to try again.
    /// The caller must already have let go of the old device itself.
    fn make(&self, window: Option<&Arc<Window>>, label: &'static str) -> Result<Rc<Gpu>, (String, Instant)> {
        let mut pool = self.0.borrow_mut();
        if let Some(old) = pool.gpu.take() {
            pool.replaced = Rc::downgrade(&old);
        }
        let now = Instant::now();
        if let Some(old) = pool.replaced.upgrade() {
            let generation = old.generation;
            drop(old);
            let listeners = pool.listeners.clone();
            drop(pool);
            for tell in listeners.lock().expect("listener lock").iter() {
                tell(generation);
            }
            return Err(("waiting for every window to let go of the lost graphics device".to_string(), now + RELEASE_WAIT));
        }
        if let Some(at) = pool.next_try
            && now < at
        {
            return Err(("the graphics device isn't ready".to_string(), at));
        }
        pool.next_try = Some(now + GPU_RETRY);
        match Gpu::new(window, pool.generations, pool.listeners.clone(), label) {
            Ok(gpu) => {
                pool.generations += 1;
                let gpu = Rc::new(gpu);
                pool.gpu = Some(gpu.clone());
                Ok(gpu)
            }
            Err(e) => {
                eprintln!("{e}");
                Err((e, now + GPU_RETRY))
            }
        }
    }

    fn add_listener(&self, listener: Box<dyn Fn(u64) + Send + Sync>) {
        let listeners = self.0.borrow().listeners.clone();
        listeners.lock().expect("listener lock").push(listener);
    }
}

pub struct Host<A: HostApp> {
    pool: GpuPool,
    /// The device this host's windows draw with (the pool's, unless it was replaced since).
    gpu: Option<Rc<Gpu>>,
    windows: HashMap<WindowId, Hosted<A>>,
    proxy: Proxy<A::Event>,
    options: HostOptions,
    /// Decoded once from `options.icon_png`.
    icon: Option<winit::window::Icon>,
}

impl<A: HostApp> Host<A> {
    pub fn new(proxy: impl Into<Proxy<A::Event>>, options: HostOptions) -> Self {
        Host::with_pool(proxy, options, GpuPool::default())
    }

    /// A host whose windows draw with `pool`'s device, shared with the other hosts using it.
    pub fn with_pool(proxy: impl Into<Proxy<A::Event>>, options: HostOptions, pool: GpuPool) -> Self {
        let proxy = proxy.into();
        let icon = options.icon_png.and_then(window_icon);
        let tell = proxy.clone();
        pool.add_listener(Box::new(move |generation| {
            let _ = tell.send_event(HostSignal::GpuLost(generation).into());
        }));
        Host { pool, gpu: None, windows: HashMap::new(), proxy, options, icon }
    }

    /// Opens the graphics device now (it takes most of a second), so the first capture's
    /// overlay appears quickly.
    pub fn warm_up(&mut self) {
        let _ = self.ensure_gpu(None);
    }

    /// `HostSignal::GpuLost`: wgpu reported device `generation` lost. If it's the current one,
    /// make a new device now; every window then draws again on it.
    pub fn gpu_lost(&mut self, generation: u64) {
        if let Some(gpu) = &self.gpu
            && gpu.generation == generation
        {
            gpu.lost.store(true, Ordering::Release);
            let _ = self.ensure_gpu(None);
        }
    }

    /// The current device's generation (the harness prints it when it changes).
    pub fn gpu_generation(&self) -> Option<u64> {
        self.gpu.as_ref().map(|g| g.generation)
    }

    /// Harness only (`--lose-gpu-after`): destroys the device, as a driver reset would, and asks
    /// every window for a frame, so the host has to notice and make a new one.
    pub fn debug_destroy_gpu(&mut self) {
        if let Some(gpu) = &self.gpu {
            gpu.device.destroy();
        }
        for h in self.windows.values() {
            h.window.request_redraw();
        }
    }

    /// Makes sure this host draws with the pool's current, healthy device. When its device is
    /// lost (or another host already replaced it), every window's surface and renderer go
    /// first (a window can't have a second swap chain), then the hold on the old device; the
    /// windows make theirs again on their next frame. A new device is made at most every
    /// `GPU_RETRY`; until the next may be made, the windows are asked to draw then.
    fn ensure_gpu(&mut self, window: Option<&Arc<Window>>) -> Result<(), String> {
        let current = self.pool.current();
        if let (Some(mine), Some(current)) = (&self.gpu, &current)
            && Rc::ptr_eq(mine, current)
        {
            return Ok(());
        }
        if let Some(old) = self.gpu.take() {
            for h in self.windows.values_mut() {
                h.gfx = None;
            }
            drop(old);
        }
        let result = match current {
            Some(gpu) => Ok(gpu),
            None => self.pool.make(window, self.options.label),
        };
        match result {
            Ok(gpu) => {
                self.gpu = Some(gpu);
                for h in self.windows.values_mut() {
                    h.retry_at = None;
                    h.window.request_redraw();
                }
                Ok(())
            }
            Err((e, at)) => {
                for h in self.windows.values() {
                    h.repaint_by(at);
                }
                Err(e)
            }
        }
    }

    pub fn open(
        &mut self,
        el: &ActiveEventLoop,
        spec: WindowSpec,
        content: Box<dyn UiWindow<A>>,
        state: &mut A::State,
        events: &mut Vec<A::Event>,
    ) -> Result<WindowId, String> {
        self.open_with(el, spec, content, state, events, |_| {})
    }

    /// `open`, running `prepare` on the new window before anything is drawn or shown (for
    /// example, to hide it from captures as a setting says).
    pub fn open_with(
        &mut self,
        el: &ActiveEventLoop,
        spec: WindowSpec,
        content: Box<dyn UiWindow<A>>,
        state: &mut A::State,
        events: &mut Vec<A::Event>,
        prepare: impl FnOnce(HWND),
    ) -> Result<WindowId, String> {
        let opened = Instant::now();
        let mut attrs = Window::default_attributes()
            .with_title(spec.title.clone())
            .with_window_icon(self.icon.clone())
            .with_visible(false)
            // Without this, showing the window activates it even when `focus` is false.
            .with_active(spec.focus)
            .with_position(PhysicalPosition::new(spec.rect.x, spec.rect.y))
            .with_inner_size(PhysicalSize::new(spec.rect.w.max(1), spec.rect.h.max(1)));
        let panel = matches!(spec.kind, WindowKind::Panel);
        let tool_window = match spec.kind {
            WindowKind::Normal { min_size, resizable } => {
                attrs = attrs.with_min_inner_size(PhysicalSize::new(min_size.0, min_size.1));
                if !resizable {
                    attrs = attrs.with_resizable(false).with_enabled_buttons(WindowButtons::CLOSE | WindowButtons::MINIMIZE);
                }
                false
            }
            WindowKind::Overlay | WindowKind::Panel => {
                attrs = attrs
                    .with_decorations(false)
                    .with_resizable(false)
                    .with_window_level(WindowLevel::AlwaysOnTop)
                    .with_skip_taskbar(true);
                true
            }
        };
        let window = Arc::new(el.create_window(attrs).map_err(|e| format!("couldn't create a window: {e}"))?);
        let hwnd = hwnd_of(&window).ok_or("no window handle")?;
        if self.options.exclude_from_capture {
            drawer_win::exclude::exclude_from_capture(hwnd);
        }
        if tool_window {
            add_tool_window_style(hwnd);
        }
        // Windows 11's frame: a dark title bar in the dark theme, rounded corners on panels.
        drawer_win::dwm::set_dark_title_bar(hwnd, crate::theme::dark_mode());
        if panel {
            drawer_win::dwm::round_corners(hwnd, false);
        }
        prepare(hwnd);

        self.ensure_gpu(Some(&window))?;
        let gfx = match Gfx::new(self.gpu.as_ref().expect("just made"), &window) {
            Ok(gfx) => gfx,
            // The device was lost while idle, and this was the first use since: try a new one.
            Err(_) if self.gpu.as_ref().is_some_and(|g| g.is_lost()) => {
                self.ensure_gpu(Some(&window))?;
                Gfx::new(self.gpu.as_ref().expect("just made"), &window)?
            }
            Err(e) => return Err(e),
        };
        let gpu = self.gpu.as_ref().expect("just made");
        let repaint_at = Arc::new(Mutex::new(None));
        let (ctx, input) = new_context(&window, gpu, &self.proxy, &repaint_at, self.options.install_style);

        let id = window.id();
        self.windows.insert(
            id,
            Hosted {
                window,
                gfx: Some(gfx),
                ctx,
                state: input,
                content,
                focus: spec.focus,
                opened,
                shown_after: None,
                repaint_at,
                failures: 0,
                retry_at: None,
            },
        );
        // Draw once while hidden; `paint` shows the window after its first frame.
        self.paint(id, state, events);
        Ok(id)
    }

    pub fn close(&mut self, id: WindowId) {
        self.windows.remove(&id);
    }

    pub fn is_open(&self, id: WindowId) -> bool {
        self.windows.contains_key(&id)
    }

    pub fn ids(&self) -> Vec<WindowId> {
        self.windows.keys().copied().collect()
    }

    pub fn winit(&self, id: WindowId) -> Option<&Window> {
        self.windows.get(&id).map(|h| &*h.window)
    }

    pub fn hwnd(&self, id: WindowId) -> Option<HWND> {
        self.windows.get(&id).and_then(|h| hwnd_of(&h.window))
    }

    /// The window's outer rect in physical pixels.
    pub fn outer_rect(&self, id: WindowId) -> Option<PixelRect> {
        let w = self.winit(id)?;
        let pos = w.outer_position().ok()?;
        let size = w.outer_size();
        Some(PixelRect { x: pos.x, y: pos.y, w: size.width, h: size.height })
    }

    /// How long the window took from `open` until it was visible.
    pub fn shown_after(&self, id: WindowId) -> Option<Duration> {
        self.windows.get(&id).and_then(|h| h.shown_after)
    }

    pub fn content_mut<T: UiWindow<A>>(&mut self, id: WindowId) -> Option<&mut T> {
        let content: &mut dyn Any = self.windows.get_mut(&id)?.content.as_mut();
        content.downcast_mut::<T>()
    }

    /// Styles every open window again (after the appearance changed: theme or accent) and
    /// redraws it.
    pub fn restyle(&self) {
        for h in self.windows.values() {
            crate::theme::apply_style(&h.ctx);
            if let Some(hwnd) = hwnd_of(&h.window) {
                drawer_win::dwm::set_dark_title_bar(hwnd, crate::theme::dark_mode());
            }
            h.window.request_redraw();
        }
    }

    pub fn request_repaint(&self, id: WindowId) {
        if let Some(h) = self.windows.get(&id) {
            h.window.request_redraw();
        }
    }

    /// The earliest time any window wants to repaint.
    pub fn next_repaint(&self) -> Option<Instant> {
        self.windows.values().filter_map(|h| *h.repaint_at.lock().expect("repaint lock")).min()
    }

    /// Asks windows whose repaint time has come to redraw.
    pub fn repaint_due(&mut self) {
        let now = Instant::now();
        for h in self.windows.values() {
            let mut slot = h.repaint_at.lock().expect("repaint lock");
            if slot.is_some_and(|at| at <= now) {
                *slot = None;
                h.window.request_redraw();
            }
        }
    }

    pub fn window_event(
        &mut self,
        id: WindowId,
        event: WindowEvent,
        state: &mut A::State,
        events: &mut Vec<A::Event>,
    ) {
        let Some(h) = self.windows.get_mut(&id) else { return };
        if h.content.raw_event(&event, &mut A::ctx(id, state, events)) {
            h.window.request_redraw();
            return;
        }
        match &event {
            WindowEvent::CloseRequested => {
                if h.content.close_requested(&mut A::ctx(id, state, events)) {
                    events.push(HostSignal::CloseWindow(id).into());
                } else {
                    h.window.request_redraw();
                }
                return;
            }
            WindowEvent::RedrawRequested => {
                self.paint(id, state, events);
                return;
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                if let (Some(gpu), Some(gfx)) = (&self.gpu, &mut h.gfx) {
                    gfx.config.width = size.width;
                    gfx.config.height = size.height;
                    gfx.surface.configure(&gpu.device, &gfx.config);
                }
            }
            _ => {}
        }
        let response = h.state.on_window_event(&h.window, &event);
        if response.repaint {
            h.window.request_redraw();
        }
    }

    fn paint(&mut self, id: WindowId, state: &mut A::State, events: &mut Vec<A::Event>) {
        {
            let Some(h) = self.windows.get(&id) else { return };
            *h.repaint_at.lock().expect("repaint lock") = None;
            // Restoring the window resizes and repaints it.
            if !should_draw(h.window.is_minimized(), h.window.inner_size()) {
                return;
            }
            if let Some(at) = h.retry_at
                && Instant::now() < at
            {
                h.repaint_by(at);
                return;
            }
        }
        // A lost device is replaced at the first frame after the loss. If no device can be
        // made, `ensure_gpu` has asked for a frame when it may try again.
        if self.ensure_gpu(None).is_err() {
            return;
        }
        let (Some(gpu), Some(h)) = (self.gpu.as_ref(), self.windows.get_mut(&id)) else { return };
        if h.gfx.is_none() {
            match Gfx::new(gpu, &h.window) {
                Ok(gfx) => {
                    // The new renderer has none of the old context's textures (the font atlas
                    // included): start a new context, and have the content load its textures
                    // into it.
                    (h.ctx, h.state) = new_context(&h.window, gpu, &self.proxy, &h.repaint_at, self.options.install_style);
                    h.content.gpu_reset();
                    h.gfx = Some(gfx);
                }
                Err(e) => {
                    eprintln!("{e}");
                    frame_failed(h, gpu);
                    return;
                }
            }
        }
        let gfx = h.gfx.as_mut().expect("made above");
        let started = Instant::now();

        let raw = h.state.take_egui_input(&h.window);
        let mut app = A::ctx(id, state, events);
        let content = &mut h.content;
        let mut output = h.ctx.run_ui(raw, |ui| content.ui(ui, &mut app));
        h.state.handle_platform_output(&h.window, output.platform_output);

        let ppp = output.pixels_per_point;
        let jobs = h.ctx.tessellate(output.shapes, ppp);
        for (tid, deltas) in &output.textures_delta.set {
            for delta in deltas {
                gfx.renderer.update_texture(&gpu.device, &gpu.queue, *tid, delta);
            }
        }
        // The frame's work, without waiting for a swap-chain image or for the display.
        let before_acquire = started.elapsed();
        // Never ask a lost device for an image: a surface it failed to configure would panic.
        let frame = if gpu.is_lost() {
            None
        } else {
            match gfx.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(frame) => Some(frame),
                wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                    gfx.surface.configure(&gpu.device, &gfx.config);
                    Some(frame)
                }
                _ => {
                    gfx.surface.configure(&gpu.device, &gfx.config);
                    None
                }
            }
        };
        let Some(frame) = frame else {
            // The frame is skipped (the surface was out of date, or the device is gone); its
            // texture changes were already applied, so don't let egui complain about dropping them.
            for tid in &output.textures_delta.free {
                gfx.renderer.free_texture(tid);
            }
            output.textures_delta.clear();
            if gpu.is_lost() {
                h.window.request_redraw(); // the next frame makes a new device
            } else {
                frame_failed(h, gpu);
            }
            return;
        };
        let acquired = Instant::now();
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some(self.options.label) });
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [gfx.config.width, gfx.config.height], pixels_per_point: ppp };
        let extra = gfx.renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
        let [r, g, b, a] = h.content.clear_color();
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("egui"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: r as f64, g: g as f64, b: b as f64, a: a as f64 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let mut pass = pass.forget_lifetime();
            gfx.renderer.render(&mut pass, &jobs, &screen);
        }
        gpu.queue.submit(extra.into_iter().chain(std::iter::once(encoder.finish())));
        let work = before_acquire + acquired.elapsed();
        h.window.pre_present_notify();
        gpu.queue.present(frame);
        for tid in &output.textures_delta.free {
            gfx.renderer.free_texture(tid);
        }
        output.textures_delta.clear(); // applied above; debug builds assert it is empty on drop
        if gpu.is_lost() {
            // Lost while drawing this frame, so nothing reached the screen. The next frame
            // makes a new device; the window shows only once a frame does.
            h.window.request_redraw();
            return;
        }
        h.failures = 0;
        h.retry_at = None;
        h.content.frame_done(work);
        if let Some(want) = h.content.wanted_inner_size()
            && let Some(size) = resize_target(h.window.inner_size(), want, ppp)
        {
            let _ = h.window.request_inner_size(size);
            h.window.request_redraw();
        }

        if let Some(vo) = output.viewport_output.get(&egui::ViewportId::ROOT) {
            if vo.repaint_delay.is_zero() {
                h.window.request_redraw();
            } else if vo.repaint_delay < Duration::from_secs(3600) {
                h.repaint_by(Instant::now() + vo.repaint_delay);
            }
        }

        if h.shown_after.is_none() {
            h.window.set_visible(true);
            if h.focus {
                h.window.focus_window();
            }
            h.shown_after = Some(h.opened.elapsed());
        }
    }
}

/// A frame got no swap-chain image: try again as `retry_after_failure` says.
fn frame_failed<A: HostApp>(h: &mut Hosted<A>, gpu: &Gpu) {
    h.failures += 1;
    h.retry_at = None;
    match retry_after_failure(h.failures) {
        Retry::Now => h.window.request_redraw(),
        Retry::After(wait) => {
            let at = Instant::now() + wait;
            h.retry_at = Some(at);
            h.repaint_by(at);
        }
        Retry::NewDevice => {
            eprintln!("no frame {} times in a row: making a new graphics device", h.failures);
            gpu.lost.store(true, Ordering::Release);
            h.window.request_redraw();
        }
    }
}

/// A new egui context and input state for `window`. Its repaint requests set `repaint_at`;
/// immediate ones also wake the tool's loop.
fn new_context<E: From<HostSignal> + Send + 'static>(
    window: &Arc<Window>,
    gpu: &Gpu,
    proxy: &Proxy<E>,
    repaint_at: &Arc<Mutex<Option<Instant>>>,
    install_style: fn(&egui::Context),
) -> (egui::Context, egui_winit::State) {
    let ctx = egui::Context::default();
    install_style(&ctx);
    let max_texture_side = gpu.device.limits().max_texture_dimension_2d as usize;
    let state = egui_winit::State::new(
        ctx.clone(),
        egui::ViewportId::ROOT,
        &**window,
        Some(window.scale_factor() as f32),
        window.theme(),
        Some(max_texture_side),
    );
    let repaint_at = repaint_at.clone();
    let proxy = proxy.clone();
    let id = window.id();
    ctx.set_request_repaint_callback(move |info| {
        let at = Instant::now() + info.delay;
        let mut slot = repaint_at.lock().expect("repaint lock");
        if slot.is_none_or(|current| at < current) {
            *slot = Some(at);
        }
        if info.delay.is_zero() {
            let _ = proxy.send_event(HostSignal::Repaint(id).into());
        }
    });
    (ctx, state)
}

impl Gfx {
    /// A surface and renderer for `window` on `gpu`. Fails if the device turns out to be lost
    /// (a surface it couldn't configure mustn't be used).
    fn new(gpu: &Gpu, window: &Arc<Window>) -> Result<Gfx, String> {
        let surface = gpu.instance.create_surface(window.clone()).map_err(|e| format!("couldn't make a surface: {e}"))?;
        let caps = surface.get_capabilities(&gpu.adapter);
        let format = egui_wgpu::preferred_framebuffer_format(&caps.formats).map_err(|e| format!("{e}"))?;
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            alpha_mode: if caps.alpha_modes.contains(&wgpu::CompositeAlphaMode::Opaque) {
                wgpu::CompositeAlphaMode::Opaque
            } else {
                caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto)
            },
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Srgb,
        };
        surface.configure(&gpu.device, &config);
        let renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        if gpu.is_lost() {
            return Err("the graphics device was lost".into());
        }
        Ok(Gfx { surface, config, renderer })
    }
}

impl Gpu {
    /// Opens device number `generation`. When wgpu reports it lost, it's flagged and every
    /// listener is told (each host's tool gets `HostSignal::GpuLost`).
    fn new(window: Option<&Arc<Window>>, generation: u64, listeners: LostListeners, label: &'static str) -> Result<Gpu, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(desc);
        let surface = match window {
            Some(w) => Some(instance.create_surface(w.clone()).map_err(|e| format!("couldn't make a surface: {e}"))?),
            None => None,
        };
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: surface.as_ref(),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .map_err(|e| format!("no graphics adapter: {e}"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some(label),
            required_limits: adapter.limits(),
            // The default (`Performance`) reserves memory in blocks of 128 MB of video memory
            // and 64 MB of shared memory, for games; a few small windows need a fraction of that.
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| format!("couldn't open the graphics device: {e}"))?;
        drop(surface);
        let lost = Arc::new(AtomicBool::new(false));
        let flag = lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            eprintln!("graphics device {generation} lost ({reason:?}): {message}");
            flag.store(true, Ordering::Release);
            for tell in listeners.lock().expect("listener lock").iter() {
                tell(generation);
            }
        });
        // wgpu panics on an error nothing else handled. A device on its way out mustn't take
        // the app with it: log the error instead (losing the device is reported above).
        device.on_uncaptured_error(Arc::new(|e| eprintln!("graphics error: {e}")));
        Ok(Gpu { instance, adapter, device, queue, generation, lost })
    }
}

/// What to do after a window's frame got no swap-chain image `failures` times in a row.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Retry {
    /// Draw again at once: a resize often costs one frame.
    Now,
    /// Wait this long first, rather than spinning.
    After(Duration),
    /// The device is probably gone (or broken): make a new one, then draw again.
    NewDevice,
}

/// Every this many failures in a row, a new device is made.
const NEW_DEVICE_EVERY: u32 = 5;

/// Once at once, then waits that double from 100 ms up to 2 s; every `NEW_DEVICE_EVERY`th
/// failure makes a new device instead. Failures aren't reset by a new device, only by a
/// frame, so a window that never draws makes a new device about every 8 s, not nonstop.
pub(crate) fn retry_after_failure(failures: u32) -> Retry {
    match failures {
        0 | 1 => Retry::Now,
        n if n % NEW_DEVICE_EVERY == 0 => Retry::NewDevice,
        n => Retry::After(Duration::from_millis((25u64 << n.min(7)).min(2000))),
    }
}

/// Whether to draw a frame for a window that is `minimized`, with this client size. A minimized
/// window's client area is 0 × 0: drawing it only keeps it busy (presents to a hidden swap
/// chain don't wait), and a window that sizes itself would never match.
pub(crate) fn should_draw(minimized: Option<bool>, size: PhysicalSize<u32>) -> bool {
    minimized != Some(true) && size.width > 0 && size.height > 0
}

/// The client size to ask for after a frame, for a window that wants `want` points at `ppp`
/// pixels per point and has `current`: none when it already has it, or has no client area
/// (it's minimized; asking again every frame would keep it drawing).
pub(crate) fn resize_target(current: PhysicalSize<u32>, want: (f32, f32), ppp: f32) -> Option<PhysicalSize<u32>> {
    if current.width == 0 || current.height == 0 {
        return None;
    }
    let want = PhysicalSize::new((want.0 * ppp).round().max(1.0) as u32, (want.1 * ppp).round().max(1.0) as u32);
    (current != want).then_some(want)
}

pub fn hwnd_of(window: &Window) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut std::ffi::c_void)),
        _ => None,
    }
}

/// Keeps a window off the taskbar and out of Alt+Tab.
fn add_tool_window_style(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, SetWindowLongPtrW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW};
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize));
    }
}

/// The tool's icon (PNG bytes) for title bars and the taskbar.
fn window_icon(png: &[u8]) -> Option<winit::window::Icon> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    winit::window::Icon::from_rgba(img.into_raw(), w, h).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Task 18 M1 / final review I2: a minimized window's client area is 0 × 0. Drawing it, or
    /// asking for Settings' size again after every frame, kept a minimized Settings window busy.
    #[test]
    fn minimized_windows_are_not_drawn() {
        let size = PhysicalSize::new(600, 400);
        assert!(should_draw(Some(false), size));
        assert!(should_draw(None, size), "no answer from Windows: draw");
        assert!(!should_draw(Some(true), size));
        assert!(!should_draw(Some(false), PhysicalSize::new(0, 0)));
        assert!(!should_draw(Some(false), PhysicalSize::new(600, 0)));
    }

    #[test]
    fn a_window_is_resized_only_when_it_has_a_different_size() {
        // 520 × 300.4 points at 125%.
        assert_eq!(resize_target(PhysicalSize::new(650, 376), (520.0, 300.4), 1.25), None);
        assert_eq!(resize_target(PhysicalSize::new(650, 300), (520.0, 300.4), 1.25), Some(PhysicalSize::new(650, 376)));
        assert_eq!(resize_target(PhysicalSize::new(0, 0), (520.0, 300.4), 1.25), None, "minimized: leave it");
    }

    /// Final review I3: a window that can't get a frame used to ask again at once, forever.
    #[test]
    fn failed_frames_back_off_then_make_a_new_device() {
        let ms = Duration::from_millis;
        assert_eq!(retry_after_failure(1), Retry::Now, "a resize often costs one frame");
        assert_eq!(retry_after_failure(2), Retry::After(ms(100)));
        assert_eq!(retry_after_failure(3), Retry::After(ms(200)));
        assert_eq!(retry_after_failure(4), Retry::After(ms(400)));
        assert_eq!(retry_after_failure(5), Retry::NewDevice);
        assert_eq!(retry_after_failure(6), Retry::After(ms(1600)));
        assert_eq!(retry_after_failure(7), Retry::After(ms(2000)));
        assert_eq!(retry_after_failure(40), Retry::NewDevice);
        assert_eq!(retry_after_failure(u32::MAX - 3), Retry::After(ms(2000)), "no overflow");
    }

    /// A window that never draws doesn't make new devices back to back: the waits between two
    /// tries add up to several seconds.
    #[test]
    fn new_devices_are_far_apart() {
        let waited = |failures: std::ops::Range<u32>| -> Duration {
            failures
                .map(|n| match retry_after_failure(n) {
                    Retry::After(d) => d,
                    _ => Duration::ZERO,
                })
                .sum()
        };
        let new_devices: Vec<u32> = (1..=30).filter(|&n| retry_after_failure(n) == Retry::NewDevice).collect();
        assert_eq!(new_devices, [5, 10, 15, 20, 25, 30]);
        assert!(waited(1..5) >= Duration::from_millis(700), "the first after {:?}", waited(1..5));
        for pair in new_devices.windows(2) {
            assert!(waited(pair[0] + 1..pair[1]) >= Duration::from_secs(7), "{pair:?}");
        }
    }
}
