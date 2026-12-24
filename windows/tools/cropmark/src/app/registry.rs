//! Per-user registry values Cropmark reads and writes (all under `HKEY_CURRENT_USER`). The
//! registry code is shared (`drawer_win::registry`); this file holds Cropmark's names.

use drawer_win::registry::{self as reg, SOFTWARE};

pub use drawer_win::registry::{apps_use_dark_mode, read_dword, taskbar_is_light};

/// Cropmark's link scheme: `cropmark://area` and so on.
const SCHEME: &str = "cropmark";
/// The value under `HKCU\...\Run` that starts Cropmark at sign-in.
const RUN_VALUE: &str = "Cropmark";

/// Windows' "Use the Print screen key to open screen capture" (`None` when never set).
pub fn print_screen_setting() -> Option<u32> {
    read_dword(r"Control Panel\Keyboard", "PrintScreenKeyForSnippingEnabled")
}

/// Registers `cropmark://` links to open `exe` (`HKCU\Software\Classes\cropmark`).
pub fn register_link_protocol(exe: &std::path::Path) -> std::io::Result<()> {
    reg::register_link_scheme_in(SOFTWARE, SCHEME, "URL:Cropmark link", exe)
}

pub fn launch_at_login() -> bool {
    reg::run_value_exists_in(SOFTWARE, RUN_VALUE)
}

/// Adds or removes the `Run` value that starts Cropmark at sign-in.
pub fn set_launch_at_login(exe: &std::path::Path, on: bool) -> std::io::Result<()> {
    reg::set_run_value_in(SOFTWARE, RUN_VALUE, exe, "", on)
}
