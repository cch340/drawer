//! Keeps Cropmark's own windows out of every screen capture (`WDA_EXCLUDEFROMCAPTURE`), so
//! toasts, pins and editors never appear in screenshots. The debug harness can turn this
//! off (`--show-in-captures`) so its windows can be screenshotted for checking.

use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE};

static SHOW_IN_CAPTURES: AtomicBool = AtomicBool::new(false);

pub fn set_show_in_captures(on: bool) {
    SHOW_IN_CAPTURES.store(on, Ordering::Relaxed);
}

pub fn exclude_from_capture(hwnd: HWND) {
    if !SHOW_IN_CAPTURES.load(Ordering::Relaxed) {
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
        }
    }
}
