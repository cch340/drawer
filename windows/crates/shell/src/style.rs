//! Drawer's design tokens: the colors every tool's windows use, in light and dark, plus the
//! spacing, corner and text sizes. Windows 11's own Settings is the model. The accent is
//! separate (`theme::accent`): it's the user's choice.
//!
//! Spacing steps 4/8/12/16/24/32; corners 4 (controls), 8 (cards, windows), 12 (popups);
//! text 12 (notes), 14 (body), 20 (section titles), 28 (page titles).

use egui::Color32;

/// One theme's colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// A window's background (Settings, the editor's chrome).
    pub window: Color32,
    /// A card on the window background (one setting, a group of rows).
    pub card: Color32,
    pub card_border: Color32,
    /// Lines between rows inside a card.
    pub divider: Color32,
    pub text: Color32,
    /// Descriptions, notes, meta lines (4.5:1 on `card` and `window`).
    pub text_secondary: Color32,
    /// Text on something disabled.
    pub text_disabled: Color32,
    /// A plain button or field.
    pub control: Color32,
    pub control_hover: Color32,
    pub control_border: Color32,
    /// Behind the selected sidebar item, a hovered row.
    pub hover: Color32,
    pub selected: Color32,
    /// A keycap's face and edge.
    pub keycap: Color32,
    pub keycap_border: Color32,
    /// A small tile behind an icon (history rows).
    pub tile: Color32,
    /// Behind a document (the editor's screenshot).
    pub canvas: Color32,
    /// A popup or floating panel, and its edge.
    pub popup: Color32,
    pub popup_border: Color32,
    /// A text field.
    pub field: Color32,
    pub field_border: Color32,
    /// Warnings (a shortcut that's taken).
    pub warning: Color32,
}

pub const LIGHT: Palette = Palette {
    window: Color32::from_rgb(0xF3, 0xF3, 0xF3),
    card: Color32::from_rgb(0xFB, 0xFB, 0xFB),
    card_border: Color32::from_rgb(0xE5, 0xE5, 0xE5),
    divider: Color32::from_rgb(0xEA, 0xEA, 0xEA),
    text: Color32::from_rgb(0x1A, 0x1A, 0x1A),
    text_secondary: Color32::from_rgb(0x5C, 0x5C, 0x5C),
    text_disabled: Color32::from_rgb(0xA0, 0xA0, 0xA0),
    control: Color32::from_rgb(0xFB, 0xFB, 0xFB),
    control_hover: Color32::from_rgb(0xF0, 0xF0, 0xF0),
    control_border: Color32::from_rgb(0xDA, 0xDA, 0xDA),
    hover: Color32::from_rgb(0xEC, 0xEC, 0xEC),
    selected: Color32::from_rgb(0xE6, 0xE6, 0xE6),
    keycap: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    keycap_border: Color32::from_rgb(0xD6, 0xD6, 0xD6),
    tile: Color32::from_rgb(0xEF, 0xEF, 0xEF),
    canvas: Color32::from_rgb(0xE9, 0xE9, 0xEB),
    popup: Color32::from_rgb(0xF9, 0xF9, 0xF9),
    popup_border: Color32::from_rgb(0xD9, 0xD9, 0xD9),
    field: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    field_border: Color32::from_rgb(0xE3, 0xE3, 0xE3),
    warning: Color32::from_rgb(0x9D, 0x53, 0x00),
};

pub const DARK: Palette = Palette {
    window: Color32::from_rgb(0x20, 0x20, 0x20),
    card: Color32::from_rgb(0x2B, 0x2B, 0x2B),
    card_border: Color32::from_rgb(0x1C, 0x1C, 0x1C),
    divider: Color32::from_rgb(0x1F, 0x1F, 0x1F),
    text: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    text_secondary: Color32::from_rgb(0xC8, 0xC8, 0xC8),
    text_disabled: Color32::from_rgb(0x78, 0x78, 0x78),
    control: Color32::from_rgb(0x2D, 0x2D, 0x2D),
    control_hover: Color32::from_rgb(0x35, 0x35, 0x35),
    control_border: Color32::from_rgb(0x45, 0x45, 0x45),
    hover: Color32::from_rgb(0x2D, 0x2D, 0x2D),
    selected: Color32::from_rgb(0x33, 0x33, 0x33),
    keycap: Color32::from_rgb(0x3A, 0x3A, 0x3A),
    keycap_border: Color32::from_rgb(0x4A, 0x4A, 0x4A),
    tile: Color32::from_rgb(0x33, 0x33, 0x33),
    canvas: Color32::from_rgb(0x16, 0x16, 0x16),
    popup: Color32::from_rgb(0x24, 0x24, 0x24),
    popup_border: Color32::from_rgb(0x3A, 0x3A, 0x3A),
    field: Color32::from_rgb(0x2E, 0x2E, 0x2E),
    field_border: Color32::from_rgb(0x3A, 0x3A, 0x3A),
    warning: Color32::from_rgb(0xFF, 0x9F, 0x1A),
};

/// The palette for dark or light.
pub fn palette_for(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

/// The palette a `Ui` draws with (its context's theme).
pub fn palette(ui: &egui::Ui) -> &'static Palette {
    palette_for(ui.visuals().dark_mode)
}

/// The accent, see-through: behind a selected row or a chosen tool.
pub fn accent_soft(accent: Color32, dark: bool) -> Color32 {
    let alpha = if dark { 0.24 } else { 0.14 };
    Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), (alpha * 255.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG relative luminance.
    fn luminance(c: Color32) -> f32 {
        let lin = |v: u8| {
            let v = v as f32 / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_is_readable_on_every_surface() {
        for p in [&LIGHT, &DARK] {
            for surface in [p.window, p.card, p.popup, p.control, p.selected, p.field] {
                assert!(contrast(p.text, surface) >= 7.0, "text on {surface:?}");
                assert!(contrast(p.text_secondary, surface) >= 4.5, "secondary text on {surface:?}: {}", contrast(p.text_secondary, surface));
            }
            assert!(contrast(p.warning, p.card) >= 4.5, "warning on a card");
        }
    }

    #[test]
    fn the_soft_accent_is_see_through() {
        let soft = accent_soft(Color32::from_rgb(0xE0, 0x21, 0x8A), false);
        assert!(soft.a() < 60);
        assert!(accent_soft(Color32::RED, true).a() > soft.a());
    }
}
