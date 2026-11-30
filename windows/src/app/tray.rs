//! The tray icon and its menu. The icon is the crop-marks-around-a-print motif from the Mac
//! menu bar icon, drawn at run time in black or white to suit the taskbar.

use super::commands::Command;
use crate::settings::shortcuts::Shortcut;
use std::collections::HashMap;
use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayAction {
    Run(Command),
    Delayed(Command, u32),
    CloseAllPins,
    Settings,
    About,
    Quit,
}

const DELAYED: [(&str, Command, u32); 4] = [
    ("Area in 3 Seconds", Command::Area, 3),
    ("Area in 10 Seconds", Command::Area, 10),
    ("Full Screen in 3 Seconds", Command::FullScreen, 3),
    ("Full Screen in 10 Seconds", Command::FullScreen, 10),
];

pub struct Tray {
    icon: TrayIcon,
    actions: HashMap<MenuId, TrayAction>,
}

impl Tray {
    /// `shortcut` gives each command's shortcut, or `None` when it has none or it isn't
    /// registered (then the menu shows no shortcut for it).
    pub fn new(shortcut: &dyn Fn(Command) -> Option<Shortcut>, light_taskbar: bool) -> Result<Tray, String> {
        let (menu, actions) = build_menu(shortcut);
        let icon = TrayIconBuilder::new()
            .with_tooltip("Cropmark")
            .with_icon(icon_for(light_taskbar))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| format!("couldn't add the tray icon: {e}"))?;
        Ok(Tray { icon, actions })
    }

    pub fn rebuild_menu(&mut self, shortcut: &dyn Fn(Command) -> Option<Shortcut>) {
        let (menu, actions) = build_menu(shortcut);
        self.icon.set_menu(Some(Box::new(menu)));
        self.actions = actions;
    }

    pub fn set_light_taskbar(&mut self, light: bool) {
        let _ = self.icon.set_icon(Some(icon_for(light)));
    }

    pub fn action(&self, id: &MenuId) -> Option<TrayAction> {
        self.actions.get(id).copied()
    }
}

fn icon_for(light_taskbar: bool) -> Icon {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    let size = (unsafe { GetSystemMetrics(SM_CXSMICON) }).max(16) as u32;
    Icon::from_rgba(tray_icon_rgba(size, light_taskbar), size, size).expect("valid icon pixels")
}

fn build_menu(shortcut: &dyn Fn(Command) -> Option<Shortcut>) -> (Menu, HashMap<MenuId, TrayAction>) {
    let menu = Menu::new();
    let mut actions = HashMap::new();
    let mut item = |text: String, action: TrayAction| {
        let item = MenuItem::new(text, true, None);
        actions.insert(item.id().clone(), action);
        item
    };
    for c in Command::ALL {
        let text = match shortcut(c) {
            Some(s) => format!("{}\t{}", c.title(), s.display()),
            None => c.title().to_string(),
        };
        let _ = menu.append(&item(text, TrayAction::Run(c)));
    }
    let delayed = Submenu::new("Delayed Capture", true);
    for (label, c, seconds) in DELAYED {
        let _ = delayed.append(&item(label.into(), TrayAction::Delayed(c, seconds)));
    }
    let _ = menu.append(&delayed);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&item("Close All Pins".into(), TrayAction::CloseAllPins));
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&item("Settings…".into(), TrayAction::Settings));
    let _ = menu.append(&item("About Cropmark".into(), TrayAction::About));
    let _ = menu.append(&item("Quit Cropmark".into(), TrayAction::Quit));
    (menu, actions)
}

/// The tray icon's RGBA pixels at `size` × `size`.
pub fn tray_icon_rgba(size: u32, light_taskbar: bool) -> Vec<u8> {
    use tiny_skia::{FillRule, LineCap, Paint, Pixmap, Stroke, Transform};
    let mut pm = Pixmap::new(size, size).expect("icon size");
    let s = size as f32 / 18.0; // the Mac icon's 18-point design
    let mut paint = Paint::default();
    let v = if light_taskbar { 0 } else { 255 };
    paint.set_color_rgba8(v, v, v, 255);
    paint.anti_alias = true;
    let print = tiny_skia::Rect::from_xywh(5.5 * s, 5.5 * s, 7.0 * s, 7.0 * s).expect("print rect");
    let mut pb = tiny_skia::PathBuilder::new();
    pb.push_rect(print);
    if let Some(path) = pb.finish() {
        pm.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }
    if let Some(marks) = crate::ui::brand::crop_marks_path(print, 3.5 * s, 1.5 * s) {
        let stroke = Stroke { width: (1.4 * s).max(1.0), line_cap: LineCap::Round, ..Stroke::default() };
        pm.stroke_path(&marks, &paint, &stroke, Transform::identity(), None);
    }
    // Back to straight (non-premultiplied) RGBA for the icon.
    let mut rgba = pm.data().to_vec();
    for p in rgba.chunks_exact_mut(4) {
        if p[3] > 0 {
            p[0] = v;
            p[1] = v;
            p[2] = v;
        }
    }
    rgba
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_is_drawn_in_taskbar_color() {
        let light = tray_icon_rgba(32, true);
        assert_eq!(light.len(), 32 * 32 * 4);
        assert!(light.chunks(4).any(|c| c == [0, 0, 0, 255]));
        assert!(!light.chunks(4).any(|c| c[0] > 200 && c[3] > 200));
        let dark = tray_icon_rgba(32, false);
        assert!(dark.chunks(4).any(|c| c == [255, 255, 255, 255]));
    }
}
