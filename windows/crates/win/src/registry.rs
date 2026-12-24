//! Per-user registry values (all under `HKEY_CURRENT_USER`): Windows' theme settings, plus a
//! tool's link scheme and its start-at-sign-in value. The `_in` functions take the root key
//! (normally [`SOFTWARE`]) so tests can work under a throwaway key.

use std::path::Path;
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::HSTRING;

/// The usual root for the `_in` functions: `HKCU\Software`.
pub const SOFTWARE: &str = "Software";
const RUN: &str = r"Microsoft\Windows\CurrentVersion\Run";
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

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

/// Whether apps use dark mode (Settings › Personalization › Colors).
pub fn apps_use_dark_mode() -> bool {
    read_dword(PERSONALIZE, "AppsUseLightTheme") == Some(0)
}

/// Whether the taskbar is light, so a tray icon should be dark.
pub fn taskbar_is_light() -> bool {
    read_dword(PERSONALIZE, "SystemUsesLightTheme") == Some(1)
}

/// Registers `<scheme>://` links to open `exe` (`HKCU\<root>\Classes\<scheme>`), described in
/// Windows as `description` (for example "URL:Cropmark link").
pub fn register_link_scheme_in(root: &str, scheme: &str, description: &str, exe: &Path) -> std::io::Result<()> {
    let exe = exe.display();
    let key = format!(r"{root}\Classes\{scheme}");
    write_string(&key, None, description)?;
    write_string(&key, Some("URL Protocol"), "")?;
    write_string(&format!(r"{key}\DefaultIcon"), None, &format!("\"{exe}\",0"))?;
    write_string(&format!(r"{key}\shell\open\command"), None, &format!("\"{exe}\" \"%1\""))
}

/// Adds or removes the `Run` value `value_name` that starts `exe` with `args` at sign-in.
pub fn set_run_value_in(root: &str, value_name: &str, exe: &Path, args: &str, on: bool) -> std::io::Result<()> {
    let key = format!(r"{root}\{RUN}");
    if on {
        write_string(&key, Some(value_name), format!("\"{}\" {args}", exe.display()).trim_end())
    } else {
        delete_value(&key, value_name)
    }
}

/// Whether the `Run` value `value_name` exists (the tool starts at sign-in).
pub fn run_value_exists_in(root: &str, value_name: &str) -> bool {
    run_value_in(root, value_name).is_some()
}

/// What the `Run` value `value_name` runs, if it's there.
pub fn run_value_in(root: &str, value_name: &str) -> Option<String> {
    read_string(&format!(r"{root}\{RUN}"), Some(value_name))
}

/// A string value under `HKCU\<subkey>` (`None` name = the key's default value).
pub fn read_string(subkey: &str, name: Option<&str>) -> Option<String> {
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

/// Writes a string value under `HKCU\<subkey>`, making the key if needed.
pub fn write_string(subkey: &str, name: Option<&str>, value: &str) -> std::io::Result<()> {
    write(Hive::User, subkey, name, REG_SZ, &text(value))
}

/// Whose part of the registry: this person's, or the whole PC's (which needs an administrator).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hive {
    User,
    Machine,
}

impl Hive {
    fn key(self) -> HKEY {
        match self {
            Hive::User => HKEY_CURRENT_USER,
            Hive::Machine => HKEY_LOCAL_MACHINE,
        }
    }
}

pub fn write_string_at(hive: Hive, subkey: &str, name: &str, value: &str) -> std::io::Result<()> {
    write(hive, subkey, Some(name), REG_SZ, &text(value))
}

pub fn write_dword_at(hive: Hive, subkey: &str, name: &str, value: u32) -> std::io::Result<()> {
    write(hive, subkey, Some(name), REG_DWORD, &value.to_le_bytes())
}

/// Deletes one key and its values; one that isn't there is fine. Windows refuses this for a key
/// with others inside it, so it can never take a whole branch along.
pub fn delete_leaf_key(hive: Hive, subkey: &str) -> std::io::Result<()> {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    use windows::Win32::System::Registry::RegDeleteKeyW;
    let status = unsafe { RegDeleteKeyW(hive.key(), &HSTRING::from(subkey)) };
    if status.is_ok() || status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND { Ok(()) } else { Err(std::io::Error::other(windows::core::Error::from(status.to_hresult()))) }
}

