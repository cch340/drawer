//! Types shared by capture, the editor, pins and export.

use image::RgbaImage;

/// A rectangle in whole physical pixels (shared by Drawer's tools).
pub use drawer_shell::PixelRect;

/// A captured image and the scale (DPI / 96) of the monitor it came from.
#[derive(Clone, Debug)]
pub struct Screenshot {
    pub image: RgbaImage,
    pub scale: f32,
}
