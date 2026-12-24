//! Clipmark's settings, kept as JSON in `%APPDATA%\Clipmark\settings.json`. Drawer's Settings
//! window changes them (Clipboard and Shortcuts pages).

use crate::actions::Action;
use drawer_win::shortcut::{MOD_ALT, MOD_CONTROL, MOD_WIN};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

pub use drawer_win::shortcut::Shortcut;

/// Ctrl+Alt+V. Ctrl+Shift+V is left alone: many apps use it to paste plain text.
pub const DEFAULT_SHORTCUT: Shortcut = Shortcut::new(0x56, MOD_CONTROL | MOD_ALT);
/// Ctrl+Alt+T, for Text actions.
pub const DEFAULT_ACTIONS_SHORTCUT: Shortcut = Shortcut::new(0x54, MOD_CONTROL | MOD_ALT);
/// Win+V, which Windows uses for its own clipboard history unless told to leave it alone.
pub const WIN_V: Shortcut = Shortcut::new(0x56, MOD_WIN);

/// What pasting a table row (split by Cropmark) puts on the clipboard.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RowsAs {
    /// The row's picture (the text stays searchable).
    #[default]
    Image,
    /// The row's text, columns separated by tabs (lands in a spreadsheet's cells).
    Text,
    /// Both: each app takes what it prefers.
    Both,
}

impl RowsAs {
    pub const ALL: [RowsAs; 3] = [RowsAs::Image, RowsAs::Text, RowsAs::Both];

    pub fn title(self) -> &'static str {
        match self {
            RowsAs::Image => "As an image",
            RowsAs::Text => "As text (columns separated by tabs)",
            RowsAs::Both => "As both: each app takes what it prefers",
        }
    }
}

/// How many unpinned clips Settings offers to keep.
pub const MAX_CLIPS_CHOICES: [usize; 6] = [100, 250, 500, 1000, 2000, 5000];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Opens the history; `None` when removed in Settings.
    pub shortcut: Option<Shortcut>,
    /// Win+V opens the history too (Windows' own clipboard history then gives it up).
    pub win_v: bool,
    /// Unpinned clips to keep; older ones are deleted. Pinned clips are always kept.
    pub max_clips: usize,
    /// Images bigger than this (in MB, as the app offered them) aren't kept.
    pub max_image_mb: u32,
    /// While paused, nothing new is kept.
    pub paused: bool,
    /// Keep the history out of screenshots, recordings and screen sharing.
    pub hide_from_capture: bool,
    /// Copies from these apps (file names, case doesn't matter) are never kept. Password
    /// managers mostly mark their copies as private anyway; this catches the ones that don't.
    pub ignored_apps: Vec<String>,
    /// What pasting a table row puts on the clipboard.
    pub rows_as: RowsAs,
    /// Search also matches a word's letters in order (`gcm` finds "git commit -m"). Off by
    /// default: with hashes, IDs and amounts, a few letters in order turn up in almost any long text.
    pub fuzzy_search: bool,
    /// Text actions are on: a shortcut offers things to do with the text selected in any app.
    pub text_actions: bool,
    /// Opens Text actions; `None` when removed in Settings.
    pub actions_shortcut: Option<Shortcut>,
    /// Shortcuts that run one text action straight away, without the panel. None at first: each
    /// takes its keys from every other app.
    #[serde(deserialize_with = "known_actions")]
    pub action_shortcuts: BTreeMap<Action, Shortcut>,
}

/// Reads shortcuts by action, leaving out what this version doesn't know, so that an action from
/// a newer one doesn't make the whole file unreadable.
pub fn known_actions<'de, D: serde::Deserializer<'de>>(from: D) -> Result<BTreeMap<Action, Shortcut>, D::Error> {
    let all: BTreeMap<String, serde_json::Value> = serde::Deserialize::deserialize(from)?;
    let known = |(name, keys)| Some((serde_json::from_value(serde_json::Value::String(name)).ok()?, serde_json::from_value(keys).ok()?));
    Ok(all.into_iter().filter_map(known).collect())
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            shortcut: Some(DEFAULT_SHORTCUT),
            win_v: false,
            max_clips: 500,
            max_image_mb: 20,
            paused: false,
            hide_from_capture: true,
            ignored_apps: default_ignored_apps(),
            rows_as: RowsAs::Image,
            fuzzy_search: false,
            text_actions: true,
            actions_shortcut: Some(DEFAULT_ACTIONS_SHORTCUT),
            action_shortcuts: BTreeMap::new(),
        }
    }
}

