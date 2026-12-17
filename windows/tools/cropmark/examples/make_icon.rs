//! Regenerates `assets/cropmark.ico` and `assets/app-icon-256.png` (in this crate) from the
//! Mac app icon. Run from anywhere in `windows/`: `cargo run -p cropmark --example make_icon`.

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
    // This crate is windows/tools/cropmark; the Mac icon is in macos/Resources at the repo root.
    let crate_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let source_path = crate_dir.join("../../../macos/Resources/AppIcon-preview.png");
    let source = image::open(&source_path)
        .unwrap_or_else(|e| panic!("read {}: {e}", source_path.display()))
        .to_rgba8();
    let assets = crate_dir.join("assets");
    std::fs::create_dir_all(&assets).expect("create assets");
    let ico = make_ico(&source).expect("encode ico");
    std::fs::write(assets.join("cropmark.ico"), ico).expect("write cropmark.ico");
    resize(&source, 256, 256, FilterType::Lanczos3).save(assets.join("app-icon-256.png")).expect("write app-icon-256.png");
    println!("wrote {} ({} sizes) and app-icon-256.png", assets.join("cropmark.ico").display(), SIZES.len());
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
