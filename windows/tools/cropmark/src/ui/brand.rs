//! Cropmark's look: one accent color (Drawer's, magenta unless changed in Settings ›
//! Appearance), and printer's crop marks wherever something is being framed. Port of the Mac
//! `Brand.swift`.

use egui::Color32;

/// Process-ink magenta, #E0218A: Cropmark's own color (the default accent, and the harness's
/// test color).
pub const MAGENTA: Color32 = Color32::from_rgb(0xE0, 0x21, 0x8A);

/// The accent, for the one primary or selected thing in each place.
pub fn accent() -> Color32 {
    drawer_shell::theme::accent()
}

pub use drawer_shell::marks::{crop_marks_path, crop_marks_segments, paint_crop_marks, paint_hud_label};
