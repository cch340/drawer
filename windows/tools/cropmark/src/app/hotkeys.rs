//! Cropmark's global shortcuts, one per `Command`, from Settings. Registration is shared
//! (`drawer_win::hotkeys`); presses arrive as `AppEvent::HotKey(id)`.

use super::commands::Command;
use crate::settings::Settings;
use drawer_win::hotkeys::Key;
use windows::Win32::Foundation::HWND;

pub struct HotKeys(drawer_win::hotkeys::HotKeys<Command>);

impl HotKeys {
    pub fn new(hwnd: HWND) -> Self {
        HotKeys(drawer_win::hotkeys::HotKeys::new(hwnd))
    }

    /// Registers every command's shortcut; returns the commands whose shortcut another app
    /// or Windows already owns.
    pub fn register_all(&mut self, settings: &Settings) -> Vec<Command> {
        self.0.register_all(
            Command::ALL.into_iter().map(|c| (c, settings.shortcut(c).map(|s| Key { vk: s.vk, mods: s.mods }))),
        )
    }

    pub fn unregister_all(&mut self) {
        self.0.unregister_all();
    }

    pub fn command_for(&self, id: i32) -> Option<Command> {
        self.0.action_for(id)
    }

    pub fn registered(&self, c: Command) -> bool {
        self.0.registered(c)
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
