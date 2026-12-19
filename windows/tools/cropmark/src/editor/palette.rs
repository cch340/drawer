//! The floating tool palette along the bottom of the editor: tools in groups, the eight colors
//! and a custom one, and the four sizes. Hovering anything names it (with its key) in a capsule
//! above the palette straight away. Port of the Mac `ToolPalette`, sized to fit the editor's
//! smallest window.

use super::canvas::Canvas;
use crate::annotations::model::{PALETTE, StrokeSize, Tool};
use crate::ui::brand::accent;
use crate::ui::theme::ICON_FAMILY;
use egui::color_picker::{Alpha, color_picker_color32};
use egui::{Align2, Color32, FontFamily, FontId, Id, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

/// The palette's height in points.
pub const HEIGHT: f32 = 50.0;
/// Space between the palette and the bottom of the window.
pub const MARGIN: f32 = 16.0;

const GROUPS: [&[Tool]; 4] = [
    &[Tool::Select],
    &[Tool::Arrow, Tool::Line, Tool::Box, Tool::Oval, Tool::Pen, Tool::Highlight],
    &[Tool::Text, Tool::Step],
    &[Tool::Blur, Tool::Crop, Tool::Ruler],
];

const TOOL_BUTTON: Vec2 = vec2(30.0, 34.0);
const SWATCH_BUTTON: Vec2 = vec2(22.0, 34.0);
const SIZE_BUTTON: Vec2 = vec2(24.0, 34.0);
const SEPARATOR: f32 = 9.0;
const SIDE_MARGIN: f32 = 8.0;

/// The palette's width in points: tools, five separators, nine colors, four sizes.
pub const WIDTH: f32 = 2.0 * SIDE_MARGIN
    + 12.0 * TOOL_BUTTON.x
    + 5.0 * SEPARATOR
    + (PALETTE.len() as f32 + 1.0) * SWATCH_BUTTON.x
    + 4.0 * SIZE_BUTTON.x;

fn area_id() -> Id {
    Id::unique("editor palette")
}

/// The palette's layer, so a click on it can be told from a click elsewhere.
pub fn layer() -> egui::LayerId {
    egui::LayerId::new(egui::Order::Middle, area_id())
}

/// The panel's fill: Drawer's popup color, a little see-through.
fn panel_fill(dark: bool) -> Color32 {
    let c = drawer_shell::style::palette_for(dark).popup;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 245)
}

/// Shows the palette, centred `MARGIN` above the bottom of the window. Returns its rect.
pub fn palette(ui: &mut egui::Ui, canvas: &mut Canvas, hint: &mut Option<String>) -> Rect {
    let ctx = ui.ctx().clone();
    let dark = ui.visuals().dark_mode;
    *hint = None;
    let frame = egui::Frame::new()
        .fill(panel_fill(dark))
        .corner_radius(HEIGHT / 2.0)
        .inner_margin(egui::Margin::symmetric(SIDE_MARGIN as i8, ((HEIGHT - TOOL_BUTTON.y) / 2.0) as i8))
        .stroke(Stroke::new(1.0, drawer_shell::style::palette_for(dark).popup_border))
        .shadow(egui::Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 32 }) });
    let response = egui::Area::new(area_id())
        .order(egui::Order::Middle)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -MARGIN))
        .constrain(false)
        .show(&ctx, |ui| {
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    for (i, group) in GROUPS.iter().enumerate() {
                        if i > 0 {
                            separator(ui);
                        }
                        for tool in group.iter() {
                            tool_button(ui, canvas, *tool, hint);
                        }
                    }
                    separator(ui);
                    for (name, color) in PALETTE {
                        swatch(ui, canvas, name, color, hint);
                    }
                    custom_color(ui, canvas, hint);
                    separator(ui);
                    for size in StrokeSize::ALL {
                        size_dot(ui, canvas, size, hint);
                    }
                });
            });
        })
        .response;
    let rect = response.rect;
    if let Some(text) = hint.as_deref() {
        paint_hint(&ctx, text, rect, dark);
    }
    rect
}

fn separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(SEPARATOR, TOOL_BUTTON.y), Sense::hover());
    let x = rect.center().x;
    let color = drawer_shell::style::palette(ui).control_border;
    ui.painter().line_segment([pos2(x, rect.center().y - 11.0), pos2(x, rect.center().y + 11.0)], Stroke::new(1.0, color));
}

