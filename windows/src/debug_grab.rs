//! Screenshots for the debug harness that can only ever show Cropmark's own windows: the
//! owner uses this PC, and other programs' windows must never end up in a harness grab.
//!
//! - `window(hwnd)` renders one window by itself (`PrintWindow` with `PW_RENDERFULLCONTENT`),
//!   so nothing on top of it can appear. It refuses windows of any other program.
//! - `area_is_ours(area)` decides from a fresh front-to-back list of windows whether a screen
//!   area shows nothing but Cropmark. It fails closed on anything it can't confirm.

use crate::PixelRect;
use image::RgbaImage;
use windows::Win32::Foundation::HWND;

/// Whose window it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owner {
    /// A process running this same Cropmark.exe.
    Ours,
    Foreign,
    /// It couldn't be told.
    Unknown,
}

/// A visible top-level window, as the area rule sees it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Seen {
    /// Its visible bounds, or `None` if they couldn't be read.
    pub rect: Option<PixelRect>,
    pub owner: Owner,
}

/// The rule for grabbing a screen area, given every visible window front to back: allowed only
/// if one of Cropmark's windows covers the whole area before any other window touches it. A
/// window that can't be placed or identified counts as touching it and as foreign.
pub fn area_rule(windows: &[Seen], area: PixelRect) -> Result<(), String> {
    let covers = |r: &PixelRect| r.x <= area.x && r.y <= area.y && r.right() >= area.right() && r.bottom() >= area.bottom();
    for w in windows {
        let touches = w.rect.is_none_or(|r| r.intersect(&area).is_some());
        if !touches {
            continue;
        }
        match w.owner {
            Owner::Ours if w.rect.as_ref().is_some_and(covers) => return Ok(()),
            Owner::Ours => {}
            Owner::Foreign => return Err(match w.rect {
                Some(r) => format!("another program's window ({},{} {}×{}) is over it", r.x, r.y, r.w, r.h),
                None => "another program's window, whose bounds can't be read, may be over it".into(),
            }),
            Owner::Unknown => return Err("a window whose owner can't be told is over it".into()),
        }
    }
    Err("no Cropmark window covers all of it".into())
}

/// Whether process `pid` runs this same executable. An error means it couldn't be told.
pub fn is_cropmark_process(pid: u32) -> Result<bool, String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let ours = std::env::current_exe().map_err(|e| format!("can't find this program's path: {e}"))?;
    let theirs = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map_err(|e| format!("can't open process {pid}: {e}"))?;
        let mut buffer = [0u16; 1024];
        let mut len = buffer.len() as u32;
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(buffer.as_mut_ptr()), &mut len);
        let _ = CloseHandle(process);
        named.map_err(|e| format!("can't read process {pid}'s path: {e}"))?;
        std::path::PathBuf::from(String::from_utf16_lossy(&buffer[..len as usize]))
    };
    // The same file, however the path is spelled.
    let same = match (std::fs::canonicalize(&ours), std::fs::canonicalize(&theirs)) {
        (Ok(a), Ok(b)) => a == b,
        _ => ours.as_os_str().eq_ignore_ascii_case(theirs.as_os_str()),
    };
    Ok(same)
}

/// Every visible, uncloaked top-level window, front to back, as of now.
fn windows_now() -> Result<Vec<Seen>, String> {
    use std::collections::HashMap;
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible};
    use windows::core::BOOL;

    unsafe extern "system" fn each(hwnd: HWND, list: LPARAM) -> BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        list.push(hwnd);
        true.into()
    }
    // EnumWindows takes its snapshot of the z-order first, then calls back.
    let mut all: Vec<HWND> = Vec::new();
    unsafe { EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize)) }.map_err(|e| format!("can't list windows: {e}"))?;

    let mut owners: HashMap<u32, Owner> = HashMap::new();
    let mut seen = Vec::new();
    for hwnd in all {
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                continue;
            }
            let mut cloaked = 0u32;
            // A window whose cloaking can't be read is treated as showing.
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            if cloaked != 0 {
                continue;
            }
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        let owner = match pid {
            0 => Owner::Unknown,
            pid => *owners.entry(pid).or_insert_with(|| match is_cropmark_process(pid) {
                Ok(true) => Owner::Ours,
                Ok(false) => Owner::Foreign,
                Err(_) => Owner::Unknown,
            }),
        };
        seen.push(Seen { rect: bounds(hwnd), owner });
    }
    Ok(seen)
}

/// Whether grabbing `area` (screen pixels) would show only Cropmark's windows, checked now.
pub fn area_is_ours(area: PixelRect) -> Result<(), String> {
    area_rule(&windows_now()?, area)
}

