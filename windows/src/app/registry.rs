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

/// Windows' "Use the Print screen key to open screen capture" (`None` when never set).
pub fn print_screen_setting() -> Option<u32> {
    read_dword(r"Control Panel\Keyboard", "PrintScreenKeyForSnippingEnabled")
}

const ROOT: &str = "Software";
const RUN: &str = r"Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Cropmark";

/// Registers `cropmark://` links to open `exe` (`HKCU\Software\Classes\cropmark`).
pub fn register_link_protocol(exe: &std::path::Path) -> std::io::Result<()> {
    register_link_protocol_in(ROOT, exe)
}

pub fn launch_at_login() -> bool {
    run_value_exists_in(ROOT)
}

/// Adds or removes the `Run` value that starts Cropmark at sign-in.
pub fn set_launch_at_login(exe: &std::path::Path, on: bool) -> std::io::Result<()> {
    set_run_value_in(ROOT, exe, on)
}

pub(crate) fn register_link_protocol_in(root: &str, exe: &std::path::Path) -> std::io::Result<()> {
    let exe = exe.display();
    let key = format!(r"{root}\Classes\cropmark");
    write_string(&key, None, "URL:Cropmark link")?;
    write_string(&key, Some("URL Protocol"), "")?;
    write_string(&format!(r"{key}\DefaultIcon"), None, &format!("\"{exe}\",0"))?;
    write_string(&format!(r"{key}\shell\open\command"), None, &format!("\"{exe}\" \"%1\""))
}

pub(crate) fn set_run_value_in(root: &str, exe: &std::path::Path, on: bool) -> std::io::Result<()> {
    let key = format!(r"{root}\{RUN}");
    if on {
        write_string(&key, Some(RUN_VALUE), &format!("\"{}\"", exe.display()))
    } else {
        delete_value(&key, RUN_VALUE)
    }
}

pub(crate) fn run_value_exists_in(root: &str) -> bool {
    read_string(&format!(r"{root}\{RUN}"), Some(RUN_VALUE)).is_some()
}

/// A string value under `HKCU\<subkey>` (`None` name = the key's default value).
pub(crate) fn read_string(subkey: &str, name: Option<&str>) -> Option<String> {
    use windows::Win32::System::Registry::RRF_RT_REG_SZ;
    let name = HSTRING::from(name.unwrap_or(""));
    let subkey = HSTRING::from(subkey);
    let mut size = 0u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &subkey, &name, RRF_RT_REG_SZ, None, None, Some(&mut size)).ok().ok()?;
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        RegGetValueW(HKEY_CURRENT_USER, &subkey, &name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size))
            .ok()
            .ok()?;
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn write_string(subkey: &str, name: Option<&str>, value: &str) -> std::io::Result<()> {
    use windows::Win32::System::Registry::{
        HKEY, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegSetValueExW,
    };
    let mut key = HKEY::default();
    unsafe {
        RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(subkey), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None)
            .ok()
            .map_err(std::io::Error::other)?;
        let data: Vec<u8> = value.encode_utf16().chain(std::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect();
        let name = HSTRING::from(name.unwrap_or(""));
        let result = RegSetValueExW(key, &name, None, REG_SZ, Some(&data)).ok().map_err(std::io::Error::other);
        let _ = RegCloseKey(key);
        result
    }
}

fn delete_value(subkey: &str, name: &str) -> std::io::Result<()> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::RegDeleteKeyValueW;
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(subkey), &HSTRING::from(name)) };
    if status.is_ok() || status == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(std::io::Error::other(windows::core::Error::from(status.to_hresult()))) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    const TEST_ROOT: &str = r"Software\CropmarkTest";

    fn delete_test_root() {
        use windows::Win32::System::Registry::RegDeleteTreeW;
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(TEST_ROOT));
        }
    }

    #[test]
    fn registry_round_trip() {
        delete_test_root();
        let exe = Path::new(r"C:\x\Cropmark.exe");
        set_run_value_in(TEST_ROOT, exe, true).unwrap();
        assert!(run_value_exists_in(TEST_ROOT));
        assert_eq!(read_string(&format!(r"{TEST_ROOT}\{RUN}"), Some(RUN_VALUE)).as_deref(), Some(r#""C:\x\Cropmark.exe""#));
        set_run_value_in(TEST_ROOT, exe, false).unwrap();
        assert!(!run_value_exists_in(TEST_ROOT));

        register_link_protocol_in(TEST_ROOT, exe).unwrap();
        let command = read_string(&format!(r"{TEST_ROOT}\Classes\cropmark\shell\open\command"), None);
        assert_eq!(command.as_deref(), Some(r#""C:\x\Cropmark.exe" "%1""#));
        assert_eq!(read_string(&format!(r"{TEST_ROOT}\Classes\cropmark"), Some("URL Protocol")).as_deref(), Some(""));
        delete_test_root();
    }
}