fn tool_button(ui: &mut egui::Ui, canvas: &mut Canvas, tool: Tool, hint: &mut Option<String>) {
    let (rect, response) = ui.allocate_exact_size(TOOL_BUTTON, Sense::click());
    let selected = canvas.tool == tool;
    let visuals = ui.visuals().clone();
    // A soft accent circle behind the chosen tool, its icon in the accent.
    let circle = Rect::from_center_size(rect.center(), vec2(30.0, 30.0));
    if selected {
        ui.painter().rect_filled(circle, 15.0, drawer_shell::style::accent_soft(accent(), visuals.dark_mode));
    } else if response.hovered() {
        ui.painter().rect_filled(circle, 15.0, drawer_shell::style::palette(ui).hover);
    }
    let color = if selected { accent() } else { visuals.text_color() };
    let font = FontId::new(16.0, FontFamily::Name(ICON_FAMILY.into()));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, tool.icon(), font, color);
    if response.hovered() {
        *hint = Some(format!("{} ({})", tool.title(), tool.key().to_ascii_uppercase()));
    }
    if response.clicked() {
        canvas.set_tool(tool);
    }
}

/// A ring around the chosen color, in the text color (the accent is for the tool).
fn chosen_ring(ui: &egui::Ui, center: Pos2) {
    ui.painter().circle_stroke(center, 10.5, Stroke::new(2.0, ui.visuals().text_color()));
}

fn swatch(ui: &mut egui::Ui, canvas: &mut Canvas, name: &str, color: Color32, hint: &mut Option<String>) {
    let (rect, response) = ui.allocate_exact_size(SWATCH_BUTTON, Sense::click());
    let c = rect.center();
    ui.painter().circle(c, 8.0, color, Stroke::new(1.0, ui.visuals().text_color().gamma_multiply(0.25)));
    if canvas.color == color {
        chosen_ring(ui, c);
    }
    if response.hovered() {
        *hint = Some(name.to_string());
    }
    if response.clicked() {
        canvas.set_color(color);
    }
}

/// A rainbow dot that opens egui's color picker for any other color (Mac `customColorButton`).
fn custom_color(ui: &mut egui::Ui, canvas: &mut Canvas, hint: &mut Option<String>) {
    let (rect, response) = ui.allocate_exact_size(SWATCH_BUTTON, Sense::click());
    let c = rect.center();
    paint_rainbow(ui.painter(), c, 8.0);
    if !PALETTE.iter().any(|(_, p)| *p == canvas.color) {
        chosen_ring(ui, c);
    }
    if response.hovered() {
        *hint = Some("Other color…".into());
    }
    let mut color = canvas.color;
    let picked = egui::Popup::from_toggle_button_response(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| color_picker_color32(ui, &mut color, Alpha::Opaque));
    if picked.is_some_and(|r| r.inner) && color != canvas.color {
        canvas.set_color(color);
    }
}

/// A disc with the hues around it, like an angular gradient.
fn paint_rainbow(painter: &egui::Painter, center: Pos2, radius: f32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, Color32::WHITE);
    let segments = 36;
    for i in 0..=segments {
        let t = i as f32 / segments as f32;
        let angle = t * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2;
        let color: Color32 = egui::ecolor::Hsva::new(t, 0.9, 1.0, 1.0).into();
        mesh.colored_vertex(center + vec2(angle.cos(), angle.sin()) * radius, color);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// A dot of the size in the current color; the chosen one sits on a soft highlight.
fn size_dot(ui: &mut egui::Ui, canvas: &mut Canvas, size: StrokeSize, hint: &mut Option<String>) {
    let (rect, response) = ui.allocate_exact_size(SIZE_BUTTON, Sense::click());
    let c = rect.center();
    let back = Rect::from_center_size(c, vec2(24.0, 24.0));
    if canvas.size == size {
        ui.painter().rect_filled(back, 12.0, drawer_shell::style::palette(ui).selected);
    } else if response.hovered() {
        ui.painter().rect_filled(back, 12.0, drawer_shell::style::palette(ui).hover);
    }
    let stroke = Stroke::new(0.5, ui.visuals().text_color().gamma_multiply(0.35));
    ui.painter().circle(c, size.dot() / 2.0, canvas.color, stroke);
    if response.hovered() {
        *hint = Some(format!("Size: {} ([ ])", size.title()));
    }
    if response.clicked() {
        canvas.set_size(size);
    }
}

/// The hover label: a capsule centred 6 points above the palette. It takes no clicks.
fn paint_hint(ctx: &egui::Context, text: &str, palette: Rect, dark: bool) {
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, Id::unique("editor palette hint")));
    let color = if dark { Color32::WHITE } else { Color32::from_gray(30) };
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(12.5), color);
    let size = galley.size() + vec2(24.0, 8.0);
    let rect = Rect::from_center_size(pos2(palette.center().x, palette.min.y - 6.0 - size.y / 2.0), size);
    painter.rect_filled(rect, size.y / 2.0, panel_fill(dark));
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
}
