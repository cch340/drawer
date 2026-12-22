//! Screenmark's settings, kept as JSON in `%APPDATA%\Screenmark\settings.json`. The bar shown
//! before a recording changes most of them, so the next recording starts as the last one did;
//! Drawer's Settings window has the rest.

use std::io;
use std::path::{Path, PathBuf};

pub use drawer_win::shortcut::Shortcut;
use drawer_win::shortcut::{MOD_CONTROL, MOD_SHIFT};

pub const FPS_CHOICES: [u32; 2] = [30, 60];
pub const COUNTDOWN_CHOICES: [u32; 3] = [0, 3, 5];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub fps: u32,
    pub computer_sound: bool,
    pub microphone: bool,
    /// The camera in a round bubble on the screen.
    pub camera: bool,
    /// The pointer in the video.
    pub cursor: bool,
    /// Rings around clicks.
    pub clicks: bool,
    /// Shortcuts as they're pressed (never what's typed).
    pub keys: bool,
    /// Keep the pointer and clicks beside the video instead of in it, for automatic zoom and
    /// the rest in the editor.
    pub polish: bool,
    /// Seconds counted down before a recording starts.
    pub countdown: u32,
    pub save_folder: PathBuf,
    /// Record an area, or stop.
    pub area_shortcut: Option<Shortcut>,
    /// Record the whole screen, or stop.
    pub screen_shortcut: Option<Shortcut>,
    pub pause_shortcut: Option<Shortcut>,
}

/// After Cropmark's Ctrl+Shift+1 to 6.
pub const DEFAULT_AREA: Shortcut = Shortcut::new(0x37, MOD_CONTROL | MOD_SHIFT);
pub const DEFAULT_SCREEN: Shortcut = Shortcut::new(0x38, MOD_CONTROL | MOD_SHIFT);
pub const DEFAULT_PAUSE: Shortcut = Shortcut::new(0x39, MOD_CONTROL | MOD_SHIFT);

impl Default for Settings {
    fn default() -> Self {
        Settings {
            fps: 60,
            computer_sound: true,
            microphone: false,
            camera: false,
            cursor: true,
            clicks: true,
            keys: false,
            polish: false,
            countdown: 3,
            save_folder: default_save_folder(),
            area_shortcut: Some(DEFAULT_AREA),
            screen_shortcut: Some(DEFAULT_SCREEN),
            pause_shortcut: Some(DEFAULT_PAUSE),
        }
    }
}

/// `Videos\Screen Recordings`, where Windows' Snipping Tool saves its own.
pub fn default_save_folder() -> PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    let videos = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None).ok().map(|p| {
            let path = PathBuf::from(p.to_string().unwrap_or_default());
            CoTaskMemFree(Some(p.0 as *const _));
            path
        })
    };
    videos
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Videos"))
        .join("Screen Recordings")
}

impl Settings {
    /// `%APPDATA%\Screenmark\settings.json`.
    pub fn path() -> PathBuf {
        PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Screenmark").join("settings.json")
    }

    /// Missing file: defaults. Unreadable file: renamed to `<name>.bad`, then defaults.
    pub fn load(path: &Path) -> Settings {
        let Ok(text) = std::fs::read_to_string(path) else { return Settings::default() };
        match serde_json::from_str::<Settings>(&text) {
            Ok(s) => s.tidied(),
            Err(_) => {
                let _ = std::fs::rename(path, path.with_extension("json.bad"));
                Settings::default()
            }
        }
    }

    /// With values nobody can choose put right (a file edited by hand, or from elsewhere).
    pub fn tidied(mut self) -> Settings {
        if !FPS_CHOICES.contains(&self.fps) {
            self.fps = 60;
        }
        self.countdown = self.countdown.min(10);
        self
    }

    /// Writes to a temporary file, then renames it over the real one.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).map_err(io::Error::other)?)?;
        std::fs::rename(&tmp, path)
    }

    pub fn restore_default_shortcuts(&mut self) {
        (self.area_shortcut, self.screen_shortcut, self.pause_shortcut) = (Some(DEFAULT_AREA), Some(DEFAULT_SCREEN), Some(DEFAULT_PAUSE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join("screenmark-tests").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn saved_and_loaded() {
        let path = dir("settings").join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let s = Settings { fps: 30, microphone: true, pause_shortcut: None, ..Default::default() };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_odd_values_put_right() {
        let path = dir("damaged").join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        assert!(path.with_extension("json.bad").exists());
        std::fs::write(&path, r#"{ "fps": 7, "countdown": 900 }"#).unwrap();
        let s = Settings::load(&path);
        assert_eq!((s.fps, s.countdown), (60, 10));
    }

    #[test]
    fn the_microphone_camera_and_keys_are_off_until_asked_for() {
        let s = Settings::default();
        assert!(!s.microphone && !s.camera && !s.keys);
    }
}
