//! On-screen app windows, front to back, for click-to-capture in the selection overlay.

use crate::PixelRect;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct WindowRect {
    /// Virtual-screen physical pixels, without the invisible resize border or shadow.
    pub rect: PixelRect,
    pub title: String,
}

/// Visible, uncloaked, non-minimized app windows, front to back. Of this process's own
/// (`own_pid`), only those captures show, such as Settings and the Snippets window: a click
/// takes what's in the picture, never something hidden from it.
pub fn visible_windows(own_pid: u32) -> Vec<WindowRect> {
    use windows::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetClassNameW, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, WS_EX_TOOLWINDOW,
    };
    use windows::core::BOOL;

    struct State {
        own_pid: u32,
        list: Vec<WindowRect>,
    }

    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let state = unsafe { &mut *(data.0 as *mut State) };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == state.own_pid && drawer_win::exclude::is_excluded(hwnd) {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
            if cloaked != 0 {
                return true.into();
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(hwnd, &mut class) as usize;
            let class = String::from_utf16_lossy(&class[..n]);
            // The desktop and taskbar aren't app windows (the Mac keeps only layer-0 windows).
            if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                return true.into();
            }
            let mut text = [0u16; 256];
            let n = GetWindowTextW(hwnd, &mut text) as usize;
            let title = String::from_utf16_lossy(&text[..n]);
            let tool = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            if tool && title.is_empty() {
                return true.into();
            }
            let mut r = RECT::default();
            if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32)
                .is_err()
            {
                return true.into();
            }
            let rect = super::screen::rect_from(r);
            if !rect.is_empty() {
                state.list.push(WindowRect { rect, title });
            }
        }
        true.into()
    }

    let mut state = State { own_pid, list: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut state as *mut _ as isize));
    }
    state.list
}

/// Windows moved into a monitor's own coordinates, clipped to it, and dropped when smaller
/// than 20 px either way. Order is kept (front to back).
pub fn rects_for_monitor(windows: &[WindowRect], monitor: PixelRect) -> Vec<PixelRect> {
    windows
        .iter()
        .filter_map(|w| w.rect.intersect(&monitor))
        .map(|r| r.translate(-monitor.x, -monitor.y))
        .filter(|r| r.w >= 20 && r.h >= 20)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wr(x: i32, y: i32, w: u32, h: u32) -> WindowRect {
        WindowRect { rect: PixelRect { x, y, w, h }, title: String::new() }
    }

    #[test]
    fn rects_are_clipped_and_small_ones_dropped() {
        let w = vec![wr(-50, 10, 200, 100), wr(100, 100, 15, 300), wr(1900, 1000, 100, 100)];
        let r = rects_for_monitor(&w, PixelRect { x: 0, y: 0, w: 1920, h: 1080 });
        assert_eq!(r, vec![PixelRect { x: 0, y: 10, w: 150, h: 100 }, PixelRect { x: 1900, y: 1000, w: 20, h: 80 }]);
    }

    #[test]
    fn rects_are_physical_at_125_percent() {
        let w = vec![wr(2660, 140, 1000, 800)];
        let r = rects_for_monitor(&w, PixelRect { x: 2560, y: 0, w: 3200, h: 1800 });
        assert_eq!(r, vec![PixelRect { x: 100, y: 140, w: 1000, h: 800 }]);
    }

    /// Its window is far off every screen and never takes the focus.
    #[test]
    fn own_windows_are_listed_unless_hidden_from_captures() {
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
        };
        use windows::core::w;
        const TITLE: &str = "Drawer window list test";
        let listed = || visible_windows(std::process::id()).iter().any(|w| w.title == TITLE);
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Drawer window list test"),
                WS_POPUP,
                -30000,
                -30000,
                200,
                100,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            assert!(!listed(), "not shown yet");
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            assert!(listed(), "captures show it");
            drawer_win::exclude::set_excluded(hwnd, true);
            assert!(!listed(), "hidden from captures");
            drawer_win::exclude::set_excluded(hwnd, false);
            assert!(listed(), "shown again");
            let _ = DestroyWindow(hwnd);
        }
    }

    #[test]
    fn windows_on_other_monitors_are_dropped() {
        let r = rects_for_monitor(&[wr(-1000, 0, 500, 500)], PixelRect { x: 0, y: 0, w: 1920, h: 1080 });
        assert!(r.is_empty());
    }
}
