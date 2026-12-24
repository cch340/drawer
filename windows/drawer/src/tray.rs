//! Drawer's tray icon and menu: Open Drawer (the panel), a submenu for each tool that's on (Cropmark's captures,
//! Clipmark's history, Typemark's snippets, Screenmark's recording), then Settings, About and Quit, each with the icon
//! Settings' sidebar gives it. The menu is built again whenever a tool's items change.

use crate::host::Tools;
use crate::menu_icons::MenuIcons;
use crate::settings_window::Page;
use drawer_shell::widgets::glyph;
use std::collections::HashMap;
use tray_icon::menu::{ContextMenu, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

/// Drawer's own menu items (the tools handle theirs).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayAction {
    /// A new version is there: open Settings › About, which installs it.
    Update,
    /// Open the panel.
    Open,
    Settings,
    CheckForUpdates,
    About,
    Quit,
}

pub struct Tray {
    icon: TrayIcon,
    actions: HashMap<MenuId, TrayAction>,
    /// The menu's icons, kept while it's shown.
    _icons: MenuIcons,
}

impl Tray {
    pub fn new(tools: &mut Tools, light_taskbar: bool) -> Result<Tray, String> {
        let (menu, actions, icons) = build_menu(tools);
        let icon = TrayIconBuilder::new()
            .with_tooltip("Drawer")
            .with_icon(icon_for(light_taskbar))
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(true)
            .build()
            .map_err(|e| format!("couldn't add the tray icon: {e}"))?;
        Ok(Tray { icon, actions, _icons: icons })
    }

    pub fn rebuild_menu(&mut self, tools: &mut Tools) {
        let (menu, actions, icons) = build_menu(tools);
        self.icon.set_menu(Some(Box::new(menu)));
        self.actions = actions;
        // The old menu is gone, so its icons can go too.
        self._icons = icons;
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

/// One line of the menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Entry {
    /// A tool's submenu.
    Tool(Page),
    Separator,
    Action(TrayAction),
}

impl Entry {
    fn title(self) -> &'static str {
        match self {
            Entry::Tool(page) => page.title(),
            Entry::Separator => "",
            // build_menu puts the version in.
            Entry::Action(TrayAction::Update) => "Update…",
            Entry::Action(TrayAction::Open) => "Open Drawer",
            Entry::Action(TrayAction::Settings) => "Settings…",
            Entry::Action(TrayAction::CheckForUpdates) => "Check for Updates…",
            Entry::Action(TrayAction::About) => "About Drawer",
            Entry::Action(TrayAction::Quit) => "Quit Drawer",
        }
    }

    fn glyph(self) -> Option<char> {
        match self {
            Entry::Tool(page) => Some(page.glyph()),
            Entry::Separator => None,
            Entry::Action(TrayAction::Update) => Some(glyph::DOWNLOAD),
            Entry::Action(TrayAction::Open) => Some(glyph::SEARCH),
            Entry::Action(TrayAction::Settings) => Some(Page::General.glyph()),
            Entry::Action(TrayAction::CheckForUpdates) => Some(glyph::SYNC),
            Entry::Action(TrayAction::About) => Some(Page::About.glyph()),
            Entry::Action(TrayAction::Quit) => Some(glyph::POWER),
        }
    }
}

/// The menu's lines, given which tools are on (Cropmark, Clipmark, Typemark, Screenmark): Open
/// Drawer, a submenu for each tool that's on, a line under them when there are any, then Drawer's own items. `updates`:
/// this copy updates itself; `waiting`: there's a new version, which goes on top.
fn entries(on: [bool; 4], updates: bool, waiting: bool) -> Vec<Entry> {
    let mut list = Vec::new();
    if updates && waiting {
        list.extend([Entry::Action(TrayAction::Update), Entry::Separator]);
    }
    list.extend([Entry::Action(TrayAction::Open), Entry::Separator]);
    let tools: Vec<Entry> = [Page::Cropmark, Page::Clipmark, Page::Typemark, Page::Screenmark].into_iter().zip(on).filter(|(_, on)| *on).map(|(page, _)| Entry::Tool(page)).collect();
    if !tools.is_empty() {
        list.extend(tools);
        list.push(Entry::Separator);
    }
    list.push(Entry::Action(TrayAction::Settings));
    if updates {
        list.push(Entry::Action(TrayAction::CheckForUpdates));
    }
    list.extend([TrayAction::About, TrayAction::Quit].map(Entry::Action));
    list
}

