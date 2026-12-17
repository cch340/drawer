//! Screenshots of a tool's own windows, for debug harnesses. Only windows of the calling
//! process can be grabbed: the owner uses this PC, and other programs' windows must never end
//! up in a harness image. The window is rendered by itself (`PrintWindow` with
//! `PW_RENDERFULLCONTENT`), so nothing on top of it can appear either.

use image::RgbaImage;
use windows::Win32::Foundation::HWND;

/// The client area of `hwnd`, which must belong to this process.
pub fn own_window(hwnd: HWND) -> Result<RgbaImage, String> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject,
    };
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow};
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowThreadProcessId, IsWindow, PW_RENDERFULLCONTENT};

    let n = hwnd.0 as isize;
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Err(format!("there's no window {n}"));
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid != unsafe { GetCurrentProcessId() } {
        return Err(format!("window {n} belongs to another program"));
    }
    let mut client = RECT::default();
    unsafe { GetClientRect(hwnd, &mut client) }.map_err(|e| format!("can't size window {n}: {e}"))?;
    let (w, h) = (client.right - client.left, client.bottom - client.top);
    if w <= 0 || h <= 0 {
        return Err(format!("window {n} has no area"));
    }
    unsafe {
        let screen = GetDC(None);
        if screen.is_invalid() {
            return Err("couldn't get a device context".into());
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
                // DWM renders the window's own content, DirectX swap chains included.
                let printed = PrintWindow(hwnd, memory, PRINT_WINDOW_FLAGS(PW_CLIENTONLY.0 | PW_RENDERFULLCONTENT));
                SelectObject(memory, old);
                let out = if printed.as_bool() {
                    let bgra = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
                    let mut rgba = bgra.to_vec();
                    for p in rgba.as_chunks_mut::<4>().0 {
                        p.swap(0, 2);
                        p[3] = 255;
                    }
                    Ok(RgbaImage::from_raw(w as u32, h as u32, rgba).expect("buffer matches size"))
                } else {
                    Err(format!("couldn't render window {n}"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_programs_windows_are_refused() {
        use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;
        // The desktop's shell window belongs to Explorer, never to a test.
        let shell = unsafe { GetShellWindow() };
        if !shell.is_invalid() {
            assert!(own_window(shell).unwrap_err().contains("another program"));
        }
        assert!(own_window(HWND(std::ptr::null_mut())).is_err());
    }
}
