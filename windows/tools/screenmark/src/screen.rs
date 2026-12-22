//! The picture: one monitor through Windows.Graphics.Capture, cropped to the area being
//! recorded and turned into the encoder's format, all on the graphics card.

use crate::clock;
use drawer_shell::PixelRect;
use std::mem::ManuallyDrop;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HMODULE, POINT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIDevice, IDXGIFactory1, IDXGIOutput6};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::Threading::{CreateEventW, SetEvent};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{Interface, factory};

/// A Win32 event, closed when dropped.
pub struct Event(pub HANDLE);
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> windows::core::Result<Event> {
        unsafe { CreateEventW(None, false, false, None).map(Event) }
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The graphics card the monitor is plugged into, so frames don't have to be copied across.
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
}

pub fn monitor_at(area: &PixelRect) -> (HMONITOR, PixelRect) {
    let centre = POINT { x: area.x + area.w as i32 / 2, y: area.y + area.h as i32 / 2 };
    unsafe {
        let monitor = MonitorFromPoint(centre, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let r = info.rcMonitor;
        (monitor, PixelRect::from_corners((r.left, r.top), (r.right, r.bottom)))
    }
}

/// Each output with its adapter, until `found` says yes.
fn find_output<T>(found: impl Fn(&IDXGIAdapter, &IDXGIOutput6) -> Option<T>) -> Option<T> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        for a in 0.. {
            let Ok(adapter) = factory.EnumAdapters(a) else { break };
            for o in 0.. {
                let Ok(output) = adapter.EnumOutputs(o) else { break };
                if let Some(t) = output.cast().ok().and_then(|output| found(&adapter, &output)) {
                    return Some(t);
                }
            }
        }
    }
    None
}

/// Whether HDR is switched on for the monitor.
pub fn is_hdr(monitor: HMONITOR) -> bool {
    find_output(|_, output| {
        let d = unsafe { output.GetDesc1() }.ok()?;
        (d.Monitor == monitor).then_some(d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020)
    })
    .unwrap_or(false)
}