fn text(value: &str) -> Vec<u8> {
    value.encode_utf16().chain(std::iter::once(0)).flat_map(|u| u.to_le_bytes()).collect()
}

fn write(hive: Hive, subkey: &str, name: Option<&str>, kind: REG_VALUE_TYPE, data: &[u8]) -> std::io::Result<()> {
    use windows::Win32::System::Registry::{KEY_WRITE, REG_OPTION_NON_VOLATILE, RegCloseKey, RegCreateKeyExW, RegSetValueExW};
    let mut key = HKEY::default();
    unsafe {
        RegCreateKeyExW(hive.key(), &HSTRING::from(subkey), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut key, None)
            .ok()
            .map_err(std::io::Error::other)?;
        let name = HSTRING::from(name.unwrap_or(""));
        let result = RegSetValueExW(key, &name, None, kind, Some(data)).ok().map_err(std::io::Error::other);
        let _ = RegCloseKey(key);
        result
    }
}

/// Deletes a value under `HKCU\<subkey>`; a value that isn't there is fine.
pub fn delete_value(subkey: &str, name: &str) -> std::io::Result<()> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::RegDeleteKeyValueW;
    let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(subkey), &HSTRING::from(name)) };
    if status.is_ok() || status == ERROR_FILE_NOT_FOUND { Ok(()) } else { Err(std::io::Error::other(windows::core::Error::from(status.to_hresult()))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_ROOT: &str = r"Software\DrawerWinTest";

    fn delete_test_root() {
        use windows::Win32::System::Registry::RegDeleteTreeW;
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(TEST_ROOT));
        }
    }

    #[test]
    fn one_key_is_deleted_but_never_what_is_inside_it() {
        // Keys of this test's own, made here.
        let outer = format!(r"Software\DrawerWinTest.Leaf{}", std::process::id());
        let inner = format!(r"{outer}\Inner");
        write_string_at(Hive::User, &inner, "Name", "x").unwrap();
        write_dword_at(Hive::User, &outer, "Size", 7).unwrap();
        assert_eq!((read_string(&inner, Some("Name")).as_deref(), read_dword(&outer, "Size")), (Some("x"), Some(7)));
        assert!(delete_leaf_key(Hive::User, &outer).is_err(), "it has a key inside");
        assert!(read_string(&inner, Some("Name")).is_some());
        delete_leaf_key(Hive::User, &inner).unwrap();
        delete_leaf_key(Hive::User, &outer).unwrap();
        assert_eq!(read_dword(&outer, "Size"), None);
        delete_leaf_key(Hive::User, &outer).expect("one that isn't there is fine");
    }

    #[test]
    fn registry_round_trip() {
        delete_test_root();
        let exe = Path::new(r"C:\x\Tool.exe");
        set_run_value_in(TEST_ROOT, "Tool", exe, "--quietly", true).unwrap();
        assert_eq!(run_value_in(TEST_ROOT, "Tool").as_deref(), Some(r#""C:\x\Tool.exe" --quietly"#));
        set_run_value_in(TEST_ROOT, "Tool", exe, "", true).unwrap();
        assert!(run_value_exists_in(TEST_ROOT, "Tool"));
        assert!(!run_value_exists_in(TEST_ROOT, "Other"));
        assert_eq!(read_string(&format!(r"{TEST_ROOT}\{RUN}"), Some("Tool")).as_deref(), Some(r#""C:\x\Tool.exe""#));
        set_run_value_in(TEST_ROOT, "Tool", exe, "", false).unwrap();
        assert!(!run_value_exists_in(TEST_ROOT, "Tool"));
        set_run_value_in(TEST_ROOT, "Tool", exe, "", false).expect("removing a missing value is fine");

        register_link_scheme_in(TEST_ROOT, "tool", "URL:Tool link", exe).unwrap();
        let command = read_string(&format!(r"{TEST_ROOT}\Classes\tool\shell\open\command"), None);
        assert_eq!(command.as_deref(), Some(r#""C:\x\Tool.exe" "%1""#));
        assert_eq!(read_string(&format!(r"{TEST_ROOT}\Classes\tool"), None).as_deref(), Some("URL:Tool link"));
        assert_eq!(read_string(&format!(r"{TEST_ROOT}\Classes\tool"), Some("URL Protocol")).as_deref(), Some(""));
        delete_test_root();
    }
}
