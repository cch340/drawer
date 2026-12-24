//! Taking over from the standalone Cropmark.exe (and the first Clipmark.exe):
//!
//! - Drawer holds their single-instance names too. An old copy started later finds them taken
//!   and hands over to Drawer (its tool's message window keeps the old class name), instead of
//!   running a second copy that fights over the shortcuts.
//! - An old copy that's already running holds them first: Drawer asks for it to be quit.
//! - Their start-at-sign-in values are replaced by Drawer's one.
//! - `cropmark://` links open Drawer.
//!
//! Settings and history stay where they were (`%APPDATA%\Cropmark`, `%APPDATA%\Clipmark`,
//! `%LOCALAPPDATA%\Clipmark`), so nothing needs copying.

use drawer_win::instance::{self, Instance, OwnedMutex};
use drawer_win::registry;
use std::path::Path;

/// Drawer's own single-instance name and message window class.
pub const MUTEX: &str = r"Local\Drawer.SingleInstance";
pub const WINDOW_CLASS: &str = "DrawerMessageWindow";
/// Drawer's value under `HKCU\...\Run`.
pub const RUN_VALUE: &str = "Drawer";

/// Given by the sign-in entry, so that Drawer stays quietly in the tray: opened by the person, it
/// shows its panel.
pub const SIGNED_IN_FLAG: &str = "--signed-in";

/// The standalone apps Drawer replaces: their name, single-instance mutex and `Run` value.
pub const OLD_APPS: [(&str, &str, &str); 2] =
    [("Cropmark", r"Local\Cropmark.SingleInstance", "Cropmark"), ("Clipmark", r"Local\Clipmark.SingleInstance", "Clipmark")];

/// Takes the old apps' single-instance names. Fails with the name of an old app that's running.
pub fn claim_old_names() -> Result<Vec<OwnedMutex>, &'static str> {
    let mut held = Vec::new();
    for (name, mutex, _) in OLD_APPS {
        match instance::acquire(mutex) {
            Instance::Primary(guard) => held.push(guard),
            Instance::Secondary => return Err(name),
        }
    }
    Ok(held)
}

/// Adds or removes Drawer's start-at-sign-in value (under `HKCU\<root>`).
pub fn set_sign_in(root: &str, exe: &Path, on: bool) -> std::io::Result<()> {
    registry::set_run_value_in(root, RUN_VALUE, exe, SIGNED_IN_FLAG, on)
}

/// Whether Drawer's value starts `exe` as versions before the panel wrote it, without the flag.
pub fn sign_in_lacks_flag(root: &str, exe: &Path) -> bool {
    registry::run_value_in(root, RUN_VALUE).is_some_and(|v| v.eq_ignore_ascii_case(&format!("\"{}\"", exe.display())))
}

/// Replaces the old apps' start-at-sign-in values (under `HKCU\<root>`) with Drawer's, if
/// either had one. Returns whether anything changed.
pub fn move_sign_in(root: &str, exe: &Path) -> std::io::Result<bool> {
    let mut had = false;
    for (_, _, value) in OLD_APPS {
        if registry::run_value_exists_in(root, value) {
            registry::set_run_value_in(root, value, exe, "", false)?;
            had = true;
        }
    }
    if had {
        set_sign_in(root, exe, true)?;
    }
    Ok(had)
}

/// Shows a plain Windows message box (before any window of Drawer's exists).
pub fn message_box(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_OK, MessageBoxW};
    use windows::core::HSTRING;
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Drawer"), MB_OK | MB_ICONINFORMATION);
    }
}

/// Asks in a plain Windows message box, in front of whatever is there. Which button was chosen.
pub fn ask(text: &str, buttons: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_RESULT {
    use windows::Win32::UI::WindowsAndMessaging::{MB_SETFOREGROUND, MessageBoxW};
    use windows::core::HSTRING;
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Drawer"), buttons | MB_SETFOREGROUND) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOT: &str = r"Software\DrawerTest.Migrate";

    fn clean() {
        use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteTreeW};
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &windows::core::HSTRING::from(ROOT));
        }
    }

    #[test]
    fn old_sign_in_values_become_drawers() {
        clean();
        let exe = Path::new(r"C:\x\Drawer.exe");
        assert!(!move_sign_in(ROOT, exe).unwrap(), "nothing to move");
        assert!(!registry::run_value_exists_in(ROOT, RUN_VALUE), "Drawer doesn't add itself unasked");
        registry::set_run_value_in(ROOT, "Cropmark", Path::new(r"C:\old\Cropmark.exe"), "", true).unwrap();
        registry::set_run_value_in(ROOT, "Clipmark", Path::new(r"C:\old\Clipmark.exe"), "", true).unwrap();
        assert!(move_sign_in(ROOT, exe).unwrap());
        assert!(registry::run_value_exists_in(ROOT, RUN_VALUE));
        assert!(!registry::run_value_exists_in(ROOT, "Cropmark") && !registry::run_value_exists_in(ROOT, "Clipmark"));
        assert!(!move_sign_in(ROOT, exe).unwrap(), "once is enough");
        assert_eq!(registry::run_value_in(ROOT, RUN_VALUE).as_deref(), Some(r#""C:\x\Drawer.exe" --signed-in"#));
        assert!(!sign_in_lacks_flag(ROOT, exe));
        registry::set_run_value_in(ROOT, RUN_VALUE, exe, "", true).unwrap();
        assert!(sign_in_lacks_flag(ROOT, exe), "as earlier versions wrote it");
        assert!(!sign_in_lacks_flag(ROOT, Path::new(r"C:\another\Drawer.exe")), "another copy's is left alone");
        set_sign_in(ROOT, exe, false).unwrap();
        assert!(!sign_in_lacks_flag(ROOT, exe));
        clean();
    }
}
