//! Hosts Cropmark's interactive windows (overlay, editor, Settings, scrolling panel).
//!
//! Each window has its own `egui::Context`, `egui_winit::State`, wgpu surface and
//! `egui_wgpu::Renderer`; all windows share one wgpu device. (egui texture ids are per
//! context, so contexts can't share a renderer.) There's no hidden root window: windows are
//! created on demand, drawn once while hidden, then shown, so they never flash empty.

use super::events::AppEvent;
use crate::PixelRect;
use crate::annotations::text::Fonts;
use crate::settings::Settings;
use egui_wgpu::wgpu;
use std::any::Any;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowButtons, WindowId, WindowLevel};

/// What a window's content can reach while it draws or handles an event.
pub struct AppCtx<'a> {
    pub window: WindowId,
    pub settings: &'a mut Settings,
    pub events: &'a mut Vec<AppEvent>,
    pub fonts: &'static Fonts,
}

/// The content of one hosted window.
pub trait UiWindow: Any {
    /// Draws one frame into the window's root `Ui`.
    fn ui(&mut self, ui: &mut egui::Ui, app: &mut AppCtx);
    /// Sees every winit event first; return true to keep it from egui.
    fn raw_event(&mut self, _event: &WindowEvent, _app: &mut AppCtx) -> bool {
        false
    }
    /// The close button was pressed; return false to stay open (for example, to ask first).
    fn close_requested(&mut self, _app: &mut AppCtx) -> bool {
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
}

struct Hosted {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    ctx: egui::Context,
    state: egui_winit::State,
    renderer: egui_wgpu::Renderer,
    content: Box<dyn UiWindow>,
    focus: bool,
    opened: Instant,
    shown_after: Option<Duration>,
    repaint_at: Arc<Mutex<Option<Instant>>>,
}

pub struct Host {
    gpu: Option<Gpu>,
    windows: HashMap<WindowId, Hosted>,
    proxy: EventLoopProxy<AppEvent>,
}

impl Host {
    pub fn new(proxy: EventLoopProxy<AppEvent>) -> Self {
        Host { gpu: None, windows: HashMap::new(), proxy }
    }

    /// Opens the graphics device now (it takes most of a second), so the first capture's
    /// overlay appears quickly.
    pub fn warm_up(&mut self) {
        if self.gpu.is_none() {
            self.gpu = Gpu::new(None).ok();
        }
    }

    pub fn open(
        &mut self,
        el: &ActiveEventLoop,
        spec: WindowSpec,
        content: Box<dyn UiWindow>,
        settings: &mut Settings,
        events: &mut Vec<AppEvent>,
    ) -> Result<WindowId, String> {
        let opened = Instant::now();
        let mut attrs = Window::default_attributes()
            .with_title(spec.title.clone())
            .with_window_icon(window_icon())
            .with_visible(false)
            // Without this, showing the window activates it even when `focus` is false.
            .with_active(spec.focus)
            .with_position(PhysicalPosition::new(spec.rect.x, spec.rect.y))
            .with_inner_size(PhysicalSize::new(spec.rect.w.max(1), spec.rect.h.max(1)));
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
        crate::ui::exclude::exclude_from_capture(hwnd);
        if tool_window {
            add_tool_window_style(hwnd);
        }

        if self.gpu.is_none() {
            self.gpu = Some(Gpu::new(Some(window.clone()))?);
        }
        let gpu = self.gpu.as_ref().expect("just made");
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
                caps.alpha_modes[0]
            },
            view_formats: vec![],
            color_space: wgpu::SurfaceColorSpace::Srgb,
        };
        surface.configure(&gpu.device, &config);

