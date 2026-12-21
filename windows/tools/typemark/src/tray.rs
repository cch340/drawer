//! Typemark's part of Drawer's tray menu: open the Snippets window, pause expansion.

use std::collections::HashMap;
use tray_icon::menu::{CheckMenuItem, MenuId, MenuItem, Submenu};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayAction {
    Snippets,
    TogglePause,
}

/// Appends Typemark's items to `menu`; returns what each does. `shortcut` is the pause
/// shortcut, when one is set and registered.
pub fn append_menu(menu: &Submenu, paused: bool, shortcut: Option<String>) -> HashMap<MenuId, TrayAction> {
    let mut actions = HashMap::new();
    let snippets = MenuItem::new("Edit Snippets…", true, None);
    actions.insert(snippets.id().clone(), TrayAction::Snippets);
    let pause_text = match shortcut {
        Some(s) => format!("Pause Snippets\t{s}"),
        None => "Pause Snippets".into(),
    };
    let pause = CheckMenuItem::new(pause_text, true, paused, None);
    actions.insert(pause.id().clone(), TrayAction::TogglePause);
    let _ = menu.append(&snippets);
    let _ = menu.append(&pause);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_items() {
        let actions = append_menu(&Submenu::new("Typemark", true), false, Some("Ctrl+Alt+P".into()));
        assert_eq!(actions.len(), 2);
        assert!(actions.values().any(|a| *a == TrayAction::Snippets) && actions.values().any(|a| *a == TrayAction::TogglePause));
    }
}