fn build_menu(tools: &mut Tools) -> (Menu, HashMap<MenuId, TrayAction>, MenuIcons) {
    let menu = Menu::new();
    let mut actions = HashMap::new();
    let lines = entries([tools.cropmark.enabled(), tools.clipmark.enabled(), tools.typemark.enabled(), tools.screenmark.enabled()], tools.updates.on, tools.updates.available.is_some());
    // A tool that's off is given an empty submenu, so it forgets its old items.
    let mut submenus = Vec::new();
    for page in [Page::Cropmark, Page::Clipmark, Page::Typemark, Page::Screenmark] {
        let submenu = Submenu::new(page.title(), true);
        match page {
            Page::Cropmark => tools.cropmark.append_menu(&submenu),
            Page::Clipmark => tools.clipmark.append_menu(&submenu),
            Page::Typemark => tools.typemark.append_menu(&submenu),
            _ => tools.screenmark.append_menu(&submenu),
        }
        submenus.push((page, submenu));
    }
    for line in &lines {
        match *line {
            Entry::Tool(page) => {
                if let Some((_, submenu)) = submenus.iter().find(|(p, _)| *p == page) {
                    let _ = menu.append(submenu);
                }
            }
            Entry::Separator => {
                let _ = menu.append(&PredefinedMenuItem::separator());
            }
            Entry::Action(action) => {
                let title = match (&tools.updates.available, action) {
                    (Some(offer), TrayAction::Update) => format!("Update to {}…", offer.update.version),
                    (_, TrayAction::Open) => match tools.settings.open_shortcut.filter(|_| !tools.open_key.is_taken()) {
                        Some(keys) => format!("{}\t{}", line.title(), keys.display()),
                        None => line.title().to_string(),
                    },
                    _ => line.title().to_string(),
                };
                let item = MenuItem::new(title, true, None);
                actions.insert(item.id().clone(), action);
                let _ = menu.append(&item);
            }
        }
    }
    let mut icons = MenuIcons::default();
    let hmenu = menu.hpopupmenu();
    for (position, line) in lines.iter().enumerate() {
        if let Some(g) = line.glyph() {
            icons.set(hmenu, position as u32, g);
        }
    }
    (menu, actions, icons)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_submenu_for_each_tool_that_is_on_then_drawers_items() {
        use Entry::*;
        let drawer = [Action(TrayAction::Settings), Action(TrayAction::About), Action(TrayAction::Quit)];
        let open = [Action(TrayAction::Open), Separator];
        assert_eq!(entries([true; 4], false, false), [&open[..], &[Tool(Page::Cropmark), Tool(Page::Clipmark), Tool(Page::Typemark), Tool(Page::Screenmark), Separator], &drawer].concat());
        assert_eq!(entries([false, true, false, false], false, false), [&open[..], &[Tool(Page::Clipmark), Separator], &drawer].concat());
        assert_eq!(entries([false; 4], false, true), [&open[..], &drawer].concat(), "one line above Settings… with every tool off");
        assert_eq!(
            entries([true; 4], true, true).iter().map(|e| e.title()).collect::<Vec<_>>(),
            ["Update…", "", "Open Drawer", "", "Cropmark", "Clipmark", "Typemark", "Screenmark", "", "Settings…", "Check for Updates…", "About Drawer", "Quit Drawer"]
        );
        assert!(entries([true; 4], true, true).iter().all(|e| (*e == Separator) == e.glyph().is_none()), "everything but the line has an icon");
    }
}
