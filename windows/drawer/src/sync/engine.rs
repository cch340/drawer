//! What changed on this PC since the last sync, and what the other devices' changes make of it.
//!
//! Nothing that edits snippets or settings knows about sync. Instead `State` keeps what this PC
//! had after the last sync (`seen`), and whatever differs from that is a change made here.
//! `record` notes those, soon after they're made, so they carry the time of the change and not of
//! the next sync. `sync` takes the other devices' and says what has to change here; `done` is
//! called once that's been saved.
//!
//! **The order things are saved in matters**, because Drawer may be stopped at any moment: the
//! state after `sync`, then the snippets and settings, then the state after `done`. Stopped after
//! the first, the next sync finds the same work to do. Stopped after the second, it finds changes
//! that are already in `doc`, which don't count as changes.

use super::doc::{Device, Doc, Fields, Item, Stamp};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use typemark::import::{identity, windows_app_name};
use typemark::library::{Group, Library, Snippet};

/// This system's name in the files.
pub const PLATFORM: &str = "windows";
/// Between the places of two neighbours in a list.
const STEP: u64 = 1 << 10;
/// The group of a snippet whose own isn't known.
const LOST_GROUP: &str = "Snippets";

/// What's on this PC: the snippets, and the settings that sync by their names in the files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Local {
    pub library: Library,
    pub settings: BTreeMap<String, Value>,
}

/// A setting as it was here after the last sync, and the change it came from. The value can
/// differ from the synced one: another version may not have that choice.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct SeenSetting {
    value: Value,
    #[serde(flatten)]
    stamp: Stamp,
}

/// What this PC remembers between syncs, kept in `%APPDATA%\Drawer\Sync\state.json`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct State {
    pub device: Device,
    /// Everything synced, as this PC knows it. It's what goes in this PC's file.
    pub doc: Doc,
    /// The ids in the files of the snippets and groups here, by their ids here (each device
    /// numbers its own).
    groups: BTreeMap<u64, String>,
    snippets: BTreeMap<u64, String>,
    /// `None`: they don't sync, or haven't yet.
    seen_library: Option<Library>,
    seen_settings: Option<BTreeMap<String, SeenSetting>>,
    pub snippets_off: bool,
    pub settings_off: bool,
    /// `doc` has changed since this PC's file was written.
    pub dirty: bool,
}

/// What a sync changes on this PC.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// The snippets as they'll be, when they differ.
    pub library: Option<Library>,
    /// The settings to change.
    pub settings: BTreeMap<String, Value>,
    /// How many snippets are added, changed or deleted.
    pub snippets_changed: usize,
    /// The devices whose changes these are, by id.
    pub from: BTreeSet<String>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.library.is_none() && self.settings.is_empty()
    }
}

/// What joining the other devices does to the snippets here, to say so first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Joining {
    /// Already synced, and on this PC (a new Drawer's examples don't count).
    pub synced: usize,
    pub here: usize,
    /// On every device afterwards.
    pub after: usize,
    /// Abbreviations on both with different text: the synced one is used.
    pub replaced: Vec<String>,
}

/// A group with its snippets, as the files have them.
struct SharedGroup<'a> {
    id: &'a str,
    fields: Option<&'a Fields>,
    snippets: Vec<(&'a str, &'a Fields)>,
}

fn text<'a>(fields: &'a Fields, name: &str) -> &'a str {
    fields.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn flag(fields: &Fields, name: &str, missing: bool) -> bool {
    fields.get(name).and_then(Value::as_bool).unwrap_or(missing)
}

fn order(fields: &Fields) -> u64 {
    fields.get("order").and_then(Value::as_u64).unwrap_or(0)
}