/// A window's bounds: the visible frame if DWM knows it, else the window rect.
fn bounds(hwnd: HWND) -> Option<PixelRect> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    visible_bounds(hwnd).or_else(|| {
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd, &mut r) }.ok().map(|()| crate::capture::screen::rect_from(r))
    })
}

/// A window's visible bounds (without the invisible resize border), in screen pixels.
pub fn visible_bounds(hwnd: HWND) -> Option<PixelRect> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    let mut r = RECT::default();
    let size = std::mem::size_of::<RECT>() as u32;
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, size) }.ok()?;
    Some(crate::capture::screen::rect_from(r))
}

/// The client area of one of Cropmark's windows, rendered by itself. Refuses any other
/// program's window, and any window it can't identify.
pub fn window(hwnd: HWND) -> Result<RgbaImage, String> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject,
    };
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PW_CLIENTONLY, PrintWindow};
    use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, GetWindowThreadProcessId, IsWindow, PW_RENDERFULLCONTENT};

    let n = hwnd.0 as isize;
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Err(format!("there's no window {n}"));
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    match is_cropmark_process(pid) {
        Ok(true) => {}
        Ok(false) => return Err(format!("window {n} belongs to another program")),
        Err(e) => return Err(format!("can't tell whose window {n} is ({e})")),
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
                    for p in rgba.chunks_exact_mut(4) {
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
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetDesktopWindow, GetWindowThreadProcessId};
    use windows::core::w;

    const AREA: PixelRect = PixelRect { x: 100, y: 100, w: 200, h: 100 };
    fn seen(x: i32, y: i32, w: u32, h: u32, owner: Owner) -> Seen {
        Seen { rect: Some(PixelRect { x, y, w, h }), owner }
    }
    fn taskbar() -> HWND {
        unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.expect("Windows has a taskbar")
    }

    #[test]
    fn an_area_is_ours_only_if_cropmark_covers_it_first() {
        let ours = seen(90, 90, 300, 300, Owner::Ours);
        assert_eq!(area_rule(&[ours], AREA), Ok(()));
        // Other windows that don't touch the area, and anything below ours, don't matter.
        let aside = seen(400, 400, 50, 50, Owner::Foreign);
        let below = seen(0, 0, 1000, 1000, Owner::Foreign);
        assert_eq!(area_rule(&[aside, ours, below], AREA), Ok(()));
        // Ours partly, then another program's window shows through.
        let part = seen(100, 100, 50, 50, Owner::Ours);
        assert!(area_rule(&[part, below], AREA).is_err());
        assert!(area_rule(&[part, ours], AREA).is_ok(), "our own windows may overlap");
    }
    #[test]
    fn an_area_fails_closed() {
        let ours = seen(90, 90, 300, 300, Owner::Ours);
        // Anything foreign over it, however small.
        assert!(area_rule(&[seen(299, 199, 1, 1, Owner::Foreign), ours], AREA).is_err());
        // A window that can't be identified, or placed.
        assert!(area_rule(&[seen(150, 150, 10, 10, Owner::Unknown), ours], AREA).is_err());
        assert!(area_rule(&[Seen { rect: None, owner: Owner::Foreign }, ours], AREA).is_err());
        // Nothing of Cropmark's covers it (the desktop would show).
        assert!(area_rule(&[], AREA).is_err());
        assert!(area_rule(&[seen(100, 100, 199, 100, Owner::Ours)], AREA).is_err());
    }
    #[test]
    fn only_this_executable_counts_as_cropmark() {
        assert_eq!(is_cropmark_process(std::process::id()), Ok(true));
        let mut explorer = 0u32;
        unsafe { GetWindowThreadProcessId(taskbar(), Some(&mut explorer)) };
        assert_eq!(is_cropmark_process(explorer), Ok(false));
        assert_ne!(is_cropmark_process(4), Ok(true), "System can't be read, so it isn't ours");
    }
    #[test]
    fn other_programs_windows_are_never_grabbed() {
        // Refused before anything is rendered.
        let e = window(taskbar()).unwrap_err();
        assert!(e.contains("another program"), "{e}");
        assert!(window(unsafe { GetDesktopWindow() }).is_err());
        assert!(window(HWND(0x7fff_0010 as *mut _)).is_err());
    }
    #[test]
    fn screen_areas_without_cropmark_windows_are_refused() {
        // This test process has no windows, so nothing on screen is Cropmark's.
        assert!(area_is_ours(PixelRect { x: 0, y: 0, w: 50, h: 50 }).is_err());
        assert!(area_is_ours(PixelRect { x: -1_000_000, y: -1_000_000, w: 10, h: 10 }).is_err());
    }
}
