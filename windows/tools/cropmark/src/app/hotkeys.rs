//! Global shortcuts with `RegisterHotKey`, which needs no special permission. Presses arrive
//! as `WM_HOTKEY` at the message window, then as `AppEvent::HotKey(id)`.

use super::commands::Command;
use crate::settings::Settings;
use windows::Win32::Foundation::HWND;

pub struct HotKeys {
    hwnd: HWND,
    registered: Vec<(i32, Command)>,
}

impl HotKeys {
    pub fn new(hwnd: HWND) -> Self {
        HotKeys { hwnd, registered: Vec::new() }
    }

    /// Registers every command's shortcut; returns the commands whose shortcut another app
    /// or Windows already owns.
    pub fn register_all(&mut self, settings: &Settings) -> Vec<Command> {
        use windows::Win32::UI::Input::KeyboardAndMouse::{HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey};
        self.unregister_all();
        let mut unavailable = Vec::new();
        for (i, command) in Command::ALL.into_iter().enumerate() {
            let Some(s) = settings.shortcut(command) else { continue };
            let id = i as i32 + 1;
            let mods = HOT_KEY_MODIFIERS(s.mods) | MOD_NOREPEAT;
            if unsafe { RegisterHotKey(Some(self.hwnd), id, mods, s.vk as u32) }.is_ok() {
                self.registered.push((id, command));
            } else {
                unavailable.push(command);
            }
        }
        unavailable
    }

    pub fn unregister_all(&mut self) {
        use windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey;
        for (id, _) in self.registered.drain(..) {
            unsafe {
                let _ = UnregisterHotKey(Some(self.hwnd), id);
            }
        }
    }

    pub fn command_for(&self, id: i32) -> Option<Command> {
        self.registered.iter().find(|(i, _)| *i == id).map(|(_, c)| *c)
    }

    pub fn registered(&self, c: Command) -> bool {
        self.registered.iter().any(|(_, r)| *r == c)
    }
}

impl Drop for HotKeys {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::shortcuts::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, Shortcut};

    fn message_only_hwnd() -> HWND {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE};
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                windows::core::w!("STATIC"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
            .unwrap()
        }
    }

    fn settings_with(c: Command, s: Shortcut) -> Settings {
        let mut settings = Settings::default();
        for other in Command::ALL {
            settings.set_shortcut(other, None);
        }
        settings.set_shortcut(c, Some(s));
        settings
    }

    #[test]
    fn second_registration_reports_unavailable() {
        let s = settings_with(Command::Area, Shortcut { vk: 0x7A /* F11 */, mods: MOD_CONTROL | MOD_ALT | MOD_SHIFT });
        let mut first = HotKeys::new(message_only_hwnd());
        let mut second = HotKeys::new(message_only_hwnd());
        assert!(first.register_all(&s).is_empty());
        assert!(first.registered(Command::Area));
        assert_eq!(second.register_all(&s), vec![Command::Area]);
        first.unregister_all();
        assert!(!first.registered(Command::Area));
    }
}
