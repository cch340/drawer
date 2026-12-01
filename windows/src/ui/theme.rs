//! The egui look: Windows 11 fonts (Segoe UI Variable, Microsoft YaHei for Chinese),
//! Segoe Fluent Icons, light or dark following Windows, and magenta as the accent.

use super::brand::MAGENTA;
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, TextStyle};
use std::sync::{Arc, OnceLock};

pub const ICON_FAMILY: &str = "icons";
/// Segoe UI Semibold with YaHei Bold fallback: the annotation text font, for editing text in place.
pub const ANNOTATION_FAMILY: &str = "annotation";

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

/// Fonts, text sizes and colors for one window's egui context.
pub fn install(ctx: &egui::Context) {
    let files = font_files();
    let mut fonts = FontDefinitions::default();
    let mut add = |name: &str, bytes: Option<&'static [u8]>| -> Option<String> {
        let bytes = bytes?;
        let mut data = FontData::from_static(bytes);
        data.index = 0;
        fonts.font_data.insert(name.to_string(), Arc::new(data));
        Some(name.to_string())
    };
    let ui = add("segoe-ui-variable", files.ui);
    let segoe = add("segoe-ui", files.segoe);
    let yahei = add("yahei", files.yahei);
    let icons = add("icons", files.icons);
    let semibold = add("segoe-ui-semibold", files.semibold);
    let yahei_bold = add("yahei-bold", files.yahei_bold);

    let proportional = fonts.families.entry(FontFamily::Proportional).or_default();
    for (i, name) in [ui, segoe.clone()].into_iter().flatten().enumerate() {
        proportional.insert(i, name);
    }
    proportional.extend(yahei.clone());
    fonts.families.entry(FontFamily::Monospace).or_default().extend(yahei);
    fonts.families.insert(FontFamily::Name(ICON_FAMILY.into()), icons.into_iter().collect());
    fonts.families.insert(
        FontFamily::Name(ANNOTATION_FAMILY.into()),
        [semibold, yahei_bold, segoe].into_iter().flatten().collect(),
    );
    ctx.set_fonts(fonts);

    let mut v = if crate::app::registry::apps_use_dark_mode() { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = MAGENTA;
    v.selection.stroke.color = Color32::WHITE;
    v.hyperlink_color = MAGENTA;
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

/// A Segoe Fluent Icons glyph as text.
pub fn icon(glyph: char, size: f32) -> RichText {
    RichText::new(glyph.to_string()).family(FontFamily::Name(ICON_FAMILY.into())).size(size)
}

pub fn system_dark_mode() -> bool {
    crate::app::registry::apps_use_dark_mode()
}
