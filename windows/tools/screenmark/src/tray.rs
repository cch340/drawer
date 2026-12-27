//! Screenmark's part of Drawer's tray menu: start a recording, or stop the one that's running.

use std::collections::HashMap;
use tray_icon::menu::{MenuId, MenuItem, Submenu};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrayAction {
    Area,
    Screen,
    TogglePause,
    Stop,
    Edit,
    Compress,
    OpenFolder,
}

/// The items, with their shortcuts. `recording`: `None`, or whether it's paused.
pub fn items(recording: Option<bool>, shortcut: impl Fn(TrayAction) -> Option<String>) -> Vec<(TrayAction, String)> {
    let named = |action: TrayAction, title: &str| match shortcut(action) {
        Some(keys) => (action, format!("{title}\t{keys}")),
        None => (action, title.to_string()),
    };
    let mut list = match recording {
        Some(paused) => vec![named(TrayAction::Stop, "Stop Recording"), named(TrayAction::TogglePause, if paused { "Resume Recording" } else { "Pause Recording" })],
        None => vec![named(TrayAction::Area, "Record Area or Window…"), named(TrayAction::Screen, "Record Full Screen…")],
    };
    list.push(named(TrayAction::Edit, "Edit a Recording…"));
    list.push(named(TrayAction::Compress, "Compress a Video…"));
    list.push(named(TrayAction::OpenFolder, "Open Recordings Folder"));
    list
}

pub fn append_menu(menu: &Submenu, list: Vec<(TrayAction, String)>) -> HashMap<MenuId, TrayAction> {
    let mut actions = HashMap::new();
    for (action, title) in list {
        let item = MenuItem::new(title, true, None);
        actions.insert(item.id().clone(), action);
        let _ = menu.append(&item);
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_follows_the_recording() {
        let keys = |a: TrayAction| (a == TrayAction::Area || a == TrayAction::Stop).then(|| "Ctrl+Shift+7".to_string());
        let titles = |recording| items(recording, keys).into_iter().map(|(_, t)| t).collect::<Vec<_>>();
        assert_eq!(titles(None), ["Record Area or Window…\tCtrl+Shift+7", "Record Full Screen…", "Edit a Recording…", "Compress a Video…", "Open Recordings Folder"]);
        assert_eq!(titles(Some(false)), ["Stop Recording\tCtrl+Shift+7", "Pause Recording", "Edit a Recording…", "Compress a Video…", "Open Recordings Folder"]);
        assert_eq!(titles(Some(true))[1], "Resume Recording");
        assert_eq!(append_menu(&Submenu::new("Screenmark", true), items(None, keys)).len(), 5);
    }
}
