//! PNG output. Each file carries the image's DPI (96 × scale), so it opens at the size it
//! had on screen in apps that respect DPI.

use image::RgbaImage;
use std::io;
use std::path::Path;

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

#[cfg(test)]
mod tests {
    use super::*;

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
}
