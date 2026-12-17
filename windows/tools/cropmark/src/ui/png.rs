//! Saving captures as PNG files. Encoding (with the capture's DPI) is shared:
//! `drawer_win::png`.

use crate::ui::files::{LocalTime, screenshot_file_name, unique_path};
use image::RgbaImage;
use std::io;
use std::path::{Path, PathBuf};

pub use drawer_win::png::{encode_png, write_png};

/// Saves "Screenshot … .png" into `folder` (made if missing), never overwriting.
pub fn save_png(image: &RgbaImage, scale: f32, folder: &Path) -> io::Result<PathBuf> {
    std::fs::create_dir_all(folder)?;
    let path = unique_path(folder, &screenshot_file_name(&LocalTime::now()), Path::exists);
    write_png(image, scale, &path)?;
    Ok(path)
}

/// A PNG in `%TEMP%\Cropmark`, for dragging into other apps.
pub fn temp_png(image: &RgbaImage, scale: f32) -> io::Result<PathBuf> {
    save_png(image, scale, &std::env::temp_dir().join("Cropmark"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::tests::tempdir;

    fn solid(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]))
    }

    #[test]
    fn save_never_overwrites() {
        let d = tempdir();
        let a = save_png(&solid(4, 4), 1.0, &d).unwrap();
        let b = save_png(&solid(4, 4), 1.0, &d).unwrap();
        assert_ne!(a, b);
        assert!(a.exists() && b.exists());
    }

    #[test]
    fn save_makes_the_folder() {
        let d = tempdir().join("new").join("folder");
        assert!(save_png(&solid(4, 4), 1.0, &d).unwrap().exists());
    }

    #[test]
    fn names_follow_the_mac_pattern() {
        let p = save_png(&solid(4, 4), 1.0, &tempdir()).unwrap();
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with("Screenshot ") && name.contains(" at ") && name.ends_with(".png"), "{name}");
    }
}
