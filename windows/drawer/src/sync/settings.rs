//! The settings that sync, by their names in the files. Those every device shares have the names
//! of a `.drawer` file's (`transfer::FileSettings`); Windows' own start with `windows.`. What stays
//! on its device isn't here: see `docs/modules/sync.md`.

use crate::host::Tools;
use crate::transfer;
use clipmark::actions::Action;
use cropmark::app::commands::Command;
use drawer_win::shortcut::Shortcut;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// All shortcuts, as one setting: they come from one device together, so no two clash.
const SHORTCUTS: &str = "windows.shortcuts";

fn value(of: impl serde::Serialize) -> Value {
    serde_json::to_value(of).unwrap_or_default()
}

/// Every shortcut by name. A removed one is `null`: one that's missing is from a version that
/// didn't have it, and is left alone.
fn shortcuts(tools: &Tools) -> Value {
    let (clip, typ, rec) = (tools.clipmark.settings(), tools.typemark.settings(), tools.screenmark.settings());
    let commands: Map<String, Value> = Command::ALL.into_iter().filter_map(|c| Some((value(c).as_str()?.into(), value(tools.cropmark.settings().shortcut(c))))).collect();
    let actions: Map<String, Value> = Action::ALL.into_iter().filter_map(|a| Some((value(a).as_str()?.into(), value(clip.action_shortcuts.get(&a))))).collect();
    json!({
        "openDrawer": tools.settings.open_shortcut, "history": clip.shortcut, "textActions": clip.actions_shortcut,
        "pauseTypemark": typ.pause_shortcut, "searchSnippets": typ.search_shortcut,
        "recordArea": rec.area_shortcut, "recordScreen": rec.screen_shortcut, "pauseRecording": rec.pause_shortcut,
        "cropmark": commands, "actions": actions,
    })
}

fn apply_shortcuts(all: &Value, tools: &mut Tools) {
    // `Some(None)`: removed. `None`: not in there, or not readable.
    let read = |v: Option<&Value>| v.and_then(|v| serde_json::from_value::<Option<Shortcut>>(v.clone()).ok());
    let one = |name: &str, slot: &mut Option<Shortcut>| {
        if let Some(s) = read(all.get(name)) {
            *slot = s;
        }
    };
    one("openDrawer", &mut tools.settings.open_shortcut);
    let clip = tools.clipmark.settings_mut();
    one("history", &mut clip.shortcut);
    one("textActions", &mut clip.actions_shortcut);
    for a in Action::ALL {
        match read(all["actions"].get(value(a).as_str().unwrap_or_default())) {
            Some(Some(s)) => _ = clip.action_shortcuts.insert(a, s),
            Some(None) => _ = clip.action_shortcuts.remove(&a),
            None => {}
        }
    }
    let typ = tools.typemark.settings_mut();
    one("pauseTypemark", &mut typ.pause_shortcut);
    one("searchSnippets", &mut typ.search_shortcut);
    let rec = tools.screenmark.settings_mut();
    one("recordArea", &mut rec.area_shortcut);
    one("recordScreen", &mut rec.screen_shortcut);
    one("pauseRecording", &mut rec.pause_shortcut);
    for c in Command::ALL {
        if let Some(s) = read(all["cropmark"].get(value(c).as_str().unwrap_or_default())) {
            tools.cropmark.settings_mut().set_shortcut(c, s);
        }
    }
    tools.shortcuts_changed();
}

/// The settings here that sync.
pub fn gather(tools: &Tools) -> BTreeMap<String, Value> {
    let mut all: BTreeMap<String, Value> = match value(transfer::settings(tools)) {
        Value::Object(all) => all.into_iter().filter(|(k, _)| !["tools", "mac", "windows"].contains(&k.as_str())).collect(),
        _ => BTreeMap::new(),
    };
    let (clip, typ, rec) = (tools.clipmark.settings(), tools.typemark.settings(), tools.screenmark.settings());
    all.insert(SHORTCUTS.into(), shortcuts(tools));
    all.insert("windows.textActions".into(), clip.text_actions.into());
    all.insert("windows.ignoredApps".into(), clip.ignored_apps.clone().into());
    all.insert("windows.excludedApps".into(), typ.excluded_apps.clone().into());
    all.insert("windows.suggest".into(), typ.suggest.into());
    let recording = json!({ "fps": rec.fps, "computerSound": rec.computer_sound, "cursor": rec.cursor, "clicks": rec.clicks, "polish": rec.polish, "countdown": rec.countdown });
    all.insert("windows.recording".into(), recording);
    all
}

