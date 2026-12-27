//! What's synced: groups, snippets and settings, each an item with the time of its last change.
//! Every device writes only its own file, holding all it knows, and reads the others'; the newest
//! change of each item wins, so the order the files are read in doesn't matter.

use serde_json::{Map, Value};
use std::collections::BTreeMap;

pub const FORMAT: &str = "drawer-sync";
pub const VERSION: u32 = 1;
/// The largest time a file may have: what a JSON number holds exactly everywhere.
const LATEST: u64 = 1 << 53;

/// An item's fields. Ones this version doesn't know are kept, so an older Drawer doesn't lose
/// what a newer one wrote.
pub type Fields = Map<String, Value>;

/// When something was changed, in Unix milliseconds, and by which device. The later one wins;
/// at the same time, the higher device id, so that every device picks the same.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    pub at: u64,
    pub by: String,
}

/// A group, a snippet or a setting.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Item<T> {
    #[serde(flatten)]
    pub stamp: Stamp,
    /// It's gone. A deleted item stays in the file, or a device that was off would bring it back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub deleted: bool,
    /// Missing for a deleted snippet, so its text doesn't stay in Drive. A deleted group keeps
    /// its name, for a snippet another device put in it at the same time.
    #[serde(default = "Option::default", skip_serializing_if = "Option::is_none")]
    pub value: Option<T>,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Doc {
    pub groups: BTreeMap<String, Item<Fields>>,
    pub snippets: BTreeMap<String, Item<Fields>>,
    pub settings: BTreeMap<String, Item<Value>>,
}

/// Takes what's newer in `from`. True: something was.
fn take_newer<T: Clone>(into: &mut BTreeMap<String, Item<T>>, from: &BTreeMap<String, Item<T>>) -> bool {
    let mut changed = false;
    for (id, item) in from {
        if into.get(id).is_none_or(|mine| item.stamp > mine.stamp) {
            into.insert(id.clone(), item.clone());
            changed = true;
        }
    }
    changed
}

impl Doc {
    /// Takes what's newer in `other`. True: something was.
    pub fn merge(&mut self, other: &Doc) -> bool {
        let groups = take_newer(&mut self.groups, &other.groups);
        let snippets = take_newer(&mut self.snippets, &other.snippets);
        take_newer(&mut self.settings, &other.settings) || groups || snippets
    }

    fn times(&self) -> impl Iterator<Item = u64> {
        let fields = self.groups.values().chain(self.snippets.values()).map(|i| i.stamp.at);
        fields.chain(self.settings.values().map(|i| i.stamp.at))
    }

    /// The time for a change made now: after every change known here, even when this device's
    /// clock is behind the one that made it.
    pub fn next_time(&self, now: u64) -> u64 {
        now.max(self.times().max().map_or(0, |t| t + 1))
    }

    pub fn is_empty(&self) -> bool {
        self.groups.is_empty() && self.snippets.is_empty() && self.settings.is_empty()
    }
}

/// A device, as the others show it.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Device {
    pub id: String,
    /// The computer's name.
    #[serde(default)]
    pub name: String,
    /// `windows` or `mac`.
    #[serde(default)]
    pub platform: String,
}

/// One device's file.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CloudFile {
    pub format: String,
    pub version: u32,
    pub device: Device,
    /// When it was written, in Unix milliseconds.
    pub synced: u64,
    /// The device was disconnected. Its file stays, as it may have changes nobody has read yet,
    /// but it's no longer one of the person's devices.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left: bool,
    #[serde(flatten)]
    pub doc: Doc,
}

/// Why a file can't be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// Not one of these files, or damaged.
    Damaged,
    /// From a newer Drawer, with changes this one would lose.
    Newer,
}

impl CloudFile {
    pub fn new(device: Device, synced: u64, doc: Doc) -> CloudFile {
        CloudFile { format: FORMAT.into(), version: VERSION, device, synced, left: false, doc }
    }

    pub fn encoded(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("plain JSON")
    }

    pub fn decode(data: &[u8]) -> Result<CloudFile, Unreadable> {
        #[derive(serde::Deserialize)]
        struct Header {
            format: String,
            version: u32,
        }
        let header: Header = serde_json::from_slice(data).map_err(|_| Unreadable::Damaged)?;
        if header.format != FORMAT {
            return Err(Unreadable::Damaged);
        }
        if header.version > VERSION {
            return Err(Unreadable::Newer);
        }
        let file: CloudFile = serde_json::from_slice(data).map_err(|_| Unreadable::Damaged)?;
        // A time past the end would leave no later one for the next change.
        if file.doc.times().any(|t| t >= LATEST) { Err(Unreadable::Damaged) } else { Ok(file) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(at: u64, by: &str, value: &str) -> Item<Value> {
        Item { stamp: Stamp { at, by: by.into() }, deleted: false, value: Some(value.into()) }
    }

    #[test]
    fn the_newest_wins_in_any_order() {
        let docs: Vec<Doc> = [item(5, "a", "first"), item(9, "a", "tie, lower id"), item(9, "b", "tie, higher id"), item(7, "c", "older")]
            .into_iter()
            .map(|i| Doc { settings: [("appearance".to_string(), i)].into(), ..Doc::default() })
            .collect();
        for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]] {
            let mut doc = Doc::default();
            for i in order {
                doc.merge(&docs[i]);
            }
            assert_eq!(doc.settings["appearance"].value, Some("tie, higher id".into()));
            assert!(!doc.merge(&docs[2]), "nothing new the second time");
        }
    }

    #[test]
    fn a_change_is_later_than_everything_known() {
        let doc = Doc { settings: [("a".to_string(), item(500, "x", ""))].into(), ..Doc::default() };
        assert_eq!((doc.next_time(900), doc.next_time(100)), (900, 501), "a clock that's behind still wins");
        assert_eq!(Doc::default().next_time(0), 0);
    }

    #[test]
    fn files_round_trip_and_strange_ones_are_refused() {
        let doc = Doc { settings: [("a".to_string(), item(5, "x", "y"))].into(), ..Doc::default() };
        let file = CloudFile::new(Device { id: "x".into(), name: "PC".into(), platform: "windows".into() }, 7, doc);
        let json = String::from_utf8(file.encoded()).unwrap();
        assert_eq!(json, r#"{"format":"drawer-sync","version":1,"device":{"id":"x","name":"PC","platform":"windows"},"synced":7,"groups":{},"snippets":{},"settings":{"a":{"at":5,"by":"x","value":"y"}}}"#);
        assert_eq!(CloudFile::decode(json.as_bytes()).unwrap(), file);
        let refused = |from: &str, to: &str| CloudFile::decode(json.replace(from, to).as_bytes()).unwrap_err();
        assert_eq!(refused(r#""version":1"#, r#""version":2"#), Unreadable::Newer);
        assert_eq!(refused("drawer-sync", "drawer-export"), Unreadable::Damaged);
        assert_eq!(refused(r#""at":5"#, r#""at":9007199254740992"#), Unreadable::Damaged, "a time with none after it");
        assert_eq!(refused(r#""at":5"#, r#""at":-5"#), Unreadable::Damaged);
        assert_eq!(CloudFile::decode(b"").unwrap_err(), Unreadable::Damaged);
    }
}
