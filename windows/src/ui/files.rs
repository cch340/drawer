//! Screenshot file names: "Screenshot 2026-11-30 at 21.05.09.png", numbered when taken.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LocalTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl LocalTime {
    pub fn now() -> LocalTime {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        LocalTime { year: t.wYear, month: t.wMonth, day: t.wDay, hour: t.wHour, minute: t.wMinute, second: t.wSecond }
    }
}

pub fn screenshot_file_name(t: &LocalTime) -> String {
    format!(
        "Screenshot {:04}-{:02}-{:02} at {:02}.{:02}.{:02}.png",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

/// `folder\file_name`, or with " 2", " 3"… before the extension if that name is taken.
pub fn unique_path(folder: &Path, file_name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = folder.join(file_name);
    if !exists(&first) {
        return first;
    }
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((s, e)) => (s, format!(".{e}")),
        None => (file_name, String::new()),
    };
    (2..)
        .map(|n| folder.join(format!("{stem} {n}{ext}")))
        .find(|p| !exists(p))
        .expect("some number is free")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_format() {
        let t = LocalTime { year: 2026, month: 11, day: 30, hour: 21, minute: 5, second: 9 };
        assert_eq!(screenshot_file_name(&t), "Screenshot 2026-11-30 at 21.05.09.png");
    }

    #[test]
    fn numbering_skips_taken_names() {
        let taken = ["X.png", "X 2.png"];
        let p = unique_path(Path::new("C:\\f"), "X.png", |p| taken.iter().any(|t| p.ends_with(t)));
        assert!(p.ends_with("X 3.png"), "{p:?}");
        assert_eq!(unique_path(Path::new("C:\\f"), "Y.png", |_| false), Path::new("C:\\f\\Y.png"));
    }

    #[test]
    fn now_is_plausible() {
        let t = LocalTime::now();
        assert!(t.year >= 2026 && (1..=12).contains(&t.month));
    }
}
