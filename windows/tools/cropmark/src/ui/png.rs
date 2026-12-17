//! PNG output. Each file carries the capture's DPI (96 × scale), so it opens at the size it
//! had on screen in apps that respect DPI.

use crate::ui::files::{LocalTime, screenshot_file_name, unique_path};
use image::RgbaImage;
use std::io;
use std::path::{Path, PathBuf};

pub fn encode_png(image: &RgbaImage, scale: f32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width(), image.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let per_metre = (96.0 * scale / 0.0254).round() as u32;
    encoder.set_pixel_dims(Some(png::PixelDimensions { xppu: per_metre, yppu: per_metre, unit: png::Unit::Meter }));
    let mut writer = encoder.write_header().expect("PNG header into memory");
    writer.write_image_data(image.as_raw()).expect("PNG data into memory");
    writer.finish().expect("PNG end into memory");
    out
}

pub fn write_png(image: &RgbaImage, scale: f32, path: &Path) -> io::Result<()> {
    std::fs::write(path, encode_png(image, scale))
}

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
    fn gradient(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| image::Rgba([(x * 7) as u8, (y * 11) as u8, 99, 255]))
    }
    fn png_info(bytes: &[u8]) -> png::PixelDimensions {
        let decoder = png::Decoder::new(std::io::Cursor::new(bytes.to_vec()));
        let reader = decoder.read_info().unwrap();
        reader.info().pixel_dims.unwrap()
    }

    #[test]
    fn png_carries_dpi() {
        assert_eq!(png_info(&encode_png(&solid(10, 10), 1.25)).xppu, 4724);
        assert_eq!(png_info(&encode_png(&solid(10, 10), 1.0)).xppu, 3780);
    }

    #[test]
    fn png_round_trips_pixels() {
        let img = gradient(37, 23);
        assert_eq!(image::load_from_memory(&encode_png(&img, 1.0)).unwrap().to_rgba8(), img);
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
