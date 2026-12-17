//! The egui look shared by Drawer's tools: Windows 11 fonts (Segoe UI Variable, Microsoft
//! YaHei for Chinese), Segoe Fluent Icons, light or dark following Windows, and one accent
//! color that each tool picks (Cropmark's is magenta).

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, TextStyle};
use std::sync::{Arc, OnceLock};

/// The font family for Segoe Fluent Icons glyphs (see [`icon`]).
pub const ICON_FAMILY: &str = "icons";

/// Names of the system fonts in [`font_definitions`]' `font_data`, for tools that add families
/// of their own. A name is present only if Windows has that font.
pub mod font_names {
    pub const UI: &str = "segoe-ui-variable";
    pub const SEGOE: &str = "segoe-ui";
    pub const YAHEI: &str = "yahei";
    pub const ICONS: &str = "icons";
    pub const SEMIBOLD: &str = "segoe-ui-semibold";
    pub const YAHEI_BOLD: &str = "yahei-bold";
}

struct FontFiles {
    ui: Option<&'static [u8]>,
    segoe: Option<&'static [u8]>,
    yahei: Option<&'static [u8]>,
    icons: Option<&'static [u8]>,
    semibold: Option<&'static [u8]>,
    yahei_bold: Option<&'static [u8]>,
}

fn font_files() -> &'static FontFiles {
    static FILES: OnceLock<FontFiles> = OnceLock::new();
    FILES.get_or_init(|| {
        let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())).join("Fonts");
        let read = |name: &str| std::fs::read(dir.join(name)).ok().map(|v| &*Box::leak(v.into_boxed_slice()));
        FontFiles {
            ui: read("SegUIVar.ttf"),
            segoe: read("segoeui.ttf"),
            yahei: read("msyh.ttc"),
            icons: read("SegoeIcons.ttf"),
            semibold: read("seguisb.ttf"),
            yahei_bold: read("msyhbd.ttc"),
        }
    })
}

/// Every system font loaded (see [`font_names`]), with the proportional and monospace
/// families and [`ICON_FAMILY`] set up. The files are read from disk once per process.
pub fn font_definitions() -> FontDefinitions {
    use font_names::*;
    let files = font_files();
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: Option<&'static [u8]>| -> Option<String> {
        let bytes = bytes?;
        let mut data = FontData::from_static(bytes);
        data.index = 0;
        fonts.font_data.insert(name.to_string(), Arc::new(data));
        Some(name.to_string())
    };
    let ui = add(UI, files.ui);
    let segoe = add(SEGOE, files.segoe);
    let yahei = add(YAHEI, files.yahei);
    let icons = add(ICONS, files.icons);
    add(SEMIBOLD, files.semibold);
    add(YAHEI_BOLD, files.yahei_bold);

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    for (i, name) in [ui, segoe].into_iter().flatten().enumerate() {
        proportional.insert(i, name);
    }
    proportional.extend(yahei.clone());
    fonts.families.entry(FontFamily::Monospace).or_default().extend(yahei);
    fonts.families.insert(FontFamily::Name(ICON_FAMILY.into()), icons.into_iter().collect());
    fonts
}

/// Light or dark (following Windows), rounded corners, text sizes and spacing, with `accent`
/// for selections and links.
pub fn apply_style(ctx: &egui::Context, accent: Color32) {
    let mut v = if system_dark_mode() { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = accent;
    v.selection.stroke.color = Color32::WHITE;
    v.hyperlink_color = accent;
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(6);
    }
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(20.0));
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
    });
}

/// Fonts, text sizes and colors for one window's egui context.
pub fn install(ctx: &egui::Context, accent: Color32) {
    ctx.set_fonts(font_definitions());
    apply_style(ctx, accent);
}

/// A Segoe Fluent Icons glyph as text.
pub fn icon(glyph: char, size: f32) -> RichText {
    RichText::new(glyph.to_string()).family(FontFamily::Name(ICON_FAMILY.into())).size(size)
}

pub fn system_dark_mode() -> bool {
    drawer_win::registry::apps_use_dark_mode()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_only_name_fonts_that_were_loaded() {
        let fonts = font_definitions();
        for family in fonts.families.values() {
            for name in family {
                assert!(fonts.font_data.contains_key(name), "{name} is in a family but wasn't loaded");
            }
        }
        // Every Windows 11 machine has Segoe UI.
        assert!(fonts.font_data.contains_key(font_names::SEGOE));
    }
}