        let ctx = egui::Context::default();
        crate::ui::theme::install(&ctx);
        let max_texture_side = gpu.device.limits().max_texture_dimension_2d as usize;
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            &*window,
            Some(window.scale_factor() as f32),
            window.theme(),
            Some(max_texture_side),
        );
        let renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());

        let repaint_at = Arc::new(Mutex::new(None));
        {
            let repaint_at = repaint_at.clone();
            let proxy = self.proxy.clone();
            let id = window.id();
            ctx.set_request_repaint_callback(move |info| {
                let at = Instant::now() + info.delay;
                let mut slot = repaint_at.lock().expect("repaint lock");
                if slot.is_none_or(|current| at < current) {
                    *slot = Some(at);
                }
                if info.delay.is_zero() {
                    let _ = proxy.send_event(AppEvent::Repaint(id));
                }
            });
        }

        let id = window.id();
        self.windows.insert(
            id,
            Hosted {
                window,
                surface,
                config,
                ctx,
                state,
                renderer,
                content,
                focus: spec.focus,
                opened,
                shown_after: None,
                repaint_at,
            },
        );
        // Draw once while hidden; `paint` shows the window after its first frame.
        self.paint(id, settings, events);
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

    pub fn content_mut<T: UiWindow>(&mut self, id: WindowId) -> Option<&mut T> {
        let content: &mut dyn Any = self.windows.get_mut(&id)?.content.as_mut();
        content.downcast_mut::<T>()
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
        settings: &mut Settings,
        events: &mut Vec<AppEvent>,
    ) {
        let Some(h) = self.windows.get_mut(&id) else { return };
        let mut app = AppCtx { window: id, settings, events, fonts: Fonts::shared() };
        if h.content.raw_event(&event, &mut app) {
            h.window.request_redraw();
            return;
        }
        match &event {
            WindowEvent::CloseRequested => {
                if h.content.close_requested(&mut app) {
                    app.events.push(AppEvent::CloseWindow(id));
                } else {
                    h.window.request_redraw();
                }
                return;
            }
            WindowEvent::RedrawRequested => {
                self.paint(id, settings, events);
                return;
            }
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                if let Some(gpu) = &self.gpu {
                    h.config.width = size.width;
                    h.config.height = size.height;
                    h.surface.configure(&gpu.device, &h.config);
                }
            }
            _ => {}
        }
        let response = h.state.on_window_event(&h.window, &event);
        if response.repaint {
            h.window.request_redraw();
        }
    }

    fn paint(&mut self, id: WindowId, settings: &mut Settings, events: &mut Vec<AppEvent>) {
        let (Some(gpu), Some(h)) = (self.gpu.as_ref(), self.windows.get_mut(&id)) else { return };
        *h.repaint_at.lock().expect("repaint lock") = None;
        // Restoring the window resizes and repaints it.
        if !should_draw(h.window.is_minimized(), h.window.inner_size()) {
            return;
        }
        let started = Instant::now();

        let raw = h.state.take_egui_input(&h.window);
        let mut app = AppCtx { window: id, settings, events, fonts: Fonts::shared() };
        let content = &mut h.content;
        let mut output = h.ctx.run_ui(raw, |ui| content.ui(ui, &mut app));
        h.state.handle_platform_output(&h.window, output.platform_output);

        let ppp = output.pixels_per_point;
        let jobs = h.ctx.tessellate(output.shapes, ppp);
        for (tid, deltas) in &output.textures_delta.set {
            for delta in deltas {
                h.renderer.update_texture(&gpu.device, &gpu.queue, *tid, delta);
            }
        }
        // The frame's work, without waiting for a swap-chain image or for the display.
        let before_acquire = started.elapsed();
        let frame = match h.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                h.surface.configure(&gpu.device, &h.config);
                frame
            }
            _ => {
                h.surface.configure(&gpu.device, &h.config);
                // The frame is skipped (the surface was out of date); its texture changes were
                // already applied, so don't let egui complain about dropping them.
                for tid in &output.textures_delta.free {
                    h.renderer.free_texture(tid);
                }
                output.textures_delta.clear();
                h.window.request_redraw();
                return;
            }
        };
        let acquired = Instant::now();
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("cropmark") });
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [h.config.width, h.config.height], pixels_per_point: ppp };
        let extra = h.renderer.update_buffers(&gpu.device, &gpu.queue, &mut encoder, &jobs, &screen);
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
            h.renderer.render(&mut pass, &jobs, &screen);
        }
        gpu.queue.submit(extra.into_iter().chain(std::iter::once(encoder.finish())));
        let work = before_acquire + acquired.elapsed();
        h.window.pre_present_notify();
        gpu.queue.present(frame);
        for tid in &output.textures_delta.free {
            h.renderer.free_texture(tid);
        }
        output.textures_delta.clear(); // applied above; debug builds assert it is empty on drop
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
                let at = Instant::now() + vo.repaint_delay;
                let mut slot = h.repaint_at.lock().expect("repaint lock");
                if slot.is_none_or(|current| at < current) {
                    *slot = Some(at);
                }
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

impl Gpu {
    fn new(window: Option<Arc<Window>>) -> Result<Gpu, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(desc);
        let surface = match window {
            Some(w) => Some(instance.create_surface(w).map_err(|e| format!("couldn't make a surface: {e}"))?),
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
            label: Some("cropmark"),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|e| format!("couldn't open the graphics device: {e}"))?;
        drop(surface);
        Ok(Gpu { instance, adapter, device, queue })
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

/// The app icon for title bars and the taskbar.
fn window_icon() -> Option<winit::window::Icon> {
    static ICON: &[u8] = include_bytes!("../../assets/app-icon-256.png");
    let img = image::load_from_memory(ICON).ok()?.to_rgba8();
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
}