impl Gpu {
    pub fn for_monitor(monitor: HMONITOR) -> windows::core::Result<Gpu> {
        let adapter = find_output(|adapter, output| (unsafe { output.GetDesc1() }.ok()?.Monitor == monitor).then(|| adapter.clone()));
        let kind = if adapter.is_some() { windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
        let (mut device, mut context) = (None, None);
        unsafe {
            D3D11CreateDevice(
                adapter.as_ref(),
                kind,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let context: ID3D11DeviceContext = context.expect("made with the device");
            // The encoder uses the device from threads of its own.
            let _ = context.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            Ok(Gpu { device: device.expect("no error"), context })
        }
    }

    /// A picture to `upload` to. `rgba`: in the order [`image::RgbaImage`] has its colors, which
    /// saves turning them around, but not every graphics driver need take it as a video's picture.
    pub fn picture(&self, w: u32, h: u32, rgba: bool) -> windows::core::Result<ID3D11Texture2D> {
        self.texture(w, h, if rgba { DXGI_FORMAT_R8G8B8A8_UNORM } else { DXGI_FORMAT_B8G8R8A8_UNORM })
    }

    pub fn upload(&self, to: &ID3D11Texture2D, picture: &image::RgbaImage) {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { to.GetDesc(&mut desc) };
        let send = |pixels: &[u8]| unsafe { self.context.UpdateSubresource(to, 0, None, pixels.as_ptr() as *const _, picture.width() * 4, 0) };
        if desc.Format == DXGI_FORMAT_R8G8B8A8_UNORM {
            return send(picture.as_raw());
        }
        let mut pixels = picture.as_raw().clone();
        for p in pixels.as_chunks_mut::<4>().0 {
            p.swap(0, 2);
        }
        send(&pixels);
    }

    fn texture(&self, w: u32, h: u32, format: DXGI_FORMAT) -> windows::core::Result<ID3D11Texture2D> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        let mut texture = None;
        unsafe { self.device.CreateTexture2D(&desc, None, Some(&mut texture))? };
        Ok(texture.expect("no error"))
    }
}

/// Watches part of one monitor and keeps its latest picture.
pub struct Screen {
    context: ID3D11DeviceContext,
    winrt_device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    /// The area, from the monitor's top left. Its sides are even: H.264 needs that.
    crop: D3D11_BOX,
    pub picture: ID3D11Texture2D,
    /// Set when there's a new frame.
    pub arrived: std::sync::Arc<Event>,
    pub frames: u64,
    /// Whether Windows agreed to leave out its colored border.
    pub border_hidden: bool,
}

pub struct Look {
    pub cursor: bool,
    pub border: bool,
}

/// `area` within the monitor, with even sides. `None` if nothing's left.
pub fn fit(area: &PixelRect, monitor: &PixelRect) -> Option<PixelRect> {
    let r = area.intersect(monitor)?;
    let r = PixelRect { w: r.w & !1, h: r.h & !1, ..r };
    (r.w >= 64 && r.h >= 64).then_some(r)
}

impl Screen {
    pub fn watch(gpu: &Gpu, monitor: HMONITOR, bounds: &PixelRect, area: &PixelRect, look: Look) -> windows::core::Result<Screen> {
        unsafe {
            let item: GraphicsCaptureItem = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForMonitor(monitor)?;
            let winrt_device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&gpu.device.cast::<IDXGIDevice>()?)?.cast()?;
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, size)?;
            let arrived = std::sync::Arc::new(Event::new()?);
            let signal = arrived.clone();
            pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
                let _ = SetEvent(signal.0);
                Ok(())
            }))?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(look.cursor)?;
            // From Windows 11 on; before that there's always a border.
            let border_hidden = !look.border && session.SetIsBorderRequired(false).is_ok();
            // Without this Windows gives at most 60 frames a second, unevenly. From 11 24H2.
            let _ = session.SetMinUpdateInterval(TimeSpan { Duration: clock::SECOND / 1000 });
            let (left, top) = ((area.x - bounds.x) as u32, (area.y - bounds.y) as u32);
            let crop = D3D11_BOX { left, top, front: 0, right: left + area.w, bottom: top + area.h, back: 1 };
            let picture = gpu.texture(area.w, area.h, DXGI_FORMAT_B8G8R8A8_UNORM)?;
            session.StartCapture()?;
            Ok(Screen {
                context: gpu.context.clone(),
                winrt_device,
                pool,
                session,
                size,
                crop,
                picture,
                arrived,
                frames: 0,
                border_hidden,
            })
        }
    }

    /// The next picture Windows has sent, with when it was on the screen. [`Screen::take`] makes
    /// it the current one.
    pub fn newest(&mut self) -> windows::core::Result<Option<(i64, Direct3D11CaptureFrame)>> {
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            let size = frame.ContentSize()?;
            if size == self.size {
                if self.crop.right <= size.Width as u32 && self.crop.bottom <= size.Height as u32 {
                    return Ok(Some((frame.SystemRelativeTime()?.Duration, frame)));
                }
                continue;
            }
            // The resolution changed. The area stays where it is, if it's still there.
            frame.Close()?;
            self.size = size;
            self.pool.Recreate(&self.winrt_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 3, size)?;
        }
        Ok(None)
    }

    pub fn take(&mut self, frame: Direct3D11CaptureFrame) -> windows::core::Result<()> {
        unsafe {
            let texture: ID3D11Texture2D = frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()?;
            self.context.CopySubresourceRegion(&self.picture, 0, 0, 0, 0, &texture, 0, Some(&self.crop));
        }
        self.frames += 1;
        frame.Close()
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Turns pictures into the encoder's NV12, at the video's size, with the colors spelled out:
/// left to themselves, drivers don't agree on them.
pub struct Converter {
    device: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    kinds: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    input: ID3D11VideoProcessorInputView,
}

impl Converter {
    pub fn new(gpu: &Gpu, picture: &ID3D11Texture2D, from: (u32, u32), to: (u32, u32), fps: u32) -> windows::core::Result<Converter> {
        unsafe {
            let device: ID3D11VideoDevice = gpu.device.cast()?;
            let context: ID3D11VideoContext1 = gpu.context.cast()?;
            let rate = DXGI_RATIONAL { Numerator: fps, Denominator: 1 };
            let kinds = device.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
                InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
                InputFrameRate: rate,
                InputWidth: from.0,
                InputHeight: from.1,
                OutputFrameRate: rate,
                OutputWidth: to.0,
                OutputHeight: to.1,
                Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
            })?;
            let processor = device.CreateVideoProcessor(&kinds, 0)?;
            // No "enhancements" from the graphics driver.
            context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            context.VideoProcessorSetStreamFrameFormat(&processor, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            context.VideoProcessorSetStreamColorSpace1(&processor, 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
            context.VideoProcessorSetOutputColorSpace1(&processor, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
            let desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
            let mut input = None;
            device.CreateVideoProcessorInputView(picture, &kinds, &desc, Some(&mut input))?;
            Ok(Converter { device, context, kinds, processor, input: input.expect("no error") })
        }
    }

    pub fn convert(&self, to: &ID3D11Texture2D, slice: u32) -> windows::core::Result<()> {
        let desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
            ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2DARRAY,
            Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                Texture2DArray: D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 },
            },
        };
        let mut output = None;
        unsafe {
            self.device.CreateVideoProcessorOutputView(to, &self.kinds, &desc, Some(&mut output))?;
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(self.input.clone())),
                ..Default::default()
            };
            let done = self.context.VideoProcessorBlt(&self.processor, output.as_ref(), 0, std::slice::from_ref(&stream));
            ManuallyDrop::drop(&mut stream.pInputSurface);
            done
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_area_is_kept_on_its_monitor_with_even_sides() {
        let monitor = PixelRect { x: -1920, y: 0, w: 1920, h: 1080 };
        let fit = |x, y, w, h| fit(&PixelRect { x, y, w, h }, &monitor);
        assert_eq!(fit(-1000, 10, 301, 201), Some(PixelRect { x: -1000, y: 10, w: 300, h: 200 }));
        assert_eq!(fit(-300, 1000, 900, 900), Some(PixelRect { x: -300, y: 1000, w: 300, h: 80 }));
        assert_eq!(fit(100, 100, 300, 300), None);
        assert_eq!(fit(-1000, 10, 40, 300), None);
    }
}
