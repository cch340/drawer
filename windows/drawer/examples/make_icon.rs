//! Regenerates `assets/drawer.ico` and `assets/app-icon-256.png` (in this crate) from the icon
//! drawn in `src/icon.rs`. Run from anywhere in `windows/`: `cargo run -p drawer --example make_icon`.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, RgbaImage};

const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

fn main() {
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    std::fs::create_dir_all(&assets).expect("create assets");
    // Each size is drawn at that size (sharper than scaling one image down).
    let mut frames = Vec::new();
    for size in SIZES {
        let rgba = drawer::icon::app_rgba(size);
        frames.push(IcoFrame::as_png(&rgba, size, size, ExtendedColorType::Rgba8).expect("encode frame"));
    }
    let mut ico = Vec::new();
    IcoEncoder::new(&mut ico).encode_images(&frames).expect("encode ico");
    std::fs::write(assets.join("drawer.ico"), ico).expect("write drawer.ico");
    let png = RgbaImage::from_raw(256, 256, drawer::icon::app_rgba(256)).expect("256 icon");
    png.save(assets.join("app-icon-256.png")).expect("write app-icon-256.png");
    println!("wrote {} ({} sizes) and app-icon-256.png", assets.join("drawer.ico").display(), SIZES.len());
}
