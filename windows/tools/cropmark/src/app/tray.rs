//! Cropmark's part of Drawer's tray menu: the capture commands (with their shortcuts), the
//! delayed captures and Close All Pins. Drawer owns the icon and the rest of the menu.

use super::commands::Command;
use crate::settings::shortcuts::Shortcut;
use std::collections::HashMap;
use tray_icon::menu::{MenuId, MenuItem, PredefinedMenuItem, Submenu};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayAction {
    Run(Command),
    Delayed(Command, u32),
    CloseAllPins,
}

const DELAYED: [(&str, Command, u32); 4] = [
    ("Area in 3 Seconds", Command::Area, 3),
    ("Area in 10 Seconds", Command::Area, 10),
    ("Full Screen in 3 Seconds", Command::FullScreen, 3),
    ("Full Screen in 10 Seconds", Command::FullScreen, 10),
];

/// Appends Cropmark's items to `menu`. `shortcut` gives each command's shortcut, or `None`
/// when it has none or it isn't registered (then the menu shows none). Returns what each
/// item does.
pub fn append_menu(menu: &Submenu, shortcut: &dyn Fn(Command) -> Option<Shortcut>) -> HashMap<MenuId, TrayAction> {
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
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_and_delay_has_an_item() {
        let menu = Submenu::new("Cropmark", true);
        let actions = append_menu(&menu, &|c| Some(c.default_shortcut()));
        for c in Command::ALL {
            assert!(actions.values().any(|a| *a == TrayAction::Run(c)), "{c:?}");
        }
        assert_eq!(actions.values().filter(|a| matches!(a, TrayAction::Delayed(..))).count(), 4);
        assert!(actions.values().any(|a| *a == TrayAction::CloseAllPins));
    }
}
