//! Runs `shared/sync-cases.json`, which the Mac app runs too, and random changes on three devices.

use super::doc::{CloudFile, Device, Doc};
use super::engine::{Local, State};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use typemark::library::{Library, Snippet};

/// A made-up device: what's on it, what it remembers, and its clock.
struct Machine {
    state: State,
    local: Local,
    clock: i64,
    /// Settings it uses another value for than the synced one.
    uses: BTreeMap<String, Value>,
    ids: u32,
    copy: Option<Local>,
}

impl Machine {
    /// Saving and loading what it remembers, as between two starts of Drawer.
    fn restart(&mut self) {
        self.state = serde_json::from_str(&serde_json::to_string(&self.state).unwrap()).unwrap();
    }

    fn time(&self, now: i64) -> u64 {
        (now + self.clock) as u64
    }

    fn record(&mut self, now: i64) {
        let (at, id) = (self.time(now), self.state.device.id.clone());
        let ids = &mut self.ids;
        self.state.record(&self.local, at, &mut || {
            *ids += 1;
            format!("{id}-{ids}")
        });
        self.restart();
    }

    /// True: something changed here. `stop`: where Drawer is stopped halfway.
    fn sync(&mut self, now: i64, cloud: &mut BTreeMap<String, Vec<u8>>, stop: Option<&str>) -> bool {
        let id = self.state.device.id.clone();
        let others: Vec<Doc> = cloud.iter().filter(|(of, _)| **of != id).map(|(_, f)| CloudFile::decode(f).unwrap().doc).collect();
        let at = self.time(now);
        let ids = &mut self.ids;
        let plan = self.state.sync(&self.local, &others, at, &mut || {
            *ids += 1;
            format!("{id}-{ids}")
        });
        assert_eq!(plan.snippets_changed > 0 || !plan.settings.is_empty(), !plan.from.is_empty() || plan.snippets_changed > 0, "{plan:?}");
        self.restart();
        if stop == Some("before saving the snippets") {
            return true;
        }
        let changed = !plan.is_empty();
        if let Some(library) = plan.library {
            self.local.library = library;
        }
        for (name, value) in plan.settings {
            let value = self.uses.get(&name).cloned().unwrap_or(value);
            self.local.settings.insert(name, value);
        }
        if stop == Some("after saving the snippets") {
            return true;
        }
        assert_eq!(stop, None);
        self.state.done(&self.local);
        if self.state.dirty {
            cloud.insert(self.state.device.id.clone(), CloudFile::new(self.state.device.clone(), at, self.state.doc.clone()).encoded());
            self.state.dirty = false;
        }
        self.restart();
        changed
    }

    fn snippet(&mut self, abbreviation: &str) -> &mut Snippet {
        let id = self.local.library.all().find(|(_, s)| s.abbreviation == abbreviation).unwrap_or_else(|| panic!("no {abbreviation}")).1.id;
        self.local.library.snippet_mut(id).unwrap()
    }

    fn group(&self, name: &str) -> Option<u64> {
        self.local.library.groups.iter().find(|g| g.name == name).map(|g| g.id)
    }

    /// Every device syncs until nothing changes. That has to take two rounds at most, and then
    /// nobody has anything to send.
    fn settle(machines: &mut BTreeMap<String, Machine>, now: i64, cloud: &mut BTreeMap<String, Vec<u8>>) {
        for _ in 0..2 {
            machines.values_mut().for_each(|m| _ = m.sync(now, cloud, None));
        }
        let before = cloud.clone();
        for (name, m) in machines.iter_mut() {
            assert!(!m.sync(now, cloud, None), "{name} still changes");
        }
        assert_eq!(before, *cloud, "files still change");
    }
}

fn library(from: &Value) -> Library {
    if from == "examples" {
        return Library::starter();
    }
    let mut library = Library::default();
    for g in from.as_array().into_iter().flatten() {
        let id = library.add_group(g["group"].as_str().unwrap());
        for s in g["snippets"].as_array().unwrap() {
            let snippet = library.add_snippet(id);
            let made = library.snippet_mut(snippet).unwrap();
            let mut fields = s.get(2).cloned().unwrap_or(json!({}));
            (fields["id"], fields["abbreviation"], fields["text"]) = (snippet.into(), s[0].clone(), s[1].clone());
            *made = serde_json::from_value(fields).unwrap();
        }
        let group = library.group_mut(id).unwrap();
        group.enabled = g["enabled"].as_bool().unwrap_or(true);
        group.only_in = strings(&g["onlyIn"]);
    }
    library
}

fn strings(from: &Value) -> Vec<String> {
    from.as_array().into_iter().flatten().map(|v| v.as_str().unwrap().to_string()).collect()
}

