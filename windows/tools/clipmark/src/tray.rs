//! The tray icon and its menu. The icon (a clipboard) is drawn at run time in black or white
//! to suit the taskbar.

use std::collections::HashMap;
use tray_icon::menu::{CheckMenuItem, Menu, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayAction {
    Show,
    TogglePause,
    Clear,
    ToggleLogin,
    OpenSettingsFile,
    Quit,
}

/// What the menu shows.
pub struct MenuState {
    /// "Ctrl+Alt+V", or `None` when the shortcut couldn't be registered.
    pub shortcut: Option<String>,
    pub paused: bool,
    pub launch_at_login: bool,
    pub clips: usize,
}

pub struct Tray {
    icon: TrayIcon,
    actions: HashMap<MenuId, TrayAction>,
}

impl Tray {
    pub fn new(state: &MenuState, light_taskbar: bool) -> Result<Tray, String> {
        let (menu, actions) = build_menu(state);
        let icon = TrayIconBuilder::new()
            .with_tooltip(tooltip(state))
            .with_icon(icon_for(light_taskbar, state.paused))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| format!("couldn't add the tray icon: {e}"))?;
        Ok(Tray { icon, actions })
    }

    pub fn update(&mut self, state: &MenuState, light_taskbar: bool) {
        let (menu, actions) = build_menu(state);
        self.icon.set_menu(Some(Box::new(menu)));
        self.actions = actions;
        let _ = self.icon.set_tooltip(Some(tooltip(state)));
        let _ = self.icon.set_icon(Some(icon_for(light_taskbar, state.paused)));
    }

    pub fn action(&self, id: &MenuId) -> Option<TrayAction> {
        self.actions.get(id).copied()
    }
}

fn tooltip(state: &MenuState) -> String {
    let what = if state.paused { "paused".to_string() } else { format!("{} clips", state.clips) };
    match &state.shortcut {
        Some(s) => format!("Clipmark ({what}): {s}"),
        None => format!("Clipmark ({what}): shortcut unavailable"),
    }
}

fn icon_for(light_taskbar: bool, paused: bool) -> Icon {
    use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
    let size = (unsafe { GetSystemMetrics(SM_CXSMICON) }).max(16) as u32;
    Icon::from_rgba(tray_icon_rgba(size, light_taskbar, paused), size, size).expect("valid icon pixels")
}

fn build_menu(state: &MenuState) -> (Menu, HashMap<MenuId, TrayAction>) {
    let menu = Menu::new();
    let mut actions = HashMap::new();
    let show_text = match &state.shortcut {
        Some(s) => format!("Show Clipboard History\t{s}"),
        None => "Show Clipboard History".to_string(),
    };
    let show = MenuItem::new(show_text, true, None);
    actions.insert(show.id().clone(), TrayAction::Show);
    let pause = CheckMenuItem::new("Pause Clipmark", true, state.paused, None);
    actions.insert(pause.id().clone(), TrayAction::TogglePause);
    let clear = MenuItem::new("Clear History (Keeps Pins)", state.clips > 0, None);
    actions.insert(clear.id().clone(), TrayAction::Clear);
    let login = CheckMenuItem::new("Start at Sign-in", true, state.launch_at_login, None);
    actions.insert(login.id().clone(), TrayAction::ToggleLogin);
    let settings = MenuItem::new("Open Settings File", true, None);
    actions.insert(settings.id().clone(), TrayAction::OpenSettingsFile);
    let quit = MenuItem::new("Quit Clipmark", true, None);
    actions.insert(quit.id().clone(), TrayAction::Quit);
    let _ = menu.append(&show);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&pause);
    let _ = menu.append(&clear);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&login);
    let _ = menu.append(&settings);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit);
    (menu, actions)
}

/// The tray icon's RGBA pixels at `size` × `size`: a clipboard, hollow while paused.
pub fn tray_icon_rgba(size: u32, light_taskbar: bool, paused: bool) -> Vec<u8> {
    use tiny_skia::{FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};
    let mut pm = Pixmap::new(size, size).expect("icon size");
    let s = size as f32 / 18.0; // an 18-unit design, like Cropmark's
    let v = if light_taskbar { 0 } else { 255 };
    let mut paint = Paint::default();
    paint.set_color_rgba8(v, v, v, 255);
    paint.anti_alias = true;
    let stroke = Stroke { width: (1.4 * s).max(1.0), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
    // The board.
    let board = PathBuilder::from_rect(Rect::from_xywh(3.5 * s, 3.5 * s, 11.0 * s, 13.0 * s).expect("board"));
    pm.stroke_path(&board, &paint, &stroke, Transform::identity(), None);
    // The clip on top, filled.
    let clip = PathBuilder::from_rect(Rect::from_xywh(6.0 * s, 1.8 * s, 6.0 * s, 3.4 * s).expect("clip"));
    pm.fill_path(&clip, &paint, FillRule::Winding, Transform::identity(), None);
    // Lines of text, unless paused.
    if !paused {
        let mut pb = PathBuilder::new();
        for (y, w) in [(8.5, 6.0), (11.0, 6.0), (13.5, 4.0)] {
            pb.move_to(6.0 * s, y * s);
            pb.line_to((6.0 + w) * s, y * s);
        }
        if let Some(lines) = pb.finish() {
            pm.stroke_path(&lines, &paint, &stroke, Transform::identity(), None);
        }
    }
    // Back to straight (non-premultiplied) RGBA for the icon.
    let mut rgba = pm.data().to_vec();
    for p in rgba.as_chunks_mut::<4>().0 {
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
    fn icon_is_drawn_in_the_taskbar_color() {
        let light = tray_icon_rgba(32, true, false);
        assert_eq!(light.len(), 32 * 32 * 4);
        assert!(light.chunks(4).any(|c| c == [0, 0, 0, 255]));
        assert!(!light.chunks(4).any(|c| c[0] > 200 && c[3] > 200));
        let dark = tray_icon_rgba(32, false, false);
        assert!(dark.chunks(4).any(|c| c == [255, 255, 255, 255]));
    }

    #[test]
    fn paused_icon_has_fewer_pixels() {
        let ink = |rgba: &[u8]| rgba.chunks(4).filter(|c| c[3] > 0).count();
        assert!(ink(&tray_icon_rgba(32, true, true)) < ink(&tray_icon_rgba(32, true, false)));
    }

    #[test]
    fn tooltip_says_what_is_going_on() {
        let state = MenuState { shortcut: Some("Ctrl+Alt+V".into()), paused: false, launch_at_login: false, clips: 12 };
        assert_eq!(tooltip(&state), "Clipmark (12 clips): Ctrl+Alt+V");
        let paused = MenuState { shortcut: None, paused: true, ..state };
        assert_eq!(tooltip(&paused), "Clipmark (paused): shortcut unavailable");
    }
}
