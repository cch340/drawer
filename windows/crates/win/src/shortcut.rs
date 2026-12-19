//! Global shortcuts as tools store them: a Windows virtual-key code plus `RegisterHotKey`
//! modifiers. Key names come from the current keyboard layout.

use crate::hotkeys::Key;

pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

const VK_PRINT_SCREEN: u16 = 0x2C;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, serde::Serialize, serde::Deserialize)]
pub struct Shortcut {
    pub vk: u16,
    pub mods: u32,
}

impl Shortcut {
    pub const fn new(vk: u16, mods: u32) -> Shortcut {
        Shortcut { vk, mods }
    }

    /// A shortcut must include Ctrl, Alt or Win, so it can't steal ordinary typing.
    /// F-keys and Print Screen may stand alone.
    pub fn is_valid(&self) -> bool {
        let standalone = (0x70..=0x87).contains(&self.vk) || self.vk == VK_PRINT_SCREEN;
        standalone || self.mods & (MOD_CONTROL | MOD_ALT | MOD_WIN) != 0
    }

    /// "Ctrl+Shift+2": Win, Ctrl, Alt, Shift, then the key.
    pub fn display(&self) -> String {
        let mut parts: Vec<String> = [(MOD_WIN, "Win"), (MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift")]
            .into_iter()
            .filter(|(m, _)| self.mods & m != 0)
            .map(|(_, name)| name.to_string())
            .collect();
        parts.push(key_name(self.vk));
        parts.join("+")
    }

    pub fn is_print_screen(&self) -> bool {
        self.vk == VK_PRINT_SCREEN
    }

    /// What [`crate::hotkeys::HotKeys`] registers.
    pub fn key(self) -> Key {
        Key { vk: self.vk, mods: self.mods }
    }
}

/// The name of a key on the current keyboard layout.
pub fn key_name(vk: u16) -> String {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyNameTextW, MAPVK_VK_TO_CHAR, MAPVK_VK_TO_VSC, MapVirtualKeyW};
    let fixed = match vk {
        0x70..=0x87 => return format!("F{}", vk - 0x6F),
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0D => "Enter",
        0x1B => "Esc",
        0x20 => "Space",
        0x21 => "Page Up",
        0x22 => "Page Down",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x2C => "Print Screen",
        0x2D => "Insert",
        0x2E => "Delete",
        _ => "",
    };
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    unsafe {
        // The character the key types with no modifiers, on the current layout.
        let ch = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) & 0xFFFF;
        if let Some(c) = char::from_u32(ch).filter(|c| !c.is_control() && *c != '\0') {
            return c.to_uppercase().to_string();
        }
        let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC);
        let mut buf = [0u16; 64];
        let n = GetKeyNameTextW((scan << 16) as i32, &mut buf);
        if n > 0 {
            return String::from_utf16_lossy(&buf[..n as usize]);
        }
    }
    format!("Key {vk:#04X}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_shift_2() {
        let s = Shortcut { vk: 0x32, mods: MOD_CONTROL | MOD_SHIFT };
        assert!(s.is_valid());
        assert_eq!(s.display(), "Ctrl+Shift+2");
        assert_eq!(s.key(), Key { vk: 0x32, mods: 6 });
    }

    #[test]
    fn win_first() {
        assert_eq!(Shortcut { vk: 0x53, mods: MOD_WIN | MOD_SHIFT }.display(), "Win+Shift+S");
        assert_eq!(Shortcut { vk: 0x41, mods: MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN }.display(), "Win+Ctrl+Alt+Shift+A");
    }

    #[test]
    fn shift_letter_is_invalid() {
        assert!(!Shortcut { vk: 0x41, mods: MOD_SHIFT }.is_valid());
        assert!(!Shortcut { vk: 0x41, mods: 0 }.is_valid());
    }

    #[test]
    fn f_keys_and_print_screen_may_stand_alone() {
        assert!(Shortcut { vk: 0x74, mods: 0 }.is_valid());
        assert!(Shortcut { vk: 0x2C, mods: 0 }.is_valid());
        assert_eq!(Shortcut { vk: 0x2C, mods: 0 }.display(), "Print Screen");
        assert_eq!(Shortcut { vk: 0x7B, mods: MOD_CONTROL }.display(), "Ctrl+F12");
    }

    #[test]
    fn special_key_names() {
        assert_eq!(key_name(0x20), "Space");
        assert_eq!(key_name(0x25), "Left");
        assert_eq!(key_name(0x2E), "Delete");
    }

    #[test]
    fn json_is_vk_and_mods() {
        let json = serde_json::to_string(&Shortcut { vk: 0x56, mods: 3 }).unwrap();
        assert_eq!(json, r#"{"vk":86,"mods":3}"#);
    }
}
