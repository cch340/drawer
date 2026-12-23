//! The egui look shared by Drawer's tools: Windows 11 fonts (Segoe UI Variable, Microsoft
//! YaHei for Chinese, Segoe UI Emoji), Segoe Fluent Icons, light or dark (following Windows unless the user
//! picks one), and one accent color for every tool, chosen in Drawer's Settings.

use egui::epaint::text::{FallbackRequest, FontInsert, FontTweak};
use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText, TextStyle};
use std::sync::{Arc, OnceLock};

/// The font family for Segoe Fluent Icons glyphs (see [`icon`]).
pub const ICON_FAMILY: &str = "icons";
/// Segoe UI Semibold (YaHei Bold for Chinese): titles and headings (see [`semibold`]).
pub const SEMIBOLD_FAMILY: &str = "semibold";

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

/// A font file from Windows' Fonts folder, kept for as long as the process runs.
fn read(name: &str) -> Option<&'static [u8]> {
    let dir = std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into())).join("Fonts");
    std::fs::read(dir.join(name)).ok().map(|v| &*Box::leak(v.into_boxed_slice()))
}

fn font_files() -> &'static FontFiles {
    static FILES: OnceLock<FontFiles> = OnceLock::new();
    FILES.get_or_init(|| {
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
    let semibold: Vec<String> = [SEMIBOLD, YAHEI_BOLD, UI, SEGOE].into_iter().filter(|n| fonts.font_data.contains_key(*n)).map(String::from).collect();
    fonts.families.insert(FontFamily::Name(SEMIBOLD_FAMILY.into()), semibold);
    fonts
}

/// Segoe UI Emoji, for a character none of the other fonts has. It's 13 MB, so it's read the
/// first time one turns up. Only for the families here: a tool's own family may be for text it
/// also draws without egui, where there are no emoji (Cropmark's annotations).
fn emoji_font(request: &FallbackRequest<'_>) -> Option<FontInsert> {
    static EMOJI: OnceLock<Option<&'static [u8]>> = OnceLock::new();
    let for_text = match request.family {
        FontFamily::Proportional | FontFamily::Monospace => true,
        FontFamily::Name(name) => &**name == SEMIBOLD_FAMILY,
    };
    if !for_text {
        return None;
    }
    let bytes = (*EMOJI.get_or_init(|| read("seguiemj.ttf")))?;
    // Lowered to the middle of the capitals next to them; egui sets them higher than Windows does.
    let data = FontData::from_static(bytes).tweak(FontTweak { y_offset_factor: 0.18, ..Default::default() });
    Some(FontInsert::new("segoe-ui-emoji", data, Vec::new()))
}

/// Gives a window's egui context `fonts` ([`font_definitions`], or those and a tool's own
/// families), and emoji.
pub fn set_fonts(ctx: &egui::Context, fonts: FontDefinitions) {
    ctx.set_fonts(fonts);
    ctx.set_font_providers(vec![Arc::new(emoji_font)]);
}

/// Light or dark as the appearance says (Windows' choice by default), rounded corners, text
/// sizes and spacing, with the appearance's accent for selections and links. Calling it again
/// on a context restyles it (after the appearance changes).
pub fn apply_style(ctx: &egui::Context) {
    let accent = accent();
    let dark = dark_mode();
    // Pinned to one theme, so egui doesn't switch to an unstyled one when Windows changes.
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    let p = crate::style::palette_for(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.selection.bg_fill = accent;
    v.selection.stroke.color = Color32::WHITE;
    v.hyperlink_color = accent;
    // Windows 11 surfaces (`style::Palette`), so egui's own widgets match Drawer's.
    v.panel_fill = p.window;
    v.window_fill = p.popup;
    v.window_stroke = egui::Stroke::new(1.0, p.popup_border);
    v.faint_bg_color = p.card;
    v.extreme_bg_color = p.field;
    v.code_bg_color = p.tile;
    v.weak_text_color = Some(p.text_secondary);
    v.override_text_color = None;
    v.widgets.noninteractive.bg_fill = p.card;
    v.widgets.noninteractive.weak_bg_fill = p.card;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, p.card_border);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, p.text);
    for (w, fill) in [(&mut v.widgets.inactive, p.control), (&mut v.widgets.hovered, p.control_hover), (&mut v.widgets.active, p.selected), (&mut v.widgets.open, p.control_hover)] {
        w.bg_fill = fill;
        w.weak_bg_fill = fill;
        w.bg_stroke = egui::Stroke::new(1.0, p.control_border);
        w.fg_stroke = egui::Stroke::new(1.0, p.text);
        w.expansion = 0.0;
    }
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.corner_radius = CornerRadius::same(4);
    }
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(8);
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 40 }) };    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Heading, FontId::proportional(20.0));
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size.y = 32.0;
    });
}

/// Fonts, text sizes and colors for one window's egui context.
pub fn install(ctx: &egui::Context) {
    set_fonts(ctx, font_definitions());
    apply_style(ctx);
}

/// Light, dark, or whatever Windows uses for apps.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeChoice {
    #[default]
    System,
    Light,
    Dark,
}

/// Every tool's look: one theme and one accent color, set by Drawer from its settings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Appearance {
    pub theme: ThemeChoice,
    pub accent: Color32,
}

/// Magenta, Cropmark's color, until Drawer says otherwise.
pub const DEFAULT_ACCENT: Color32 = Color32::from_rgb(0xE0, 0x21, 0x8A);

static APPEARANCE: std::sync::RwLock<Appearance> = std::sync::RwLock::new(Appearance { theme: ThemeChoice::System, accent: DEFAULT_ACCENT });

/// Sets the look for windows styled from now on. Hosts restyle open ones (`Host::restyle`).
pub fn set_appearance(appearance: Appearance) {
    *APPEARANCE.write().expect("appearance lock") = appearance;
}

pub fn appearance() -> Appearance {
    *APPEARANCE.read().expect("appearance lock")
}

/// The accent color every tool uses for the one primary or selected thing in each place.
pub fn accent() -> Color32 {
    appearance().accent
}

/// Whether windows are dark: the theme setting, or Windows' app mode when it's System.
pub fn dark_mode() -> bool {
    match appearance().theme {
        ThemeChoice::System => system_dark_mode(),
        ThemeChoice::Light => false,
        ThemeChoice::Dark => true,
    }
}
/// Text in Segoe UI Semibold at `size` points.
pub fn semibold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).family(FontFamily::Name(SEMIBOLD_FAMILY.into())).size(size)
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

    #[test]
    fn emoji_are_drawn_in_color_in_text_only() {
        let ctx = egui::Context::default();
        install(&ctx);
        let mut seen = Vec::new();
        let mut output = ctx.run_ui(Default::default(), |ui| {
            for family in [FontFamily::Proportional, FontFamily::Name(SEMIBOLD_FAMILY.into()), FontFamily::Name(ICON_FAMILY.into())] {
                let galley = ui.painter().layout_no_wrap("a🔵🍜🏘📊💰📍📎⏱\u{FE0F}".into(), FontId::new(14.0, family), Color32::WHITE);
                seen.push(galley.rows[0].glyphs.iter().filter(|g| g.is_color).count());
            }
        });
        // Nothing is drawn here, and egui checks that nobody forgot to.
        output.textures_delta.clear();
        assert_eq!(seen[..3], [8, 8, 0], "each emoji but not the letter, and none among the icons");
    }
}
