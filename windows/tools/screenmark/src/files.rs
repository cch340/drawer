//! The recordings' files: their names, finding one that was cut off, and what the panel does
//! with one.

use drawer_win::files::{LocalTime, unique_path};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// "Recording 2026-12-22 at 14.05.33.mp4", or numbered if it's taken, by a recording cut off too.
pub fn new_path(folder: &Path, t: LocalTime) -> PathBuf {
    let name = format!("Recording {:04}-{:02}-{:02} at {:02}.{:02}.{:02}.mp4", t.year, t.month, t.day, t.hour, t.minute, t.second);
    unique_path(folder, &name, |p| p.exists() || crate::recorder::unfinished(p).exists())
}

/// Where the edited version of a recording goes: "… edited.mp4" (or .gif), next to it.
pub fn edited_path(recording: &Path, extension: &str) -> Kept {
    beside_path(recording, "edited", extension)
}

/// The names being written to now: their files may not be there yet.
static KEPT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// A free name that nothing else here is given until this is dropped, so that two windows can
/// save copies of the same video at once.
#[derive(Debug)]
pub struct Kept(PathBuf);

impl std::ops::Deref for Kept {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        KEPT.lock().unwrap_or_else(PoisonError::into_inner).retain(|p| *p != self.0);
    }
}

/// A free name next to `video`: "… `what`.mp4". Keep it until the file is written.
pub fn beside_path(video: &Path, what: &str, extension: &str) -> Kept {
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    let what = format!(" {what}");
    let stem = stem.strip_suffix(what.as_str()).unwrap_or(&stem);
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let taken = |p: &Path| p.exists() || kept.iter().any(|k| k == p);
    let path = unique_path(video.parent().unwrap_or(Path::new(".")), &format!("{stem}{what}.{extension}"), taken);
    kept.push(path.clone());
    Kept(path)
}

/// Recordings in `folder` that were never finished, with the name each would have had.
pub fn cut_off(folder: &Path) -> Vec<(PathBuf, PathBuf)> {
    let Ok(files) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut found: Vec<_> = files
        .flatten()
        .filter_map(|f| {
            let name = f.file_name().into_string().ok()?;
            let stem = name.strip_suffix(".recording.mp4").filter(|s| s.starts_with("Recording "))?;
            Some((f.path(), unique_path(folder, &format!("{stem}.mp4"), Path::exists)))
        })
        .collect();
    found.sort();
    found
}

pub fn show_in_folder(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer reads its command line its own way: the quotes go around the path only.
    std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Opens a file or folder as a double-click in Explorer would.
pub fn open(path: &Path) -> Result<(), String> {
    let result = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(path), None, None, SW_SHOWNORMAL) };
    // Above 32 means it worked.
    if result.0 as isize > 32 { Ok(()) } else { Err("no app opens it".into()) }
}

pub fn recycle(path: &Path) -> Result<(), String> {
    let from: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        ..Default::default()
    };
    let failed = unsafe { SHFileOperationW(&mut operation) } != 0 || operation.fAnyOperationsAborted.as_bool();
    if failed { Err("another app may be using it".into()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_what_was_cut_off() {
        let dir = std::env::temp_dir().join("screenmark-tests").join(format!("files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let t = LocalTime { year: 2026, month: 12, day: 2, hour: 9, minute: 5, second: 3, weekday: 0 };
        let first = new_path(&dir, t);
        assert!(first.ends_with("Recording 2026-12-02 at 09.05.03.mp4"));
        let part = crate::recorder::unfinished(&first);
        std::fs::write(&part, "x").unwrap();
        assert!(new_path(&dir, t).ends_with("Recording 2026-12-02 at 09.05.03 2.mp4"), "an unfinished one keeps its name");
        assert_eq!(cut_off(&dir), [(part.clone(), first.clone())]);
        std::fs::write(&first, "x").unwrap();
        std::fs::write(dir.join("Someone's.recording.mp4"), "x").unwrap();
        assert_eq!(cut_off(&dir), [(part, dir.join("Recording 2026-12-02 at 09.05.03 2.mp4"))], "never over another file, nor one that isn't ours");
        assert!(cut_off(&dir.join("missing")).is_empty());
        assert_eq!(*edited_path(&first, "gif"), *dir.join("Recording 2026-12-02 at 09.05.03 edited.gif"));
        std::fs::write(dir.join("Recording 2026-12-02 at 09.05.03 edited.mp4"), "x").unwrap();
        assert_eq!(*edited_path(&dir.join("Recording 2026-12-02 at 09.05.03 edited.mp4"), "mp4"), *dir.join("Recording 2026-12-02 at 09.05.03 edited 2.mp4"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn two_copies_at_once_get_their_own_names() {
        // Nothing is written: the names alone have to differ.
        let dir = std::env::temp_dir().join("screenmark-tests").join(format!("kept-{}", std::process::id()));
        let video = dir.join("Trip.mov");
        let first = beside_path(&video, "compressed", "mp4");
        let second = beside_path(&video, "compressed", "mp4");
        assert_eq!((&*first, &*second), (&*dir.join("Trip compressed.mp4"), &*dir.join("Trip compressed 2.mp4")));
        drop(first);
        assert_eq!(*beside_path(&video, "compressed", "mp4"), *dir.join("Trip compressed.mp4"), "free again once it's done with");
        let names: Vec<_> = std::thread::scope(|s| {
            let all: Vec<_> = (0..8).map(|_| s.spawn(|| beside_path(&video, "edited", "mp4"))).collect();
            all.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let different: std::collections::HashSet<_> = names.iter().map(|n| n.to_path_buf()).collect();
        assert_eq!(different.len(), 8);
    }
}
