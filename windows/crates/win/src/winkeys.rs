//! Windows' own Win+letter shortcuts, such as Win+V for its clipboard history. Explorer
//! registers them when it starts, so `RegisterHotKey` can't have one while Explorer holds it.
//! A letter listed in Explorer's `DisabledHotkeys` value is left alone from Explorer's next
//! start (a restart of Explorer, or signing in again).

use std::time::{Duration, Instant};

/// Explorer's settings key, under `HKEY_CURRENT_USER`.
pub const EXPLORER_ADVANCED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const VALUE: &str = "DisabledHotkeys";

/// Whether Explorer is told to leave Win+`letter` alone (in `subkey`, normally
/// [`EXPLORER_ADVANCED`]).
pub fn is_released_in(subkey: &str, letter: char) -> bool {
    let value = crate::registry::read_string(subkey, Some(VALUE)).unwrap_or_default();
    value.chars().any(|c| c.eq_ignore_ascii_case(&letter))
}

/// Tells Explorer to leave Win+`letter` alone (`release`), or to take it back. Other letters
/// already listed are kept. Takes effect when Explorer next starts.
pub fn set_released_in(subkey: &str, letter: char, release: bool) -> std::io::Result<()> {
    let current = crate::registry::read_string(subkey, Some(VALUE)).unwrap_or_default();
    let updated = with_letter(&current, letter, release);
    if updated == current {
        return Ok(());
    }
    if updated.is_empty() {
        crate::registry::delete_value(subkey, VALUE)
    } else {
        crate::registry::write_string(subkey, Some(VALUE), &updated)
    }
}

/// `current` with `letter` added (once, upper case) or removed (in any case).
pub fn with_letter(current: &str, letter: char, present: bool) -> String {
    let mut out: String = current.chars().filter(|c| !c.eq_ignore_ascii_case(&letter)).collect();
    if present {
        out.push(letter.to_ascii_uppercase());
    }
    out
}

/// Whether the taskbar (Explorer's shell window) is there.
pub fn shell_is_running() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    use windows::core::w;
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None).is_ok() }
}

/// Restarts Explorer, so it reads `DisabledHotkeys` again. Its File Explorer windows close.
/// Windows normally starts the shell again by itself; if it hasn't within a few seconds, this
/// starts it. Runs on a worker thread and returns at once.
pub fn restart_explorer() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::thread::spawn(|| {
        let _ = std::process::Command::new("taskkill")
            .args(["/f", "/im", "explorer.exe"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(250));
            if shell_is_running() {
                return;
            }
        }
        let _ = std::process::Command::new("explorer.exe").spawn();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_added_once_and_removed_in_any_case() {
        assert_eq!(with_letter("", 'v', true), "V");
        assert_eq!(with_letter("EV", 'v', true), "EV");
        assert_eq!(with_letter("EV", 'V', false), "E");
        assert_eq!(with_letter("ev", 'V', false), "e");
        assert_eq!(with_letter("V", 'v', false), "");
    }

    #[test]
    fn registry_round_trip_keeps_other_letters() {
        let root = r"Software\DrawerWinTest\WinKeys";
        let _ = crate::registry::delete_value(root, VALUE);
        assert!(!is_released_in(root, 'V'));
        crate::registry::write_string(root, Some(VALUE), "E").unwrap();
        set_released_in(root, 'V', true).unwrap();
        assert!(is_released_in(root, 'v'));
        assert!(is_released_in(root, 'E'));
        set_released_in(root, 'V', false).unwrap();
        assert!(!is_released_in(root, 'V'));
        assert_eq!(crate::registry::read_string(root, Some(VALUE)).as_deref(), Some("E"), "other letters stay");
        set_released_in(root, 'E', false).unwrap();
        assert_eq!(crate::registry::read_string(root, Some(VALUE)), None, "an empty list is removed");
        unsafe {
            use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &windows::core::HSTRING::from(r"Software\DrawerWinTest"));
        }
    }
}