/// Without ids, which are each device's own.
fn plain(library: &Library) -> Vec<Value> {
    let mut groups = serde_json::to_value(library).unwrap()["groups"].as_array().unwrap().clone();
    for g in &mut groups {
        g["id"] = 0.into();
        g["snippets"].as_array_mut().unwrap().iter_mut().for_each(|s| s["id"] = 0.into());
    }
    groups
}

fn settings(from: &Value) -> BTreeMap<String, Value> {
    from.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), v.clone())).collect()
}

fn run(case: &Value) {
    let mut machines: BTreeMap<String, Machine> = BTreeMap::new();
    for (name, d) in case["devices"].as_object().unwrap() {
        // A Mac's apps are named as it names them; everything else is the same here.
        let device = Device { id: name.clone(), name: name.clone(), platform: d["platform"].as_str().unwrap().into() };
        let local = Local { library: library(&d["library"]), settings: settings(&d["settings"]) };
        machines.insert(name.clone(), Machine { state: State::new(device), local, clock: d["clock"].as_i64().unwrap_or(0), uses: settings(&d["uses"]), ids: 0, copy: None });
    }
    let mut cloud = BTreeMap::new();
    let mut now = 1_000_000_000_i64;
    for (i, step) in case["steps"].as_array().unwrap().iter().enumerate() {
        now += 1000;
        let at = format!("step {}: {step}", i + 1);
        let s = |name: &str| step[name].as_str().unwrap_or_else(|| panic!("{at}: no {name}"));
        match s("do") {
            "settle" => {
                Machine::settle(&mut machines, now, &mut cloud);
                continue;
            }
            "removeFile" => {
                cloud.remove(s("of")).unwrap();
                continue;
            }
            "putFile" => {
                cloud.insert(s("of").into(), step["file"].to_string().into_bytes());
                continue;
            }
            "expectFile" => {
                let file: Value = serde_json::from_slice(&cloud[s("of")]).unwrap();
                assert_eq!(file[s("kind")][s("id")]["value"], step["value"], "{at}");
                continue;
            }
            "expectNowhere" => {
                assert!(cloud.values().all(|f| !String::from_utf8_lossy(f).contains(s("text"))), "{at}");
                continue;
            }
            _ => {}
        }
        let m = machines.get_mut(s("on")).unwrap();
        match s("do") {
            "sync" => _ = m.sync(now, &mut cloud, step["stop"].as_str()),
            "record" => {
                let before = m.state.doc.clone();
                m.record(now);
                assert!(step["expectNothing"].is_null() || m.state.doc == before, "{at}");
            }
            "set" => m.snippet(s("snippet")).text = s("text").into(),
            "add" => {
                let group = m.group(s("group")).unwrap_or_else(|| m.local.library.add_group(s("group")));
                let id = m.local.library.add_snippet(group);
                let made = m.local.library.snippet_mut(id).unwrap();
                (made.abbreviation, made.text) = (s("snippet").into(), s("text").into());
            }
            "delete" => {
                let id = m.snippet(s("snippet")).id;
                m.local.library.delete_snippet(id);
            }
            "move" => {
                let (id, group) = (m.snippet(s("snippet")).id, m.group(s("group")).unwrap());
                m.local.library.move_snippet(id, group);
            }
            "reverse" => {
                m.local.library.groups.reverse();
                m.local.library.groups.iter_mut().for_each(|g| g.snippets.reverse());
            }
            "deleteGroup" => {
                let id = m.group(s("group")).unwrap();
                m.local.library.delete_group(id);
            }
            "setGroup" => {
                let id = m.group(s("group")).unwrap();
                let group = m.local.library.group_mut(id).unwrap();
                group.name = step["name"].as_str().unwrap_or(&group.name).to_string();
                group.enabled = step["enabled"].as_bool().unwrap_or(group.enabled);
                if step["onlyIn"].is_array() {
                    group.only_in = strings(&step["onlyIn"]);
                }
            }
            "setting" => _ = m.local.settings.insert(s("name").into(), step["value"].clone()),
            "switch" if s("part") == "snippets" => m.state.sync_snippets(step["to"].as_bool().unwrap()),
            "switch" => m.state.sync_settings(step["to"].as_bool().unwrap()),
            "lose" => {
                m.local = Local { library: Library::starter(), settings: settings(&step["settings"]) };
                m.state.forget_snippets();
                m.state.forget_settings();
            }
            "keepCopy" => m.copy = Some(m.local.clone()),
            "restoreCopy" => m.local = m.copy.clone().unwrap(),
            "expect" => {
                if step["library"].is_array() {
                    assert_eq!(plain(&m.local.library), plain(&library(&step["library"])), "{at}");
                }
                if step["settings"].is_object() {
                    assert_eq!(m.local.settings, settings(&step["settings"]), "{at}");
                }
            }
            "expectJoining" => {
                let others: Vec<Doc> = cloud.values().map(|f| CloudFile::decode(f).unwrap().doc).collect();
                let before = m.state.clone();
                let joining = m.state.preview(&m.local, &others);
                let count = |name: &str| step[name].as_u64().unwrap() as usize;
                assert_eq!((joining.synced, joining.here, joining.after, joining.replaced), (count("synced"), count("here"), count("after"), strings(&step["replaced"])), "{at}");
                assert_eq!(m.state, before, "a preview changes nothing");
            }
            other => panic!("{other}?"),
        }
    }
}

