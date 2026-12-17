//! Clipmark's settings, kept as JSON in `%APPDATA%\Clipmark\settings.json`. There's no
//! Settings window yet: the file can be edited by hand (Clipmark reads it when it starts), and
//! the tray menu changes the common ones.

use drawer_win::hotkeys::Key;
use std::io;
use std::path::{Path, PathBuf};

/// `RegisterHotKey` modifiers.
pub const MOD_ALT: u32 = 1;
pub const MOD_CONTROL: u32 = 2;
pub const MOD_SHIFT: u32 = 4;
pub const MOD_WIN: u32 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcut {
    /// Virtual-key code, for example 0x56 for V.
    pub vk: u16,
    /// `MOD_*` flags.
    pub mods: u32,
}

impl Shortcut {
    pub fn key(self) -> Key {
        Key { vk: self.vk, mods: self.mods }
    }

    /// "Ctrl+Shift+V". Letters and digits by name, other keys as their code.
    pub fn display(self) -> String {
        let mut parts = Vec::new();
        for (flag, name) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Win")] {
            if self.mods & flag != 0 {
                parts.push(name.to_string());
            }
        }
        let key = match self.vk {
            0x30..=0x39 | 0x41..=0x5A => (self.vk as u8 as char).to_string(),
            0x20 => "Space".into(),
            0xC0 => "`".into(),
            0x70..=0x87 => format!("F{}", self.vk - 0x6F),
            vk => format!("0x{vk:02X}"),
        };
        parts.push(key);
        parts.join("+")
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Opens the history. Ctrl+Shift+V is left alone: many apps use it to paste plain text.
    pub shortcut: Shortcut,
    /// Unpinned clips to keep; older ones are deleted. Pinned clips are always kept.
    pub max_clips: usize,
    /// Images bigger than this (in MB, as the app offered them) aren't kept.
    pub max_image_mb: u32,
    /// While paused, nothing new is kept.
    pub paused: bool,
    /// Copies from these apps (file names, case doesn't matter) are never kept. Password
    /// managers mostly mark their copies as private anyway; this catches the ones that don't.
    pub ignored_apps: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            shortcut: Shortcut { vk: 0x56, mods: MOD_CONTROL | MOD_ALT },
            max_clips: 500,
            max_image_mb: 20,
            paused: false,
            ignored_apps: ["KeePass.exe", "KeePassXC.exe", "1Password.exe", "Bitwarden.exe", "Dashlane.exe", "LastPass.exe"]
                .map(String::from)
                .to_vec(),
        }
    }
}

impl Settings {
    pub fn ignores_app(&self, app: &str) -> bool {
        !app.is_empty() && self.ignored_apps.iter().any(|a| a.eq_ignore_ascii_case(app))
    }

    /// Missing file: defaults. Unreadable file: renamed to `<name>.bad`, then defaults.
    pub fn load(path: &Path) -> Settings {
        let Ok(text) = std::fs::read_to_string(path) else { return Settings::default() };
        match serde_json::from_str(&text) {
            Ok(settings) => settings,
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                Settings::default()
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
        appdata.join("Clipmark").join(if debug { "settings-debug.json" } else { "settings.json" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tempdir() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join("clipmark-tests").join(format!("s{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trip_and_missing_fields() {
        let dir = tempdir();
        let path = dir.join("settings.json");
        let s = Settings { paused: true, max_clips: 42, ..Settings::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        std::fs::write(&path, r#"{ "maxClips": 7 }"#).unwrap();
        let partial = Settings::load(&path);
        assert_eq!(partial.max_clips, 7);
        assert_eq!(partial.shortcut, Settings::default().shortcut, "missing fields take defaults");
    }

    #[test]
    fn a_broken_file_is_set_aside() {
        let dir = tempdir();
        let path = dir.join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert!(path.with_extension("json.bad").exists());
    }

    #[test]
    fn shortcut_names() {
        assert_eq!(Settings::default().shortcut.display(), "Ctrl+Alt+V");
        assert_eq!(Shortcut { vk: 0xC0, mods: MOD_CONTROL }.display(), "Ctrl+`");
        assert_eq!(Shortcut { vk: 0x71, mods: MOD_WIN | MOD_SHIFT }.display(), "Shift+Win+F2");
    }

    #[test]
    fn ignored_apps_match_without_case() {
        let s = Settings::default();
        assert!(s.ignores_app("keepass.exe"));
        assert!(!s.ignores_app("notepad.exe"));
        assert!(!s.ignores_app(""));
    }
}