/// The groups and snippets that aren't deleted, in order. A deleted group with a snippet still in
/// it (put there on another device at the same time) stays, for that snippet.
fn shared_groups(doc: &Doc) -> Vec<SharedGroup<'_>> {
    let mut groups: BTreeMap<&str, SharedGroup> = BTreeMap::new();
    for (id, item) in doc.groups.iter().filter(|(_, i)| !i.deleted) {
        groups.insert(id, SharedGroup { id, fields: item.value.as_ref(), snippets: Vec::new() });
    }
    for (id, item) in doc.snippets.iter().filter(|(_, i)| !i.deleted) {
        let Some(fields) = &item.value else { continue };
        let group = text(fields, "group");
        let shared = groups.entry(group).or_insert_with(|| SharedGroup { id: group, fields: doc.groups.get(group).and_then(|g| g.value.as_ref()), snippets: Vec::new() });
        shared.snippets.push((id, fields));
    }
    let mut groups: Vec<SharedGroup> = groups.into_values().collect();
    groups.sort_by_key(|g| (g.fields.map_or(u64::MAX, order), g.id));
    for g in &mut groups {
        g.snippets.sort_by_key(|(id, fields)| (order(fields), *id));
    }
    groups
}

/// The apps a group works in, as this system names them: the ones chosen on this system, or else
/// the other's with their names changed.
fn only_in(fields: &Fields, platform: &str) -> Vec<String> {
    let Some(Value::Object(by_platform)) = fields.get("onlyIn") else { return Vec::new() };
    let list = |v: &Value| v.as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>();
    match by_platform.get(platform) {
        Some(here) => list(here),
        None => by_platform.values().next().map(list).unwrap_or_default().iter().map(|a| app_name(a, platform)).collect(),
    }
}

/// Another system's app as `platform` names it: `Slack` on a Mac, `Slack.exe` on Windows.
fn app_name(app: &str, platform: &str) -> String {
    if platform == PLATFORM {
        return windows_app_name(app);
    }
    let app = app.trim();
    let bare = app.len().checked_sub(4).filter(|n| app.is_char_boundary(*n) && app[*n..].eq_ignore_ascii_case(".exe"));
    bare.map_or(app, |n| &app[..n]).to_string()
}

/// A group from the files, as it is here.
fn group_here(id: u64, fields: Option<&Fields>, platform: &str) -> Group {
    match fields {
        Some(f) => Group { id, name: text(f, "name").into(), enabled: flag(f, "enabled", true), only_in: only_in(f, platform), snippets: Vec::new() },
        None => Group { id, name: LOST_GROUP.into(), ..Group::default() },
    }
}

fn snippet_here(id: u64, f: &Fields) -> Snippet {
    Snippet {
        id,
        abbreviation: text(f, "abbreviation").into(),
        text: text(f, "text").into(),
        expand: f.get("expand").and_then(|e| serde_json::from_value(e.clone()).ok()),
        pattern: flag(f, "pattern", false),
        formatted: flag(f, "formatted", false),
    }
}

fn set(fields: &mut Fields, name: &str, value: impl Into<Value>) {
    fields.insert(name.into(), value.into());
}

/// Writes what differs between `group` and `was` (or everything, for a new one). A list of apps
/// is this system's own; without one here, the other system's counts (see `only_in`).
fn write_group(fields: &mut Fields, group: &Group, was: Option<&Group>, platform: &str) {
    if was.is_none_or(|w| w.name != group.name) {
        set(fields, "name", group.name.as_str());
    }
    if was.is_none_or(|w| w.enabled != group.enabled) {
        set(fields, "enabled", group.enabled);
    }
    if was.is_none_or(|w| w.only_in != group.only_in) && only_in(fields, platform) != group.only_in {
        let mut by_platform = fields.get("onlyIn").and_then(Value::as_object).cloned().unwrap_or_default();
        set(&mut by_platform, platform, group.only_in.clone());
        set(fields, "onlyIn", by_platform);
    }
}

