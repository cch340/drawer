//! The capture commands. Every trigger (shortcut, tray menu, link) names one of these.

use crate::settings::shortcuts::{MOD_CONTROL, MOD_SHIFT, Shortcut};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Command {
    Area,
    FullScreen,
    Text,
    Scrolling,
    LastArea,
    FullPage,
}

impl Command {
    /// Menu order.
    pub const ALL: [Command; 6] = [Command::Area, Command::FullScreen, Command::Text, Command::Scrolling, Command::FullPage, Command::LastArea];

    pub fn title(self) -> &'static str {
        match self {
            Command::Area => "Capture Area",
            Command::FullScreen => "Capture Full Screen",
            Command::Text => "Copy Text from Area",
            Command::Scrolling => "Scrolling Capture",
            Command::LastArea => "Capture Last Area",
            Command::FullPage => "Capture Full Page",
        }
    }

    /// The link host and settings key: "area", "fullscreen", "text", "scrolling", "lastarea", "fullpage".
    pub fn key(self) -> &'static str {
        match self {
            Command::Area => "area",
            Command::FullScreen => "fullscreen",
            Command::Text => "text",
            Command::Scrolling => "scrolling",
            Command::LastArea => "lastarea",
            Command::FullPage => "fullpage",
        }
    }

    /// Ctrl+Shift+1…5, the same physical keys as ⌃⇧1…5 on the Mac; Full Page (Windows only) is Ctrl+Shift+6.
    pub fn default_shortcut(self) -> Shortcut {
        let digit = match self {
            Command::FullScreen => b'1',
            Command::Area => b'2',
            Command::Text => b'3',
            Command::Scrolling => b'4',
            Command::LastArea => b'5',
            Command::FullPage => b'6',
        };
        Shortcut { vk: digit as u16, mods: MOD_CONTROL | MOD_SHIFT }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_match_serde_names() {
        for c in Command::ALL {
            assert_eq!(serde_json::to_string(&c).unwrap(), format!("\"{}\"", c.key()));
        }
    }

    #[test]
    fn titles_match_mac() {
        assert_eq!(Command::Area.title(), "Capture Area");
        assert_eq!(Command::Text.title(), "Copy Text from Area");
        assert_eq!(Command::LastArea.title(), "Capture Last Area");
    }

    #[test]
    fn default_shortcuts_are_ctrl_shift_digits_in_mac_order() {
        assert_eq!(Command::FullScreen.default_shortcut(), Shortcut { vk: 0x31, mods: 6 });
        assert_eq!(Command::Area.default_shortcut(), Shortcut { vk: 0x32, mods: 6 });
        assert_eq!(Command::Text.default_shortcut(), Shortcut { vk: 0x33, mods: 6 });
        assert_eq!(Command::Scrolling.default_shortcut(), Shortcut { vk: 0x34, mods: 6 });
        assert_eq!(Command::LastArea.default_shortcut(), Shortcut { vk: 0x35, mods: 6 });
        assert_eq!(Command::FullPage.default_shortcut(), Shortcut { vk: 0x36, mods: 6 });
    }
}
