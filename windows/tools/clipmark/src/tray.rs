//! Clipmark's part of Drawer's tray menu: show the history, pause it, clear it. Drawer owns
//! the icon and the rest of the menu.

use std::collections::HashMap;
use tray_icon::menu::{CheckMenuItem, MenuId, MenuItem, Submenu};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayAction {
    Show,
    TogglePause,
    Clear,
}

/// What the menu shows.
pub struct MenuState {
    /// "Ctrl+Alt+V", or `None` when there's no shortcut or it couldn't be registered.
    pub shortcut: Option<String>,
    pub paused: bool,
    pub clips: usize,
}

/// Appends Clipmark's items to `menu`; returns what each does.
pub fn append_menu(menu: &Submenu, state: &MenuState) -> HashMap<MenuId, TrayAction> {
    let mut actions = HashMap::new();
    let show_text = match &state.shortcut {
        Some(s) => format!("Show Clipboard History\t{s}"),
        None => "Show Clipboard History".to_string(),
    };
    let show = MenuItem::new(show_text, true, None);
    actions.insert(show.id().clone(), TrayAction::Show);
    let pause = CheckMenuItem::new("Pause Clipboard History", true, state.paused, None);
    actions.insert(pause.id().clone(), TrayAction::TogglePause);
    let clear = MenuItem::new(clear_title(state.clips), state.clips > 0, None);
    actions.insert(clear.id().clone(), TrayAction::Clear);
    let _ = menu.append(&show);
    let _ = menu.append(&pause);
    let _ = menu.append(&clear);
    actions
}

fn clear_title(clips: usize) -> String {
    match clips {
        0 => "Clear Clipboard History".into(),
        1 => "Clear Clipboard History (1 Clip, Keeps Pins)".into(),
        n => format!("Clear Clipboard History ({n} Clips, Keeps Pins)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_items() {
        let menu = Submenu::new("Clipmark", true);
        let state = MenuState { shortcut: Some("Ctrl+Alt+V".into()), paused: false, clips: 12 };
        let actions = append_menu(&menu, &state);
        assert_eq!(actions.len(), 3);
        for a in [TrayAction::Show, TrayAction::TogglePause, TrayAction::Clear] {
            assert!(actions.values().any(|x| *x == a), "{a:?}");
        }
    }

    #[test]
    fn clear_says_how_many() {
        assert_eq!(clear_title(0), "Clear Clipboard History");
        assert_eq!(clear_title(1), "Clear Clipboard History (1 Clip, Keeps Pins)");
        assert_eq!(clear_title(12), "Clear Clipboard History (12 Clips, Keeps Pins)");
    }
}