fn write_snippet(fields: &mut Fields, snippet: &Snippet, was: Option<&Snippet>) {
    if was.is_none_or(|w| w.abbreviation != snippet.abbreviation) {
        set(fields, "abbreviation", snippet.abbreviation.as_str());
    }
    if was.is_none_or(|w| w.text != snippet.text) {
        set(fields, "text", snippet.text.as_str());
    }
    let mut optional = |name: &str, changed: bool, value: Option<Value>| {
        if changed {
            match value {
                Some(v) => set(fields, name, v),
                None => _ = fields.remove(name),
            }
        }
    };
    optional("expand", was.is_none_or(|w| w.expand != snippet.expand), snippet.expand.and_then(|e| serde_json::to_value(e).ok()));
    optional("pattern", was.is_none_or(|w| w.pattern != snippet.pattern), snippet.pattern.then_some(true.into()));
    optional("formatted", was.is_none_or(|w| w.formatted != snippet.formatted), snippet.formatted.then_some(true.into()));
}

/// New places for a list's items, where they need one. `list` has each one's id and whether it was
/// in this list at the last sync, `was` the list's order then, `place` where the files have it (0:
/// nowhere) and `end` the last place taken. As little as possible changes: added items go after
/// the others, and only a list put in another order is numbered again, around what still fits.
fn places(list: &[(u64, bool)], was: &[u64], place: impl Fn(u64) -> u64, end: u64) -> Vec<Option<u64>> {
    let known: Vec<u64> = list.iter().filter(|(_, old)| *old).map(|(id, _)| *id).collect();
    let present: HashSet<u64> = known.iter().copied().collect();
    let same_order = known.iter().eq(was.iter().filter(|id| present.contains(id)));
    let added_last = list.iter().skip_while(|(_, old)| *old).all(|(_, old)| !old);
    if same_order && added_last {
        return added(list, end);
    }
    let mut last = 0;
    list.iter()
        .map(|(id, _)| {
            let current = place(*id);
            let new = (current <= last).then_some(last + 1);
            last = new.unwrap_or(current);
            new
        })
        .collect()
}

/// A place after `end` for each item that wasn't in the list.
fn added(list: &[(u64, bool)], mut end: u64) -> Vec<Option<u64>> {
    let mut next = || {
        end += STEP;
        end
    };
    list.iter().map(|(_, old)| (!old).then(&mut next)).collect()
}

/// Whether `snippet` is another one than what had its number: nothing of that is left.
fn another(snippet: &Snippet, abbreviation: &str, text: &str) -> bool {
    let was_empty = abbreviation.is_empty() && text.is_empty();
    !was_empty && snippet.abbreviation != abbreviation && snippet.text != text
}

/// Whether two libraries hold the same, whatever their ids.
fn same_content(a: &Library, b: &Library) -> bool {
    let plain = |l: &Library| {
        let mut l = l.clone();
        for g in &mut l.groups {
            g.id = 0;
            g.snippets.iter_mut().for_each(|s| s.id = 0);
        }
        l
    };
    plain(a) == plain(b)
}

impl State {
    pub fn new(device: Device) -> State {
        State { device, ..State::default() }
    }

    /// The next sync joins again: what's synced replaces what's here where both have it, and
    /// nothing missing here counts as deleted. For when what's here can't be compared with last
    /// time, such as a snippets file that couldn't be read.
    pub fn forget_snippets(&mut self) {
        (self.seen_library, self.groups, self.snippets) = Default::default();
    }

    pub fn forget_settings(&mut self) {
        self.seen_settings = None;
    }

    /// Switches a part on or off. Off, it's left alone here but still passed on to the others.
    pub fn sync_snippets(&mut self, on: bool) {
        self.snippets_off = !on;
        self.forget_snippets();
    }

    pub fn sync_settings(&mut self, on: bool) {
        self.settings_off = !on;
        self.forget_settings();
    }

    fn stamp(&self, now: u64) -> Stamp {
        Stamp { at: self.doc.next_time(now), by: self.device.id.clone() }
    }

