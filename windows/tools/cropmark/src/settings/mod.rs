//! Stored settings, kept as JSON in `%APPDATA%\Cropmark\settings.json`.
//! The debug harness uses `settings-debug.json` so test data never touches real settings.

pub mod shortcuts;

use crate::annotations::model::{StrokeSize, Tool};
use crate::app::commands::Command;
use shortcuts::Shortcut;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

/// What happens after a capture.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AfterCapture {
    #[default]
    Editor,
    Copy,
    Save,
    CopyAndSave,
    Pin,
}

impl AfterCapture {
    pub const ALL: [AfterCapture; 5] =
        [AfterCapture::Editor, AfterCapture::Copy, AfterCapture::Save, AfterCapture::CopyAndSave, AfterCapture::Pin];

    pub fn title(self) -> &'static str {
        match self {
            AfterCapture::Editor => "Open in the editor",
            AfterCapture::Copy => "Copy to the clipboard",
            AfterCapture::Save => "Save to the folder below",
            AfterCapture::CopyAndSave => "Copy and save",
            AfterCapture::Pin => "Pin on screen",
        }
    }
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub after_capture: AfterCapture,
    pub play_sound: bool,
    pub close_editor_after_copy: bool,
    pub save_folder: PathBuf,
    /// `None` until the user changes a shortcut: then the defaults apply. Once stored, a
    /// command missing from the map has no shortcut (the user removed it).
    pub shortcuts: Option<BTreeMap<Command, Shortcut>>,
    pub annotation_size: StrokeSize,
    /// The tool a new editor starts with (one of `Tool::STARTING`).
    pub default_tool: Tool,
    /// Split Rows sends rows to Clipmark as a collection. Off, they go into the history as
    /// ordinary clips, first row on top.
    pub rows_into_collection: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            after_capture: AfterCapture::Editor,
            play_sound: true,
            close_editor_after_copy: false,
            save_folder: default_save_folder(),
            shortcuts: None,
            annotation_size: StrokeSize::Medium,
            default_tool: Tool::Box,
            rows_into_collection: true,
        }
    }
}

/// `Pictures\Screenshots`, where Windows saves its own screenshots.
pub fn default_save_folder() -> PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    let pictures = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok().map(|p| {
            let path = PathBuf::from(p.to_string().unwrap_or_default());
            CoTaskMemFree(Some(p.0 as *const _));
            path
        })
    };
    pictures
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Pictures"))
        .join("Screenshots")
}

fn default_shortcuts() -> BTreeMap<Command, Shortcut> {
    Command::ALL.into_iter().map(|c| (c, c.default_shortcut())).collect()
}

impl Settings {
    pub fn shortcut(&self, c: Command) -> Option<Shortcut> {
        match &self.shortcuts {
            None => Some(c.default_shortcut()),
            Some(map) => map.get(&c).copied(),
        }
    }

    /// Sets (or removes) a command's shortcut, and takes the same combination away from any
    /// other command.
    pub fn set_shortcut(&mut self, c: Command, s: Option<Shortcut>) {
        let map = self.shortcuts.get_or_insert_with(default_shortcuts);
        if let Some(s) = s {
            map.retain(|other, existing| *other == c || *existing != s);
            map.insert(c, s);
        } else {
            map.remove(&c);
        }
    }

    pub fn restore_default_shortcuts(&mut self) {
        self.shortcuts = Some(default_shortcuts());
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
        appdata.join("Cropmark").join(if debug { "settings-debug.json" } else { "settings.json" })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    /// A fresh, empty folder under `%TEMP%\cropmark-tests`.
    pub(crate) fn tempdir() -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir()
            .join("cropmark-tests")
            .join(format!("{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn defaults_match_mac_order() {
        let s = Settings::default();
        assert_eq!(s.shortcut(Command::FullScreen), Some(Shortcut { vk: 0x31, mods: 6 }));
        assert_eq!(s.shortcut(Command::LastArea), Some(Shortcut { vk: 0x35, mods: 6 }));
        assert_eq!(s.after_capture, AfterCapture::Editor);
        assert!(s.play_sound && !s.close_editor_after_copy);
        assert_eq!(s.default_tool, Tool::Box);
        assert!(s.rows_into_collection);
    }

    #[test]
    fn an_older_file_gets_the_new_defaults() {
        let p = tempdir().join("settings.json");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, r#"{"afterCapture":"copy","playSound":false}"#).unwrap();
        let s = Settings::load(&p);
        assert_eq!((s.after_capture, s.default_tool, s.rows_into_collection), (AfterCapture::Copy, Tool::Box, true));
        let s = Settings { default_tool: Tool::Highlight, rows_into_collection: false, ..s };
        s.save(&p).unwrap();
        let back = Settings::load(&p);
        assert_eq!((back.default_tool, back.rows_into_collection), (Tool::Highlight, false));
    }

    #[test]
    fn default_folder_is_pictures_screenshots() {
        let f = default_save_folder();
        assert!(f.ends_with("Screenshots"), "{f:?}");
    }

    #[test]
    fn setting_a_taken_combo_moves_it() {
        let mut s = Settings::default();
        s.set_shortcut(Command::Area, Some(Shortcut { vk: 0x31, mods: 6 }));
        assert_eq!(s.shortcut(Command::FullScreen), None);
        assert_eq!(s.shortcut(Command::Area), Some(Shortcut { vk: 0x31, mods: 6 }));
        assert_eq!(s.shortcut(Command::Text), Some(Shortcut { vk: 0x33, mods: 6 }));
    }

    #[test]
    fn removed_shortcut_stays_removed_after_reload() {
        let dir = tempdir();
        let mut s = Settings::default();
        s.set_shortcut(Command::Text, None);
        s.save(&dir.join("s.json")).unwrap();
        let loaded = Settings::load(&dir.join("s.json"));
        assert_eq!(loaded.shortcut(Command::Text), None);
        assert_eq!(loaded.shortcut(Command::Area), Some(Shortcut { vk: 0x32, mods: 6 }));
    }

    #[test]
    fn restore_defaults_brings_them_back() {
        let mut s = Settings::default();
        s.set_shortcut(Command::Text, None);
        s.restore_default_shortcuts();
        assert_eq!(s.shortcut(Command::Text), Some(Shortcut { vk: 0x33, mods: 6 }));
    }

    #[test]
    fn json_uses_mac_style_names() {
        let s = Settings { after_capture: AfterCapture::CopyAndSave, ..Settings::default() };
        let j = serde_json::to_string(&s).unwrap();
        assert!(j.contains("\"afterCapture\":\"copyAndSave\""), "{j}");
        assert!(j.contains("\"annotationSize\":\"medium\""), "{j}");
    }

    #[test]
    fn missing_file_gives_defaults() {
        assert_eq!(Settings::load(&tempdir().join("none.json")), Settings::default());
    }

    #[test]
    fn corrupt_file_gives_defaults_and_keeps_a_copy() {
        let p = tempdir().join("s.json");
        fs::write(&p, "{nope").unwrap();
        assert_eq!(Settings::load(&p), Settings::default());
        assert!(p.with_extension("json.bad").exists());
    }

    #[test]
    fn real_and_debug_paths_differ() {
        assert!(Settings::path(false).ends_with("Cropmark\\settings.json"));
        assert!(Settings::path(true).ends_with("Cropmark\\settings-debug.json"));
    }

    #[test]
    fn after_capture_titles_match_mac() {
        assert_eq!(AfterCapture::Editor.title(), "Open in the editor");
        assert_eq!(AfterCapture::CopyAndSave.title(), "Copy and save");
    }
}
