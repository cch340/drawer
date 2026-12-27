//! The copies kept before sync changes anything here (Settings › Sync › Earlier versions), one
//! file each in `%APPDATA%\Drawer\Sync\Copies`, named by its time.

use super::engine::Local;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use typemark::library::Library;

const HOUR: u64 = 60 * 60 * 1000;
/// Copies are kept this long.
const KEEP: u64 = 30 * 24 * HOUR;
/// Every copy of the last two days is kept; before that, the first of each hour.
const KEEP_ALL: u64 = 48 * HOUR;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Copy {
    /// Unix milliseconds.
    pub at: u64,
    /// What came next: "Before MacBook Air changed 2 snippets."
    pub why: String,
    pub snippets: Library,
    pub settings: BTreeMap<String, Value>,
}

impl Copy {
    pub fn local(self) -> Local {
        Local { library: self.snippets, settings: self.settings }
    }
}

/// Keeps what's here now, and deletes the copies that are too old. An error means there's no
/// copy, so sync mustn't change anything.
pub fn keep(dir: &Path, local: &Local, why: &str, now: u64) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let at = (now..).find(|at| !path(dir, *at).exists()).unwrap_or(now);
    let copy = Copy { at, why: why.into(), snippets: local.library.clone(), settings: local.settings.clone() };
    let to = path(dir, at);
    let tmp = to.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(&copy).map_err(io::Error::other)?)?;
    std::fs::rename(&tmp, &to)?;
    for old in too_old(&times(dir), now) {
        let _ = std::fs::remove_file(path(dir, old));
    }
    Ok(to)
}

/// The copies there are, newest first. One that can't be read is left out.
pub fn list(dir: &Path) -> Vec<Copy> {
    let mut times = times(dir);
    times.reverse();
    times.into_iter().filter_map(|at| serde_json::from_slice(&std::fs::read(path(dir, at)).ok()?).ok()).collect()
}

fn path(dir: &Path, at: u64) -> PathBuf {
    dir.join(format!("{at}.json"))
}

/// Oldest first. Only files with a name of ours count, so no other is ever deleted.
fn times(dir: &Path) -> Vec<u64> {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut times: Vec<u64> = files.filter_map(|f| f.file_name().to_str()?.strip_suffix(".json")?.parse().ok()).collect();
    times.sort_unstable();
    times
}

/// Which of `times` (oldest first) to delete.
fn too_old(times: &[u64], now: u64) -> Vec<u64> {
    let mut hours = HashSet::new();
    let old = |at: &u64| {
        let age = now.saturating_sub(*at);
        age > KEEP || (age > KEEP_ALL && !hours.insert(at / HOUR))
    };
    times.iter().copied().filter(old).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_come_back_as_they_were_newest_first() {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("copies-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(list(&dir).is_empty());
        let local = Local { library: Library::starter(), settings: [("appearance".to_string(), "dark".into())].into() };
        keep(&dir, &local, "Before one.", 40 * 24 * HOUR).unwrap();
        keep(&dir, &Local::default(), "Before two.", 40 * 24 * HOUR).unwrap();
        std::fs::write(dir.join("notes.json"), "mine").unwrap();
        let all = list(&dir);
        assert_eq!(all.iter().map(|c| c.why.as_str()).collect::<Vec<_>>(), ["Before two.", "Before one."], "two at the same time are both kept");
        assert_eq!(all[1].clone().local(), local);
        keep(&dir, &local, "Later.", 80 * 24 * HOUR).unwrap();
        assert_eq!(list(&dir).len(), 1, "after 30 days they go");
        assert!(dir.join("notes.json").exists(), "nothing else does");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn after_two_days_the_first_of_each_hour_stays() {
        let now = 100 * 24 * HOUR;
        let old = now - 72 * HOUR;
        let times = [now - 31 * 24 * HOUR, old, old + 1, old + HOUR - 1, old + HOUR, now - HOUR, now - HOUR + 1, now];
        assert_eq!(too_old(&times, now), [times[0], old + 1, old + HOUR - 1]);
    }
}
