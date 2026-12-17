//! Regenerates `assets/cropmark.ico` and `assets/app-icon-256.png` from the Mac app icon.
//! Run from `windows/`: `cargo run --example make_icon`.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::imageops::{FilterType, resize};
use image::{ExtendedColorType, RgbaImage};

const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// An ICO file holding `source` scaled to every size in `SIZES`.
fn make_ico(source: &RgbaImage) -> Result<Vec<u8>, image::ImageError> {
    let mut frames = Vec::new();
    for size in SIZES {
        let scaled = resize(source, size, size, FilterType::Lanczos3);
        frames.push(IcoFrame::as_png(scaled.as_raw(), size, size, ExtendedColorType::Rgba8)?);
    }
    let mut out = Vec::new();
    IcoEncoder::new(&mut out).encode_images(&frames)?;
    Ok(out)
}

fn main() {
    let source = image::open("../macos/Resources/AppIcon-preview.png").expect("read ../macos/Resources/AppIcon-preview.png").to_rgba8();
    std::fs::create_dir_all("assets").expect("create assets");
    let ico = make_ico(&source).expect("encode ico");
    std::fs::write("assets/cropmark.ico", ico).expect("write cropmark.ico");
    resize(&source, 256, 256, FilterType::Lanczos3).save("assets/app-icon-256.png").expect("write app-icon-256.png");
    println!("wrote assets/cropmark.ico ({} sizes) and assets/app-icon-256.png", SIZES.len());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ico_holds_eight_sizes() {
        let ico = make_ico(&RgbaImage::new(512, 512)).unwrap();
        // ICONDIR: reserved 0, type 1, then the image count.
        assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 8);
    }
}
