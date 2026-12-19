//! How Windows 11 draws a window's frame (DWM): a dark title bar for dark themes, and rounded
//! corners for borderless windows (popups and panels), which Windows otherwise leaves square.

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWMWCP_ROUNDSMALL, DwmSetWindowAttribute};
use windows::core::BOOL;

/// Draws the window's title bar and frame dark (or light again). Windows 10 before 20H1
/// ignores it.
pub fn set_dark_title_bar(hwnd: HWND, dark: bool) {
    let value = BOOL::from(dark);
    // SAFETY: the attribute takes a BOOL; the pointer and size describe `value`.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &value as *const _ as *const _, std::mem::size_of::<BOOL>() as u32);
    }
}

/// Asks Windows 11 to round the window's corners (`small`: the 4 px of menus and tooltips,
/// else the 8 px of windows), with its usual thin border and shadow. Earlier Windows ignore it.
pub fn round_corners(hwnd: HWND, small: bool) {
    let value = if small { DWMWCP_ROUNDSMALL } else { DWMWCP_ROUND };
    // SAFETY: the attribute takes a DWM_WINDOW_CORNER_PREFERENCE; the pointer and size describe `value`.
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &value as *const _ as *const _, std::mem::size_of_val(&value) as u32);
    }
}
