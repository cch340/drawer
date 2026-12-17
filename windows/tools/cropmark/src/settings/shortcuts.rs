//! Global shortcuts: a Windows virtual-key code plus modifiers, exactly what
//! `RegisterHotKey` takes. The type is shared by Drawer's tools (`drawer_win::shortcut`).

pub use drawer_win::shortcut::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut, key_name};

/// Whether Windows' "Use the Print screen key to open screen capture" is on. A missing value
/// counts as on: that's the Windows 11 default.
pub fn snipping_owns_print_screen(registry_value: Option<u32>) -> bool {
    registry_value != Some(0)
}

/// What Settings shows under a Print Screen shortcut Windows keeps for itself.
pub const PRINT_SCREEN_WARNING: &str =
    "Windows opens screen capture with this key. Turn that off in Settings › Accessibility › Keyboard.";

/// Why a shortcut may not work: Windows keeps Print Screen for itself, or another app (or
/// Windows) already has it (`taken`).
pub fn shortcut_warning(s: Option<Shortcut>, taken: bool, print_screen_setting: Option<u32>) -> Option<&'static str> {
    if let Some(s) = s
        && s.is_print_screen()
        && s.mods == 0
        && snipping_owns_print_screen(print_screen_setting)
    {
        return Some(PRINT_SCREEN_WARNING);
    }
    taken.then_some("Another app or Windows already uses this shortcut.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_snipping_value_counts_as_on() {
        assert!(snipping_owns_print_screen(None));
        assert!(snipping_owns_print_screen(Some(1)));
        assert!(!snipping_owns_print_screen(Some(0)));
    }

    #[test]
    fn print_screen_warning_when_snipping_owns_it() {
        let ps = Some(Shortcut { vk: 0x2C, mods: 0 });
        assert!(shortcut_warning(ps, false, None).unwrap().contains("Windows opens screen capture"));
        assert!(shortcut_warning(ps, false, Some(0)).is_none());
    }

    #[test]
    fn unavailable_warning() {
        let s = Some(Shortcut { vk: 0x33, mods: 6 });
        assert!(shortcut_warning(s, true, None).unwrap().contains("already uses"));
        assert!(shortcut_warning(s, false, None).is_none());
    }
}
