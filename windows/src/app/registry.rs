//! Per-user registry values Cropmark reads and writes (all under `HKEY_CURRENT_USER`).

use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::HSTRING;

/// A DWORD under `HKCU\<subkey>`, if present.
pub fn read_dword(subkey: &str, value: &str) -> Option<u32> {
    let mut data = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(subkey),
            &HSTRING::from(value),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    status.is_ok().then_some(data)
}

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Whether apps use dark mode (Settings › Personalization › Colors).
pub fn apps_use_dark_mode() -> bool {
    read_dword(PERSONALIZE, "AppsUseLightTheme") == Some(0)
}

/// Whether the taskbar is light, so the tray icon should be dark.
pub fn taskbar_is_light() -> bool {
    read_dword(PERSONALIZE, "SystemUsesLightTheme") == Some(1)
}
