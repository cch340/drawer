//! Drawer's tray icon and menu: each tool's items (Cropmark's captures, Clipmark's history,
//! Typemark's snippets), then Settings, About and Quit. The menu is built again whenever a
//! tool's items change.

use crate::host::Tools;
use std::collections::HashMap;
use tray_icon::menu::{Menu, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Drawer's own menu items (the tools handle theirs).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayAction {
    Settings,
    About,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    actions: HashMap<MenuId, TrayAction>,
}

impl Tray {
    pub fn new(tools: &mut Tools, light_taskbar: bool) -> Result<Tray, String> {
        let (menu, actions) = build_menu(tools);
        let icon = TrayIconBuilder::new()
            .with_tooltip("Drawer")
            .with_icon(icon_for(light_taskbar))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| format!("couldn't add the tray icon: {e}"))?;
        Ok(Tray { icon, actions })
    }

    pub fn rebuild_menu(&mut self, tools: &mut Tools) {
        let (menu, actions) = build_menu(tools);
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
    Icon::from_rgba(crate::icon::tray_rgba(size, light_taskbar), size, size).expect("valid icon pixels")
}

fn build_menu(tools: &mut Tools) -> (Menu, HashMap<MenuId, TrayAction>) {
    let menu = Menu::new();
    if tools.cropmark.enabled() {
        tools.cropmark.append_menu(&menu);
        let _ = menu.append(&PredefinedMenuItem::separator());
    } else {
        tools.cropmark.append_menu(&Menu::new()); // forgets its old items
    }
    if tools.clipmark.enabled() {
        tools.clipmark.append_menu(&menu);
        let _ = menu.append(&PredefinedMenuItem::separator());
    } else {
        tools.clipmark.append_menu(&Menu::new());
    }
    if tools.typemark.enabled() {
        tools.typemark.append_menu(&menu);
        let _ = menu.append(&PredefinedMenuItem::separator());
    } else {
        tools.typemark.append_menu(&Menu::new());
    }
    let mut actions = HashMap::new();
    for (text, action) in [("Settings…", TrayAction::Settings), ("About Drawer", TrayAction::About), ("Quit Drawer", TrayAction::Quit)] {
        let item = MenuItem::new(text, true, None);
        actions.insert(item.id().clone(), action);
        let _ = menu.append(&item);
    }
    (menu, actions)
}