    /// Notes what changed here since the last time. Nothing, for a part that hasn't synced yet.
    /// `new_id` makes ids nothing else has.
    pub fn record(&mut self, local: &Local, now: u64, new_id: &mut dyn FnMut() -> String) {
        let stamp = self.stamp(now);
        if !self.snippets_off
            && let Some(seen) = self.seen_library.take()
        {
            self.dirty |= self.record_library(&local.library, &seen, false, &stamp, new_id);
            self.seen_library = Some(local.library.clone());
        }
        if !self.settings_off && self.seen_settings.is_some() {
            self.dirty |= self.record_settings(&local.settings, &stamp);
        }
    }

    /// One sync: notes what changed here, takes the other devices' files, and says what has to
    /// change here. What hasn't synced yet joins what's in the files (see `match_up`).
    pub fn sync(&mut self, local: &Local, others: &[Doc], now: u64, new_id: &mut dyn FnMut() -> String) -> Plan {
        self.record(local, now, new_id);
        for doc in others {
            self.dirty |= self.doc.merge(doc);
        }
        let stamp = self.stamp(now);
        if !self.snippets_off && self.seen_library.is_none() {
            self.dirty |= self.join_library(&local.library, &stamp, new_id);
        }
        if !self.settings_off && self.seen_settings.is_none() {
            self.dirty |= self.record_settings(&local.settings, &stamp);
        }
        self.plan(local)
    }

    /// `seen_library` stays `None` until `done`: stopped before that, it joins again.
    fn join_library(&mut self, local: &Library, stamp: &Stamp, new_id: &mut dyn FnMut() -> String) -> bool {
        let (mine, matched, dropped) = self.match_up(local, stamp);
        self.record_library(&mine, &matched, true, stamp, new_id) || dropped
    }

    fn record_settings(&mut self, local: &BTreeMap<String, Value>, stamp: &Stamp) -> bool {
        let mut changed = false;
        for (name, value) in local {
            let synced = self.doc.settings.get(name);
            let stamp = match self.seen_settings.as_ref().and_then(|s| s.get(name)) {
                Some(seen) if seen.value == *value => continue,
                Some(_) if synced.is_some_and(|i| i.value.as_ref() == Some(value)) => continue,
                Some(_) => stamp.clone(),
                // Not compared before: the synced one is used, if there is one. Otherwise this one
                // is the first, and loses to a change made anywhere.
                None if synced.is_some() => continue,
                None => Stamp { at: 0, by: self.device.id.clone() },
            };
            self.doc.settings.insert(name.clone(), Item { stamp, deleted: false, value: Some(value.clone()) });
            changed = true;
        }
        changed
    }

