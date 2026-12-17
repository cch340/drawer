//! Monitors and screen grabs. Everything is in physical pixels (the process is per-monitor
//! DPI aware). Grabs use GDI `BitBlt` from the screen, which leaves out windows marked
//! `WDA_EXCLUDEFROMCAPTURE` (Cropmark's own) and the cursor.

use crate::PixelRect;
use image::RgbaImage;

#[derive(Clone, PartialEq, Debug)]
pub struct MonitorInfo {
    pub handle: isize,
    /// The device name, such as `\\.\DISPLAY1`.
    pub device: String,
    /// The whole monitor, in virtual-screen physical pixels.
    pub rect: PixelRect,
    /// The monitor without the taskbar.
    pub work: PixelRect,
    /// DPI / 96.
    pub scale: f32,
}

pub fn monitors() -> Vec<MonitorInfo> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::core::BOOL;

    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data.0 as *mut Vec<MonitorInfo>) };
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(monitor, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) }.as_bool() {
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) };
            let name_len = info.szDevice.iter().position(|c| *c == 0).unwrap_or(info.szDevice.len());
            list.push(MonitorInfo {
                handle: monitor.0 as isize,
                device: String::from_utf16_lossy(&info.szDevice[..name_len]),
                rect: rect_from(info.monitorInfo.rcMonitor),
                work: rect_from(info.monitorInfo.rcWork),
                scale: dx as f32 / 96.0,
            });
        }
        true.into()
    }

    let mut list: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut _ as isize));
    }
    list
}

pub(crate) fn rect_from(r: windows::Win32::Foundation::RECT) -> PixelRect {
    PixelRect::from_corners((r.left, r.top), (r.right, r.bottom))
}

/// The index of the monitor under the pointer (the first monitor if none is).
pub fn monitor_under_cursor(monitors: &[MonitorInfo]) -> usize {
    let (x, y) = cursor_position();
    monitors.iter().position(|m| m.rect.contains(x, y)).unwrap_or(0)
}

/// The pointer position in virtual-screen physical pixels.
pub fn cursor_position() -> (i32, i32) {
    let mut p = windows::Win32::Foundation::POINT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
    }
    (p.x, p.y)
}

/// Grabs part of the screen (virtual-screen physical pixels).
pub fn capture_rect(rect: PixelRect) -> Result<RgbaImage, String> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject,
    };
    if rect.is_empty() {
        return Err("empty area".into());
    }
    let (w, h) = (rect.w as i32, rect.h as i32);
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("couldn't get the screen".into());
        }
        let memory = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let result = match CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(bitmap) => {
                let old = SelectObject(memory, bitmap.into());
                let copied = BitBlt(memory, 0, 0, w, h, Some(screen), rect.x, rect.y, SRCCOPY | CAPTUREBLT);
                SelectObject(memory, old);
                let out = match copied {
                    Ok(()) => {
                        let bgra = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                        let mut rgba = bgra.to_vec();
                        for p in rgba.chunks_exact_mut(4) {
                            p.swap(0, 2);
                            p[3] = 255;
                        }
                        Ok(RgbaImage::from_raw(rect.w, rect.h, rgba).expect("buffer matches size"))
                    }
                    Err(e) => Err(format!("screen copy failed: {e}")),
                };
                let _ = DeleteObject(bitmap.into());
                out
            }
            Err(e) => Err(format!("couldn't make a bitmap: {e}")),
        };
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result
    }
}

#[derive(Clone, Debug)]
pub struct MonitorShot {
    pub monitor: MonitorInfo,
    pub image: RgbaImage,
}

/// Every monitor, grabbed one after another.
pub fn capture_all() -> Vec<MonitorShot> {
    monitors()
        .into_iter()
        .filter_map(|monitor| capture_rect(monitor.rect).ok().map(|image| MonitorShot { monitor, image }))
        .collect()
}
