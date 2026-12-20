//! Typemark's settings, kept as JSON in `%APPDATA%\Typemark\settings.json`. Drawer's Settings
//! window changes them (Typemark and Shortcuts pages). The snippets are in their own file
//! (`library`).

use std::io;
use std::path::{Path, PathBuf};

pub use drawer_win::shortcut::Shortcut;

/// When an abbreviation turns into its text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Expand {
    /// After a space, Enter, Tab or punctuation: an abbreviation that's also a word, or the
    /// start of one, is safe.
    #[default]
    AfterSeparator,
    /// As soon as its last character is typed.
    Immediately,
}

impl Expand {
    pub const ALL: [Expand; 2] = [Expand::AfterSeparator, Expand::Immediately];

    pub fn title(self) -> &'static str {
        match self {
            Expand::AfterSeparator => "After a space, Enter or punctuation",
            Expand::Immediately => "Right away, as the abbreviation is typed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// While paused, nothing expands (and the keyboard isn't watched).
    pub paused: bool,
    /// When snippets expand, unless a snippet says otherwise.
    pub expand: Expand,
    /// Nothing expands in these apps (file names, case doesn't matter).
    pub excluded_apps: Vec<String>,
    /// Pauses or resumes Typemark; none until one is set.
    pub pause_shortcut: Option<Shortcut>,
    /// Opens the snippet search popup; none until one is set.
    pub search_shortcut: Option<Shortcut>,
    /// Notice sentences typed again and again, and offer to make them snippets. What's
    /// noticed is kept in memory only, never written down; off by default.
    pub suggest: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { paused: false, expand: Expand::AfterSeparator, excluded_apps: default_excluded_apps(), pause_shortcut: None, search_shortcut: None, suggest: false }
    }
}

/// Password managers: they type passwords themselves, and an abbreviation inside one is never wanted.
fn default_excluded_apps() -> Vec<String> {
    ["KeePass.exe", "KeePassXC.exe", "1Password.exe", "Bitwarden.exe"].into_iter().map(String::from).collect()
}

impl Settings {
    /// Whether `app` (a file name) is excluded.
    pub fn excludes(&self, app: &str) -> bool {
        self.excluded_apps.iter().any(|a| a.eq_ignore_ascii_case(app))
    }

    pub fn excluded_apps_text(&self) -> String {
        self.excluded_apps.join("\n")
    }

    /// One app per line; blank lines dropped.
    pub fn set_excluded_apps_text(&mut self, text: &str) {
        self.excluded_apps = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect();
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
        appdata.join("Typemark").join(if debug { "settings-debug.json" } else { "settings.json" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_expand_after_a_separator_and_round_trip() {
        let s = Settings::default();
        assert_eq!(s.expand, Expand::AfterSeparator);
        assert!(!s.paused && s.pause_shortcut.is_none());
        assert!(s.excludes("keepassxc.EXE"));
        let dir = std::env::temp_dir().join("typemark-tests").join(format!("settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");
        let mut changed = Settings { expand: Expand::Immediately, ..Settings::default() };
        changed.set_excluded_apps_text("Game.exe\n\n  Other.exe  ");
        assert_eq!(changed.excluded_apps, ["Game.exe", "Other.exe"]);
        changed.save(&path).unwrap();
        assert_eq!(Settings::load(&path), changed);
        std::fs::write(&path, r#"{ "paused": true }"#).unwrap();
        let old = Settings::load(&path);
        assert!(old.paused && old.expand == Expand::AfterSeparator, "missing values get defaults");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