    /// Notes what differs between `local` and `seen`. While joining, `seen` has what matched as
    /// it is here, so only additions differ. True: something did.
    fn record_library(&mut self, local: &Library, seen: &Library, joining: bool, stamp: &Stamp, new_id: &mut dyn FnMut() -> String) -> bool {
        let mut changed = false;
        // One without an id in the files is only here for the snippets in it that have one.
        let was_groups: HashMap<u64, &Group> = seen.groups.iter().filter(|g| self.groups.contains_key(&g.id)).map(|g| (g.id, g)).collect();
        let mut was_snippets: HashMap<u64, (&Group, &Snippet)> = seen.all().map(|(g, s)| (s.id, (g, s))).collect();

        // Deleted here.
        let mut here: HashSet<u64> = local.all().map(|(_, s)| s.id).collect();
        // The number of a deleted snippet is given to the next one added. That's not a change of
        // the old one, which another device may delete later.
        let mut replaced = Vec::new();
        for (_, s) in local.all() {
            if let Some((_, was)) = was_snippets.get(&s.id) {
                if another(s, &was.abbreviation, &was.text) {
                    here.remove(&s.id);
                    replaced.push(s.id);
                }
            } else if let Some(shared) = self.snippets.get(&s.id) {
                // Numbered by a sync that was cut short before the snippets were saved.
                let fields = self.doc.snippets.get(shared).and_then(|i| i.value.as_ref());
                if fields.is_none_or(|f| another(s, text(f, "abbreviation"), text(f, "text"))) {
                    self.snippets.remove(&s.id);
                }
            }
        }
        for id in was_snippets.keys().filter(|id| !here.contains(id)) {
            let Some(shared) = self.snippets.remove(id) else { continue };
            if let Some(item) = self.doc.snippets.get_mut(&shared).filter(|i| !i.deleted) {
                *item = Item { stamp: stamp.clone(), deleted: true, value: None };
                changed = true;
            }
        }
        replaced.iter().for_each(|id| _ = was_snippets.remove(id));
        for g in local.groups.iter().filter(|g| !was_groups.contains_key(&g.id)) {
            let fields = self.groups.get(&g.id).and_then(|s| self.doc.groups.get(s)).and_then(|i| i.value.as_ref());
            if fields.is_none_or(|f| text(f, "name") != g.name) {
                self.groups.remove(&g.id);
            }
        }
        for id in was_groups.keys().filter(|id| local.group(**id).is_none()) {
            let Some(shared) = self.groups.remove(id) else { continue };
            if let Some(item) = self.doc.groups.get_mut(&shared).filter(|i| !i.deleted) {
                (item.stamp, item.deleted) = (stamp.clone(), true);
                changed = true;
            }
        }

        // Added or changed here.
        let place = |fields: Option<&Fields>| fields.map_or(0, order);
        let ends = |doc: &Doc| doc.groups.values().filter(|i| !i.deleted).map(|i| place(i.value.as_ref())).max().unwrap_or(0);
        let list: Vec<(u64, bool)> = local.groups.iter().map(|g| (g.id, was_groups.contains_key(&g.id))).collect();
        let was: Vec<u64> = seen.groups.iter().map(|g| g.id).collect();
        let group_place = |id: u64| place(self.groups.get(&id).and_then(|s| self.doc.groups.get(s)).and_then(|i| i.value.as_ref()));
        let new_places = if joining { added(&list, ends(&self.doc)) } else { places(&list, &was, group_place, ends(&self.doc)) };
        for (group, new_place) in local.groups.iter().zip(new_places) {
            let was = was_groups.get(&group.id).copied();
            let shared = self.groups.entry(group.id).or_insert_with(&mut *new_id).clone();
            let mut fields = self.doc.groups.get(&shared).and_then(|i| i.value.clone()).unwrap_or_default();
            let before = fields.clone();
            write_group(&mut fields, group, was, &self.device.platform);
            // One that's new here but not in the files is theirs, from a sync that was cut short.
            if let Some(at) = new_place.filter(|_| was.is_some() || before.is_empty()) {
                set(&mut fields, "order", at);
            }
            if fields != before {
                self.doc.groups.insert(shared, Item { stamp: stamp.clone(), deleted: false, value: Some(fields) });
                changed = true;
            }
        }
        for group in &local.groups {
            let shared_group = self.groups[&group.id].clone();
            let stayed = |id: u64| was_snippets.get(&id).is_some_and(|(g, _)| g.id == group.id);
            let list: Vec<(u64, bool)> = group.snippets.iter().map(|s| (s.id, stayed(s.id))).collect();
            let was: Vec<u64> = was_groups.get(&group.id).map(|g| g.snippets.iter().map(|s| s.id).collect()).unwrap_or_default();
            let in_group = self.doc.snippets.values().filter(|i| !i.deleted).filter_map(|i| i.value.as_ref()).filter(|f| text(f, "group") == shared_group);
            let end = in_group.map(order).max().unwrap_or(0);
            let snippet_place = |id: u64| place(self.snippets.get(&id).and_then(|s| self.doc.snippets.get(s)).and_then(|i| i.value.as_ref()));
            let new_places = if joining { added(&list, end) } else { places(&list, &was, snippet_place, end) };
            for (snippet, new_place) in group.snippets.iter().zip(new_places) {
                let was = was_snippets.get(&snippet.id).map(|(_, s)| *s);
                let shared = self.snippets.entry(snippet.id).or_insert_with(&mut *new_id).clone();
                let mut fields = self.doc.snippets.get(&shared).and_then(|i| i.value.clone()).unwrap_or_default();
                // Moved here, or new; but not when the files say so already, as above.
                let moved = !stayed(snippet.id) && text(&fields, "group") != shared_group;
                let before = fields.clone();
                write_snippet(&mut fields, snippet, was);
                if moved {
                    set(&mut fields, "group", shared_group.as_str());
                }
                if let Some(at) = new_place.filter(|_| moved || stayed(snippet.id)) {
                    set(&mut fields, "order", at);
                }
                if fields != before {
                    self.doc.snippets.insert(shared, Item { stamp: stamp.clone(), deleted: false, value: Some(fields) });
                    changed = true;
                }
            }
        }
        changed
    }

