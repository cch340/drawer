//! What was chosen in Drawer's panel, how much and when last, so that it comes first. Kept in
//! `%APPDATA%\Drawer\panel.json`. What was typed isn't kept, and nothing of this is exported or
//! synced.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    /// Each time counts 1, and half as much every two weeks.
    pub count: f64,
    /// Seconds since 1970.
    pub last: f64,
}

const MOST: usize = 200;
const HALF: f64 = 14.0 * 24.0 * 3600.0;

/// By default it keeps nothing after Drawer quits (the harness and tests).
#[derive(Default)]
pub struct Used {
    entries: HashMap<String, Entry>,
    file: Option<PathBuf>,
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

impl Used {
    pub fn path() -> PathBuf {
        crate::settings::DrawerSettings::path(false).with_file_name("panel.json")
    }

    /// `before`: the features used last, newest first, as versions up to 1.5.1 kept them. They
    /// count when there's no file yet.
    pub fn load(file: &Path, before: &[String]) -> Used {
        let saved = std::fs::read(file).ok().and_then(|data| serde_json::from_slice(&data).ok());
        let is_new = saved.is_none();
        let entries = saved.unwrap_or_else(|| {
            let now = now();
            before.iter().enumerate().rev().map(|(i, key)| (key.clone(), Entry { count: 1.0, last: now - i as f64 })).collect()
        });
        let used = Used { entries, file: Some(file.into()) };
        // The settings don't have them from now on.
        if is_new && !before.is_empty() {
            used.save();
        }
        used
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Newest first.
    pub fn recent(&self) -> Vec<&str> {
        let mut all: Vec<(&String, f64)> = self.entries.iter().map(|(key, e)| (key, e.last)).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        all.into_iter().map(|(key, _)| key.as_str()).collect()
    }

    /// How much `key` is used; 0 for never.
    pub fn weight(&self, key: &str, now: f64) -> f64 {
        self.entries.get(key).map_or(0.0, |e| e.count * 0.5f64.powf((now - e.last).max(0.0) / HALF))
    }

    /// How much each thing is used whose name starts with `kind`.
    pub fn weights(&self, kind: &str, now: f64) -> HashMap<String, f64> {
        self.entries.keys().filter(|key| key.starts_with(kind)).map(|key| (key.clone(), self.weight(key, now))).collect()
    }

    pub fn note(&mut self, key: &str, now: f64) {
        let count = self.weight(key, now) + 1.0;
        self.entries.insert(key.into(), Entry { count, last: now });
        let old: Vec<String> = self.recent().into_iter().skip(MOST).map(String::from).collect();
        for key in old {
            self.entries.remove(&key);
        }
        self.save();
    }

    pub fn forget(&mut self) {
        self.entries.clear();
        self.save();
    }

    /// Writes to a temporary file, then renames it over the real one.
    fn save(&self) {
        let Some(file) = &self.file else { return };
        let write = || {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let new = file.with_extension("json.tmp");
            std::fs::write(&new, serde_json::to_vec(&self.entries).map_err(std::io::Error::other)?)?;
            std::fs::rename(&new, file)
        };
        if let Err(e) = write() {
            eprintln!("couldn't keep what was used in the panel: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_used_and_how_long_that_counts() {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("used-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("panel.json");
        let now = now() + 1.0;
        let before = ["history".to_string(), "capture-area".to_string()];
        let mut used = Used::load(&file, &before);
        assert_eq!(used.recent(), ["history", "capture-area"], "from versions up to 1.5.1");
        assert_eq!(Used::load(&file, &[]).recent(), ["history", "capture-area"], "kept at once: the settings lose them");
        used.note("capture-area", now);
        let again = Used::load(&file, &["settings-general".into()]);
        assert_eq!(again.recent(), ["capture-area", "history"], "the old list isn't read again");
        assert!((again.weight("capture-area", now) - used.weight("capture-area", now)).abs() < 1e-9, "a file's numbers may be off by their last digit");
        assert!(used.weight("capture-area", now) > used.weight("history", now) && used.weight("never", now) == 0.0);
        let later = used.weight("capture-area", now + HALF);
        assert!((later * 2.0 - used.weight("capture-area", now)).abs() < 0.001, "half as much after two weeks");
        for i in 0..250 {
            used.note(&format!("app:{i}"), now + 1.0 + f64::from(i));
        }
        assert!(used.entries.len() == MOST && used.recent()[0] == "app:249" && used.weight("history", now) == 0.0);
        used.forget();
        assert!(Used::load(&file, &before).is_empty(), "forgotten");
        std::fs::write(&file, "{ nope").unwrap();
        assert!(Used::load(&file, &[]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