#[test]
fn the_shared_cases() {
    let file: Value = serde_json::from_str(include_str!("../../../../shared/sync-cases.json")).unwrap();
    let cases = file["cases"].as_array().unwrap();
    let mut failed = Vec::new();
    for case in cases {
        if std::panic::catch_unwind(|| run(case)).is_err() {
            failed.push(case["name"].as_str().unwrap());
        }
    }
    assert!(failed.is_empty(), "{} of {} failed: {failed:#?}", failed.len(), cases.len());
}

/// Random changes on three devices, noted and synced at random, some syncs cut short: everyone
/// ends up with the same, and a snippet nobody deleted is never lost.
#[test]
fn random_changes_end_up_the_same_everywhere() {
    for seed in 1..=400_u64 {
        let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut random = move |below: usize| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 16) as usize % below
        };
        let mut machines: BTreeMap<String, Machine> = BTreeMap::new();
        for (name, clock) in [("a", 0), ("b", -50_000), ("c", 70_000)] {
            let device = Device { id: name.into(), name: name.into(), platform: "windows".into() };
            machines.insert(name.into(), Machine { state: State::new(device), local: Local::default(), clock, uses: BTreeMap::new(), ids: 0, copy: None });
        }
        let mut cloud = BTreeMap::new();
        let (mut now, mut made) = (1_000_000_000, 0);
        let mut deleted = std::collections::HashSet::new();
        Machine::settle(&mut machines, now, &mut cloud);
        for _ in 0..60 {
            now += random(5000) as i64;
            let m = machines.values_mut().nth(random(3)).unwrap();
            let ids: Vec<(u64, String)> = m.local.library.all().map(|(_, s)| (s.id, s.abbreviation.clone())).collect();
            let groups: Vec<u64> = m.local.library.groups.iter().map(|g| g.id).collect();
            let picked = (!ids.is_empty()).then(|| ids[random(ids.len())].clone());
            let group = (!groups.is_empty()).then(|| groups[random(groups.len())]);
            match (random(12), picked, group) {
                (0..=2, _, group) => {
                    let group = group.unwrap_or_else(|| m.local.library.add_group("First"));
                    let id = m.local.library.add_snippet(group);
                    made += 1;
                    let snippet = m.local.library.snippet_mut(id).unwrap();
                    (snippet.abbreviation, snippet.text) = (format!(";{made}"), format!("made {made}"));
                }
                (3, ..) => _ = m.local.library.add_group(&format!("Group {now}")),
                (4, Some((id, _)), _) => m.local.library.snippet_mut(id).unwrap().text = format!("text {now}"),
                (5, Some((id, abbreviation)), _) => {
                    deleted.insert(abbreviation);
                    m.local.library.delete_snippet(id);
                }
                (6, Some((id, _)), Some(group)) => m.local.library.move_snippet(id, group),
                (7, _, Some(group)) if random(3) == 0 => {
                    deleted.extend(m.local.library.group(group).unwrap().snippets.iter().map(|s| s.abbreviation.clone()));
                    m.local.library.delete_group(group);
                }
                (8, ..) => m.local.library.groups.reverse(),
                (9, ..) => m.record(now),
                (10, ..) => _ = m.sync(now, &mut cloud, Some(["before saving the snippets", "after saving the snippets"][random(2)])),
                _ => _ = m.sync(now, &mut cloud, None),
            }
        }
        Machine::settle(&mut machines, now + 200_000, &mut cloud);
        let all: Vec<_> = machines.values().map(|m| plain(&m.local.library)).collect();
        assert!(all[0] == all[1] && all[1] == all[2], "seed {seed}: they differ");
        let left: Vec<String> = machines["a"].local.library.all().map(|(_, s)| s.abbreviation.clone()).collect();
        for n in 1..=made {
            let abbreviation = format!(";{n}");
            let count = left.iter().filter(|a| **a == abbreviation).count();
            assert!(count <= 1 && (count == 1 || deleted.contains(&abbreviation)), "seed {seed}: {abbreviation} is there {count} times");
        }
    }
}