    /// For the first sync: which snippets and groups here are ones already synced. Gives the
    /// library to record, what of it counts as seen (the matching ones, so that the synced ones
    /// replace them), and whether something synced was deleted.
    ///
    /// The examples of a new Drawer make way for real snippets, on either side.
    fn match_up(&mut self, local: &Library, stamp: &Stamp) -> (Library, Library, bool) {
        self.forget_snippets();
        let examples = Library::starter();
        if same_content(local, &examples) && !(self.doc.groups.is_empty() && self.doc.snippets.is_empty()) {
            return (Library::default(), Library::default(), false);
        }
        let synced = self.library_here(&Library::default());
        if same_content(&synced, &examples) && local.all().next().is_some() {
            self.forget_snippets();
            let gone = |deleted: &mut bool, at: &mut Stamp| (*deleted, *at) = (true, stamp.clone());
            self.doc.groups.values_mut().filter(|i| !i.deleted).for_each(|i| gone(&mut i.deleted, &mut i.stamp));
            for item in self.doc.snippets.values_mut().filter(|i| !i.deleted) {
                gone(&mut item.deleted, &mut item.stamp);
                item.value = None;
            }
            return (local.clone(), Library::default(), true);
        }
        let (group_ids, snippet_ids) = (std::mem::take(&mut self.groups), std::mem::take(&mut self.snippets));
        let mut free: HashMap<_, u64> = HashMap::new();
        for (_, s) in synced.all() {
            if let Some(i) = identity(&s.abbreviation, &s.text) {
                free.entry(i).or_insert(s.id);
            }
        }
        let mut free_groups: Vec<&Group> = synced.groups.iter().collect();
        let mut seen = Library::default();
        for group in &local.groups {
            let same = free_groups.iter().position(|g| g.name.trim() == group.name.trim()).map(|i| free_groups.remove(i));
            if let Some(same) = same {
                self.groups.insert(group.id, group_ids[&same.id].clone());
            }
            let mut matched = Group { snippets: Vec::new(), ..group.clone() };
            for s in &group.snippets {
                if let Some(same) = identity(&s.abbreviation, &s.text).and_then(|i| free.remove(&i)) {
                    self.snippets.insert(s.id, snippet_ids[&same].clone());
                    matched.snippets.push(s.clone());
                }
            }
            if same.is_some() || !matched.snippets.is_empty() {
                seen.groups.push(matched);
            }
        }
        // A group here whose snippets are all synced ones, kept in other groups, isn't needed.
        let mut mine = local.clone();
        mine.groups.retain(|g| {
            let known = |s: &Snippet| self.snippets.contains_key(&s.id);
            self.groups.contains_key(&g.id) || g.snippets.is_empty() || !g.snippets.iter().all(known)
        });
        seen.groups.retain(|g| mine.group(g.id).is_some());
        (mine, seen, false)
    }

