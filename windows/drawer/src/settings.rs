//! Drawer's own settings, kept as JSON in `%APPDATA%\Drawer\settings.json`: which tools are
//! on. Each tool keeps its own settings file (`%APPDATA%\Cropmark`, `%APPDATA%\Clipmark`), so
//! Cropmark's settings from before Drawer carry over as they are.

use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DrawerSettings {
    /// Cropmark is on: its shortcuts, menu items and links work.
    pub cropmark: bool,
    /// Clipmark is on: it watches the clipboard, and its shortcut and menu items work.
    pub clipmark: bool,
}

impl Default for DrawerSettings {
    fn default() -> Self {
        DrawerSettings { cropmark: true, clipmark: true }
    }
}

impl DrawerSettings {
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
        assert_eq!(DrawerSettings::load(&path), DrawerSettings { cropmark: true, clipmark: true });
        let off = DrawerSettings { clipmark: false, ..DrawerSettings::default() };
        off.save(&path).unwrap();
        assert_eq!(DrawerSettings::load(&path), off);
        std::fs::write(&path, "{ nope").unwrap();
        assert_eq!(DrawerSettings::load(&path), DrawerSettings::default());
        assert!(path.with_extension("json.bad").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_and_debug_paths_differ() {
        assert!(DrawerSettings::path(false).ends_with(r"Drawer\settings.json"));
        assert!(DrawerSettings::path(true).ends_with(r"Drawer\settings-debug.json"));
    }
}