pub fn default_ignored_apps() -> Vec<String> {
    ["KeePass.exe", "KeePassXC.exe", "1Password.exe", "Bitwarden.exe", "Dashlane.exe", "LastPass.exe"].map(String::from).to_vec()
}

impl Settings {
    pub fn ignores_app(&self, app: &str) -> bool {
        !app.is_empty() && self.ignored_apps.iter().any(|a| a.eq_ignore_ascii_case(app))
    }

    /// The ignored apps as Settings edits them: one per line.
    pub fn ignored_apps_text(&self) -> String {
        self.ignored_apps.join("\n")
    }

    /// Takes the ignored apps from Settings' text: one per line, blank lines and repeats dropped.
    pub fn set_ignored_apps_text(&mut self, text: &str) {
        let mut apps: Vec<String> = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if !apps.iter().any(|a| a.eq_ignore_ascii_case(line)) {
                apps.push(line.to_string());
            }
        }
        self.ignored_apps = apps;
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
        let s = Settings { paused: true, max_clips: 42, shortcut: None, ..Settings::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s, "a removed shortcut stays removed");
        std::fs::write(&path, r#"{ "maxClips": 7 }"#).unwrap();
        let partial = Settings::load(&path);
        assert_eq!(partial.max_clips, 7);
        assert_eq!(partial.shortcut, Some(DEFAULT_SHORTCUT), "missing fields take defaults");
        assert!(partial.hide_from_capture && !partial.win_v);
    }

    #[test]
    fn files_from_the_first_version_still_load() {
        let dir = tempdir();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{ "shortcut": { "vk": 86, "mods": 3 }, "maxClips": 500, "paused": false }"#).unwrap();
        let settings = Settings::load(&path);
        assert_eq!(settings.shortcut, Some(DEFAULT_SHORTCUT));
        assert!(settings.text_actions && settings.actions_shortcut == Some(DEFAULT_ACTIONS_SHORTCUT), "Text actions, from before they were there");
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
    fn an_action_from_a_newer_version_is_left_out() {
        let dir = tempdir();
        let path = dir.join("settings.json");
        std::fs::write(&path, r#"{ "maxClips": 100, "actionShortcuts": { "tidyJson": { "vk": 74, "mods": 3 }, "translate": { "vk": 75, "mods": 3 } } }"#).unwrap();
        let settings = Settings::load(&path);
        assert_eq!(settings.max_clips, 100, "the rest still loads");
        assert_eq!(settings.action_shortcuts, BTreeMap::from([(Action::TidyJson, Shortcut::new(74, MOD_CONTROL | MOD_ALT))]));
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn shortcut_names() {
        assert_eq!(DEFAULT_SHORTCUT.display(), "Ctrl+Alt+V");
        assert_eq!(WIN_V.display(), "Win+V");
        assert_eq!(DEFAULT_ACTIONS_SHORTCUT.display(), "Ctrl+Alt+T");
    }

    #[test]
    fn ignored_apps_match_without_case() {
        let s = Settings::default();
        assert!(s.ignores_app("keepass.exe"));
        assert!(!s.ignores_app("notepad.exe"));
        assert!(!s.ignores_app(""));
    }

    #[test]
    fn ignored_apps_text_drops_blanks_and_repeats() {
        let mut s = Settings::default();
        s.set_ignored_apps_text("  KeePass.exe \n\nkeepass.exe\nSecret.exe\n");
        assert_eq!(s.ignored_apps, ["KeePass.exe", "Secret.exe"]);
        assert_eq!(s.ignored_apps_text(), "KeePass.exe\nSecret.exe");
    }
}
