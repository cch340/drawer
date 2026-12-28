//! Drawer's own settings, kept as JSON in `%APPDATA%\Drawer\settings.json`: which tools are
//! on, and the appearance every tool shares. Each tool keeps its own settings file
//! (`%APPDATA%\Cropmark`, `%APPDATA%\Clipmark`), so Cropmark's settings from before Drawer
//! carry over as they are.

use crate::panel::web::WebSearch;
use drawer_shell::theme::{Appearance, ThemeChoice};
use drawer_win::shortcut::{MOD_CONTROL, MOD_SHIFT, MOD_WIN, Shortcut};
use egui::Color32;
use std::io;
use std::path::{Path, PathBuf};

/// A step of the welcome window (`welcome`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// Set up as new, or import.
    Welcome,
    Tools,
    Permissions,
    Ready,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DrawerSettings {
    /// Cropmark is on: its shortcuts, menu items and links work.
    pub cropmark: bool,
    /// Clipmark is on: it watches the clipboard, and its shortcut and menu items work.
    pub clipmark: bool,
    /// Typemark is on: it watches the keyboard for abbreviations, and its menu items work.
    pub typemark: bool,
    /// Screenmark is on: its shortcuts and menu items work.
    pub screenmark: bool,
    /// Light, dark, or as Windows has it.
    pub theme: ThemeChoice,
    /// The one accent color for every tool.
    pub accent: AccentChoice,
    /// Look for a new version once a day. `None`: not asked yet.
    pub daily_updates: Option<bool>,
    /// The last daily look, in seconds since 1970.
    pub last_update_check: u64,
    /// It has run before: the second start asks about daily looks.
    pub started_before: bool,
    /// Opens Drawer's panel; `None` when removed in Settings.
    pub open_shortcut: Option<Shortcut>,
    /// The features started last from the panel, newest first, up to version 1.5.1. Since then
    /// they're in `panel.json` (`panel::usage`), which starts with these.
    #[serde(skip_serializing)]
    pub recent: Vec<String>,
    /// Where the panel searches the web.
    pub web_search: WebSearch,
    /// The panel finds files and folders.
    pub panel_files: bool,
    /// It finds snippets, and clips. Off at first: what's in them shows on the screen.
    pub panel_snippets: bool,
    pub panel_clips: bool,
    /// Win+S opens the panel too, in place of Windows' own search.
    pub win_s: bool,
    /// Where a new install is in the welcome window; `None` once it's done, and for everyone
    /// who had Drawer before it. Until then nothing watches the clipboard or the keyboard.
    pub welcome: Option<Step>,
}

/// Ctrl+Shift+D.
pub const DEFAULT_OPEN_SHORTCUT: Shortcut = Shortcut::new(0x44, MOD_CONTROL | MOD_SHIFT);
/// Win+S, Windows' own search.
pub const WIN_S: Shortcut = Shortcut::new(0x53, MOD_WIN);

impl Default for DrawerSettings {
    fn default() -> Self {
        DrawerSettings {
            cropmark: true,
            clipmark: true,
            typemark: true,
            screenmark: true,
            theme: ThemeChoice::System,
            accent: AccentChoice::Magenta,
            daily_updates: None,
            last_update_check: 0,
            started_before: false,
            open_shortcut: Some(DEFAULT_OPEN_SHORTCUT),
            recent: Vec::new(),
            web_search: WebSearch::Google,
            panel_files: true,
            panel_snippets: false,
            panel_clips: false,
            win_s: false,
            welcome: None,
        }
    }
}

/// The accent colors Settings offers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AccentChoice {
    /// The accent color set in Windows (Settings › Personalization › Colors).
    Windows,
    Magenta,
    Red,
    Orange,
    Green,
    Teal,
    Cyan,
    Blue,
    Indigo,
    Purple,
    Graphite,
}

impl AccentChoice {
    pub const ALL: [AccentChoice; 11] = [
        AccentChoice::Windows,
        AccentChoice::Magenta,
        AccentChoice::Red,
        AccentChoice::Orange,
        AccentChoice::Green,
        AccentChoice::Teal,
        AccentChoice::Cyan,
        AccentChoice::Blue,
        AccentChoice::Indigo,
        AccentChoice::Purple,
        AccentChoice::Graphite,
    ];

