//! Keeps a tool's own windows out of every screen capture (`WDA_EXCLUDEFROMCAPTURE`), so
//! Cropmark's toasts, pins and editors never appear in screenshots, and Clipmark's history
//! doesn't show when the screen is shared. A debug harness can turn this off
//! (`--show-in-captures`) so its windows can be screenshotted for checking.

use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetWindowDisplayAffinity, SetWindowDisplayAffinity, WDA_EXCLUDEFROMCAPTURE, WDA_NONE};

static SHOW_IN_CAPTURES: AtomicBool = AtomicBool::new(false);

pub fn set_show_in_captures(on: bool) {
    SHOW_IN_CAPTURES.store(on, Ordering::Relaxed);
}

pub fn exclude_from_capture(hwnd: HWND) {
    set_excluded(hwnd, true);
}

/// Whether captures leave the window out. One Windows can't tell about counts as left out.
pub fn is_excluded(hwnd: HWND) -> bool {
    let mut affinity = WDA_NONE.0;
    unsafe { GetWindowDisplayAffinity(hwnd, &mut affinity) }.is_err() || affinity != WDA_NONE.0
}

/// Hides the window from captures (`true`), or lets them see it again (`false`).
pub fn set_excluded(hwnd: HWND, excluded: bool) {
    let excluded = excluded && !SHOW_IN_CAPTURES.load(Ordering::Relaxed);
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, if excluded { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE });
    }
}
