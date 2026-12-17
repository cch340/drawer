//! Cropmark's egui look: Drawer's shared Windows 11 look (`drawer_shell::theme`) with magenta
//! as the accent, plus the annotation font for editing text in place.

use super::brand::MAGENTA;
use drawer_shell::theme::{self as shared, font_names};
use egui::FontFamily;

pub use drawer_shell::theme::{ICON_FAMILY, icon, system_dark_mode};

/// Segoe UI Semibold with YaHei Bold fallback: the annotation text font, for editing text in place.
pub const ANNOTATION_FAMILY: &str = "annotation";

/// Fonts, text sizes and colors for one window's egui context.
pub fn install(ctx: &egui::Context) {
    let mut fonts = shared::font_definitions();
    let annotation = [font_names::SEMIBOLD, font_names::YAHEI_BOLD, font_names::SEGOE]
        .into_iter()
        .filter(|name| fonts.font_data.contains_key(*name))
        .map(String::from)
        .collect();
    fonts.families.insert(FontFamily::Name(ANNOTATION_FAMILY.into()), annotation);
    ctx.set_fonts(fonts);
    shared::apply_style(ctx, MAGENTA);
}