    pub fn title(self) -> &'static str {
        match self {
            AccentChoice::Windows => "Windows accent color",
            AccentChoice::Magenta => "Magenta",
            AccentChoice::Red => "Red",
            AccentChoice::Orange => "Orange",
            AccentChoice::Green => "Green",
            AccentChoice::Teal => "Teal",
            AccentChoice::Cyan => "Cyan",
            AccentChoice::Blue => "Blue",
            AccentChoice::Indigo => "Indigo",
            AccentChoice::Purple => "Purple",
            AccentChoice::Graphite => "Graphite",
        }
    }

    /// The color, each dark enough for white text on it and bright enough to see on dark
    /// backgrounds. `Windows` reads Windows' accent now (magenta if it can't).
    pub fn color(self) -> Color32 {
        match self {
            AccentChoice::Windows => windows_accent().unwrap_or(drawer_shell::theme::DEFAULT_ACCENT),
            AccentChoice::Magenta => drawer_shell::theme::DEFAULT_ACCENT,
            AccentChoice::Red => Color32::from_rgb(0xD6, 0x33, 0x2F),
            AccentChoice::Orange => Color32::from_rgb(0xE0, 0x6C, 0x00),
            AccentChoice::Green => Color32::from_rgb(0x2E, 0x9E, 0x4F),
            AccentChoice::Teal => Color32::from_rgb(0x00, 0x96, 0x88),
            AccentChoice::Cyan => Color32::from_rgb(0x00, 0x98, 0xDA),
            AccentChoice::Blue => Color32::from_rgb(0x00, 0x67, 0xC0),
            AccentChoice::Indigo => Color32::from_rgb(0x4F, 0x5B, 0xD5),
            AccentChoice::Purple => Color32::from_rgb(0x88, 0x4D, 0xD8),
            AccentChoice::Graphite => Color32::from_rgb(0x6B, 0x6F, 0x78),
        }
    }
}

/// Windows' accent color (`HKCU\Software\Microsoft\Windows\DWM\AccentColor`, stored as
/// 0xAABBGGRR).
pub fn windows_accent() -> Option<Color32> {
    drawer_win::registry::read_dword(r"Software\Microsoft\Windows\DWM", "AccentColor").map(abgr_to_color)
}

fn abgr_to_color(v: u32) -> Color32 {
    Color32::from_rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8)
}

impl DrawerSettings {
    /// What every tool's windows look like.
    pub fn appearance(&self) -> Appearance {
        Appearance { theme: self.theme, accent: self.accent.color() }
    }

    /// Missing file: defaults. Unreadable file: renamed to `<name>.bad`, then defaults.
    pub fn load(path: &Path) -> DrawerSettings {
        let Ok(text) = std::fs::read_to_string(path) else { return DrawerSettings::default() };
        match serde_json::from_str(&text) {
            Ok(settings) => settings,
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                DrawerSettings::default()
            }
        }
    }

    /// Writes to a temporary file, then renames it over the real one.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    pub fn path(debug: bool) -> PathBuf {
        let appdata = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
        appdata.join("Drawer").join(if debug { "settings-debug.json" } else { "settings.json" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_tools_are_on_by_default_and_round_trip() {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");
        assert_eq!(DrawerSettings::load(&path), DrawerSettings::default());
        assert!(DrawerSettings::default().cropmark && DrawerSettings::default().clipmark);
        let changed = DrawerSettings { clipmark: false, theme: ThemeChoice::Dark, accent: AccentChoice::Teal, ..DrawerSettings::default() };
        changed.save(&path).unwrap();
        assert_eq!(DrawerSettings::load(&path), changed);
        let json = std::fs::read_to_string(&path).unwrap();
        assert!(json.contains("\"theme\": \"dark\"") && json.contains("\"accent\": \"teal\""), "{json}");
        std::fs::write(&path, r#"{ "cropmark": false, "recent": ["history"] }"#).unwrap();
        let old = DrawerSettings::load(&path);
        assert_eq!((old.theme, old.accent), (ThemeChoice::System, AccentChoice::Magenta), "files from before Appearance");
        assert_eq!((old.recent.as_slice(), old.web_search), (["history".to_string()].as_slice(), WebSearch::Google));
        assert!(!serde_json::to_string(&old).unwrap().contains("recent"), "it's in panel.json from now on");
        assert!(old.panel_files && !old.panel_snippets && !old.panel_clips && !old.win_s, "what's in snippets and clips isn't shown until asked for");
        assert_eq!(old.welcome, None, "people updating don't see the welcome window");
        assert_eq!(old.daily_updates, None, "nobody has been asked yet");
        assert_eq!(old.open_shortcut.unwrap().display(), "Ctrl+Shift+D");
        std::fs::write(&path, r#"{ "openShortcut": null }"#).unwrap();
        assert_eq!(DrawerSettings::load(&path).open_shortcut, None, "a removed shortcut stays removed");
        std::fs::write(&path, "{ nope").unwrap();
        assert_eq!(DrawerSettings::load(&path), DrawerSettings::default());
        assert!(path.with_extension("json.bad").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_stores_its_accent_backwards() {
        assert_eq!(abgr_to_color(0xFFD77800), Color32::from_rgb(0x00, 0x78, 0xD7));
    }

    #[test]
    fn every_accent_has_a_title_and_magenta_is_the_default() {
        for a in AccentChoice::ALL {
            assert!(!a.title().is_empty());
        }
        assert_eq!(DrawerSettings::default().appearance().accent, drawer_shell::theme::DEFAULT_ACCENT);
    }

    #[test]
    fn real_and_debug_paths_differ() {
        assert!(DrawerSettings::path(false).ends_with(r"Drawer\settings.json"));
        assert!(DrawerSettings::path(true).ends_with(r"Drawer\settings-debug.json"));
    }
}