/// Changes these settings here. One this version doesn't know, or can't use, is left alone.
pub fn apply(changed: &BTreeMap<String, Value>, tools: &mut Tools) {
    fn read<T: serde::de::DeserializeOwned>(v: &Value) -> Option<T> {
        serde_json::from_value(v.clone()).ok()
    }
    for (name, v) in changed {
        let clip = tools.clipmark.settings_mut();
        match name.as_str() {
            "windows.textActions" => clip.text_actions = read(v).unwrap_or(clip.text_actions),
            "windows.ignoredApps" => clip.ignored_apps = read(v).unwrap_or_else(|| clip.ignored_apps.clone()),
            "windows.excludedApps" => {
                let typ = tools.typemark.settings_mut();
                typ.excluded_apps = read(v).unwrap_or_else(|| typ.excluded_apps.clone());
            }
            "windows.suggest" => {
                let typ = tools.typemark.settings_mut();
                typ.suggest = read(v).unwrap_or(typ.suggest);
            }
            "windows.recording" => {
                let rec = tools.screenmark.settings_mut();
                rec.fps = read(&v["fps"]).unwrap_or(rec.fps);
                rec.countdown = read(&v["countdown"]).unwrap_or(rec.countdown);
                for (name, slot) in [("computerSound", &mut rec.computer_sound), ("cursor", &mut rec.cursor), ("clicks", &mut rec.clicks), ("polish", &mut rec.polish)] {
                    *slot = v[name].as_bool().unwrap_or(*slot);
                }
                *rec = rec.clone().tidied();
            }
            SHORTCUTS => apply_shortcuts(v, tools),
            // Never prunes what's here: the limit goes up instead, as when importing.
            "maxClips" => {
                if let Some(wanted) = read(v) {
                    let have = tools.clipmark.store().unpinned_count();
                    tools.clipmark.settings_mut().max_clips = transfer::clips_to_keep(wanted, have);
                }
            }
            name if name.contains('.') || name == "tools" || name == "windows" => {}
            // One at a time, so a value that can't be read doesn't stop the others.
            name => {
                if let Some(settings) = read(&json!({ name: v })) {
                    transfer::apply_settings(&settings, tools);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools(name: &str) -> Tools {
        let dir = std::env::temp_dir().join("drawer-tests").join(format!("sync-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::app::harness_tools(Default::default(), &dir)
    }

    #[test]
    fn they_go_across_and_what_belongs_to_the_pc_stays() {
        let (mut from, mut to) = (tools("from"), tools("to"));
        from.settings.theme = drawer_shell::theme::ThemeChoice::Dark;
        from.settings.accent = crate::settings::AccentChoice::Windows;
        from.settings.open_shortcut = None;
        from.settings.typemark = false;
        from.cropmark.settings_mut().play_sound = false;
        from.cropmark.settings_mut().set_shortcut(Command::Area, None);
        from.cropmark.settings_mut().save_folder = r"C:\Elsewhere".into();
        let clip = from.clipmark.settings_mut();
        (clip.ignored_apps, clip.text_actions, clip.win_v, clip.paused, clip.max_clips) = (vec!["Secret.exe".into()], false, true, true, 100);
        clip.action_shortcuts.insert(Action::Search, clipmark::settings::DEFAULT_ACTIONS_SHORTCUT);
        from.typemark.settings_mut().suggest = true;
        let rec = from.screenmark.settings_mut();
        (rec.fps, rec.microphone, rec.camera, rec.keys, rec.pause_shortcut) = (30, true, true, true, None);

        let all = gather(&from);
        let text = value(&all).to_string();
        for private in ["Elsewhere", "Folder", "microphone", "camera", "winV", "paused", "tools"] {
            assert!(!text.contains(private), "{private} stays here: {text}");
        }
        apply(&all, &mut to);
        let mut expected = all.clone();
        expected.insert("maxClips".into(), to.clipmark.settings().max_clips.into());
        assert_eq!(gather(&to), expected, "the same afterwards");
        assert!(to.clipmark.settings().max_clips >= to.clipmark.store().unpinned_count(), "no clip is deleted");
        assert!(to.settings.typemark && !to.clipmark.settings().win_v && !to.clipmark.settings().paused);
        let rec = to.screenmark.settings();
        assert!(!rec.microphone && !rec.camera && !rec.keys);
    }

    #[test]
    fn what_this_version_cant_use_is_left_alone() {
        let mut here = tools("odd");
        let before = gather(&here);
        let odd = json!({
            "appearance": "sepia", "playSound": "loud", "defaultTool": 7, "brandNew": 1, "maxClips": -5, "tools": { "cropmark": false },
            "mac.shortcuts": {}, "windows.somethingNew": true, "windows.textActions": "maybe", "windows.recording": { "fps": 999 },
            "windows.shortcuts": { "history": "?", "cropmark": { "newCommand": null } }, "windows": { "winV": true },
        });
        apply(&odd.as_object().unwrap().clone().into_iter().collect(), &mut here);
        assert_eq!(gather(&here), before);
    }
}