    /// The synced snippets as they are on this PC, where it has `local` now: the same ids for
    /// those it has, new ones for the rest.
    fn library_here(&mut self, local: &Library) -> Library {
        let by_shared = |ids: &BTreeMap<u64, String>| ids.iter().map(|(here, shared)| (shared.clone(), *here)).collect::<HashMap<String, u64>>();
        let (groups, snippets) = (by_shared(&self.groups), by_shared(&self.snippets));
        let used = local.groups.iter().map(|g| g.id).chain(local.all().map(|(_, s)| s.id));
        let mut next = used.chain(self.groups.keys().copied()).chain(self.snippets.keys().copied()).max().unwrap_or(0) + 1;
        let mut id_for = |known: Option<&u64>| match known {
            Some(id) => *id,
            None => {
                next += 1;
                next - 1
            }
        };
        let mut library = Library::default();
        let (mut group_ids, mut snippet_ids) = (BTreeMap::new(), BTreeMap::new());
        for shared in shared_groups(&self.doc) {
            let mut group = group_here(id_for(groups.get(shared.id)), shared.fields, &self.device.platform);
            group_ids.insert(group.id, shared.id.to_string());
            for (id, fields) in shared.snippets {
                let snippet = snippet_here(id_for(snippets.get(id)), fields);
                snippet_ids.insert(snippet.id, id.to_string());
                group.snippets.push(snippet);
            }
            library.groups.push(group);
        }
        (self.groups, self.snippets) = (group_ids, snippet_ids);
        library
    }

    /// What has to change on this PC for it to have what's in `doc`.
    fn plan(&mut self, local: &Local) -> Plan {
        let mut plan = Plan::default();
        if !self.snippets_off {
            let library = self.library_here(&local.library);
            if library != local.library {
                let find = |l: &Library, id: u64| l.all().find(|(_, s)| s.id == id).map(|(g, s)| (g.id, s.clone()));
                let ids: BTreeSet<u64> = library.all().chain(local.library.all()).map(|(_, s)| s.id).collect();
                for id in ids.into_iter().filter(|id| find(&library, *id) != find(&local.library, *id)) {
                    plan.snippets_changed += 1;
                    if let Some(item) = self.snippets.get(&id).and_then(|s| self.doc.snippets.get(s)) {
                        plan.from.insert(item.stamp.by.clone());
                    }
                }
                plan.library = Some(library);
            }
        }
        if !self.settings_off {
            for (name, here) in &local.settings {
                let Some(item) = self.doc.settings.get(name) else { continue };
                let applied = self.seen_settings.as_ref().and_then(|s| s.get(name)).is_some_and(|s| s.stamp == item.stamp);
                if let Some(value) = item.value.as_ref().filter(|v| !applied && *v != here) {
                    plan.settings.insert(name.clone(), value.clone());
                    plan.from.insert(item.stamp.by.clone());
                }
            }
        }
        plan
    }

    /// The plan is carried out and saved: `local` is what's here now.
    pub fn done(&mut self, local: &Local) {
        self.seen_library = (!self.snippets_off).then(|| local.library.clone());
        let stamp = |name: &String| self.doc.settings.get(name).map(|i| i.stamp.clone()).unwrap_or_default();
        self.seen_settings = (!self.settings_off).then(|| local.settings.iter().map(|(k, v)| (k.clone(), SeenSetting { value: v.clone(), stamp: stamp(k) })).collect());
    }

    /// What a first sync with `others` would do to the snippets here. Changes nothing.
    pub fn preview(&self, local: &Local, others: &[Doc]) -> Joining {
        let mut state = self.clone();
        for doc in others {
            state.doc.merge(doc);
        }
        let synced = state.clone().library_here(&Library::default());
        let mut n = 0;
        state.join_library(&local.library, &Stamp::default(), &mut || {
            n += 1;
            format!("new {n}")
        });
        let replaced = |(_, s): (&Group, &Snippet)| {
            let same = state.snippets.get(&s.id).and_then(|id| state.doc.snippets.get(id))?.value.as_ref()?;
            (text(same, "text") != s.text).then(|| s.abbreviation.clone())
        };
        let replaced = local.library.all().filter_map(replaced).collect();
        let after = state.library_here(&local.library).all().count();
        let here = if same_content(&local.library, &Library::starter()) { 0 } else { local.library.all().count() };
        Joining { synced: synced.all().count(), here, after, replaced }
    }
}
