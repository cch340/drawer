//! The history, in SQLite at `%LOCALAPPDATA%\Clipmark\history.db` (local to this PC; it can
//! hold large images, so it doesn't roam).
//!
//! Each clip is one row; images are stored as PNG with a small thumbnail beside them. Copying
//! the same content again updates its row instead of adding one (`hash` is unique).

use crate::model::{Clip, Kind, NewClip, now_ms};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};

pub struct Store {
    db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS clips (
    id      INTEGER PRIMARY KEY,
    kind    INTEGER NOT NULL,
    text    TEXT    NOT NULL,
    image   BLOB,
    thumb   BLOB,
    width   INTEGER NOT NULL DEFAULT 0,
    height  INTEGER NOT NULL DEFAULT 0,
    hash    INTEGER NOT NULL UNIQUE,
    source  TEXT    NOT NULL DEFAULT '',
    created INTEGER NOT NULL,
    used    INTEGER NOT NULL,
    uses    INTEGER NOT NULL DEFAULT 0,
    pinned  INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS clips_by_use ON clips (pinned, used);
";

const COLUMNS: &str = "id, kind, text, width, height, source, created, used, uses, pinned";

fn row_to_clip(r: &rusqlite::Row) -> rusqlite::Result<Clip> {
    Ok(Clip {
        id: r.get(0)?,
        kind: Kind::from_code(r.get(1)?),
        text: r.get(2)?,
        width: r.get::<_, i64>(3)? as u32,
        height: r.get::<_, i64>(4)? as u32,
        source: r.get(5)?,
        created: r.get(6)?,
        used: r.get(7)?,
        uses: r.get(8)?,
        pinned: r.get::<_, i64>(9)? != 0,
    })
}

/// What adding a clip did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Added {
    New(i64),
    /// It was already there: moved to the top.
    Again(i64),
}

impl Added {
    pub fn id(self) -> i64 {
        match self {
            Added::New(id) | Added::Again(id) => id,
        }
    }
}

impl Store {
    pub fn default_path() -> PathBuf {
        let local = std::env::var("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
        local.join("Clipmark").join("history.db")
    }

    pub fn open(path: &Path) -> Result<Store, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
        }
        let db = Connection::open(path).map_err(|e| format!("couldn't open {}: {e}", path.display()))?;
        Store::setup(db)
    }

    pub fn open_in_memory() -> Store {
        Store::setup(Connection::open_in_memory().expect("in-memory database")).expect("schema")
    }

    fn setup(db: Connection) -> Result<Store, String> {
        // WAL keeps the popup's reads from waiting on a write.
        let _ = db.pragma_update(None, "journal_mode", "WAL");
        db.execute_batch(SCHEMA).map_err(|e| format!("couldn't set up the history: {e}"))?;
        Ok(Store { db })
    }

    /// Adds `clip`, or moves the same content to the top (with the new source).
    pub fn add(&self, clip: &NewClip) -> Result<Added, String> {
        let now = now_ms();
        let hash = clip.content_hash();
        let existing: Option<i64> =
            self.db.query_row("SELECT id FROM clips WHERE hash = ?1", [hash], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        if let Some(id) = existing {
            self.db
                .execute("UPDATE clips SET used = ?1, source = CASE WHEN ?2 = '' THEN source ELSE ?2 END WHERE id = ?3", params![now, clip.source, id])
                .map_err(|e| e.to_string())?;
            return Ok(Added::Again(id));
        }
        self.db
            .execute(
                "INSERT INTO clips (kind, text, image, thumb, width, height, hash, source, created, used)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
                params![clip.kind.code(), clip.text, clip.image_png, clip.thumb_png, clip.width, clip.height, hash, clip.source, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(Added::New(self.db.last_insert_rowid()))
    }

    /// Up to `limit` clips: pinned ones first, then most recently used first.
    pub fn list(&self, limit: usize) -> Vec<Clip> {
        let sql = format!("SELECT {COLUMNS} FROM clips ORDER BY pinned DESC, used DESC, id DESC LIMIT ?1");
        let Ok(mut stmt) = self.db.prepare(&sql) else { return Vec::new() };
        stmt.query_map([limit as i64], row_to_clip).map(|rows| rows.flatten().collect()).unwrap_or_default()
    }

    pub fn get(&self, id: i64) -> Option<Clip> {
        self.db.query_row(&format!("SELECT {COLUMNS} FROM clips WHERE id = ?1"), [id], row_to_clip).optional().ok().flatten()
    }

    pub fn image_png(&self, id: i64) -> Option<Vec<u8>> {
        self.db.query_row("SELECT image FROM clips WHERE id = ?1", [id], |r| r.get(0)).optional().ok().flatten().flatten()
    }

    pub fn thumb_png(&self, id: i64) -> Option<Vec<u8>> {
        self.db.query_row("SELECT thumb FROM clips WHERE id = ?1", [id], |r| r.get(0)).optional().ok().flatten().flatten()
    }

    /// The clip was pasted: it moves to the top and counts one more use.
    pub fn touch(&self, id: i64) {
        let _ = self.db.execute("UPDATE clips SET used = ?1, uses = uses + 1 WHERE id = ?2", params![now_ms(), id]);
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) {
        let _ = self.db.execute("UPDATE clips SET pinned = ?1 WHERE id = ?2", params![pinned as i64, id]);
    }

    pub fn delete(&self, id: i64) {
        let _ = self.db.execute("DELETE FROM clips WHERE id = ?1", [id]);
    }

    /// Deletes everything that isn't pinned.
    pub fn clear_unpinned(&self) -> usize {
        self.db.execute("DELETE FROM clips WHERE pinned = 0", []).unwrap_or(0)
    }

    /// Keeps the `keep` most recently used unpinned clips and deletes the rest. Pinned clips
    /// are never deleted.
    pub fn prune(&self, keep: usize) -> usize {
        self.db
            .execute(
                "DELETE FROM clips WHERE pinned = 0 AND id NOT IN
                 (SELECT id FROM clips WHERE pinned = 0 ORDER BY used DESC, id DESC LIMIT ?1)",
                [keep as i64],
            )
            .unwrap_or(0)
    }

    pub fn count(&self) -> usize {
        self.db.query_row("SELECT COUNT(*) FROM clips", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait() {
        // `used` has millisecond resolution; keep orders unambiguous.
        std::thread::sleep(std::time::Duration::from_millis(3));
    }

    #[test]
    fn adding_the_same_content_moves_it_to_the_top() {
        let s = Store::open_in_memory();
        let a = s.add(&NewClip::text("alpha", "a.exe")).unwrap();
        wait();
        s.add(&NewClip::text("beta", "b.exe")).unwrap();
        wait();
        let again = s.add(&NewClip::text("alpha", "c.exe")).unwrap();
        assert!(matches!(a, Added::New(_)));
        assert_eq!(again, Added::Again(a.id()));
        let list = s.list(10);
        assert_eq!(list.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["alpha", "beta"]);
        assert_eq!(list[0].source, "c.exe", "the latest source wins");
        s.add(&NewClip::text("alpha", "")).unwrap();
        assert_eq!(s.get(a.id()).unwrap().source, "c.exe", "an unknown source keeps the old one");
    }

    #[test]
    fn pinned_clips_list_first_and_survive_clearing_and_pruning() {
        let s = Store::open_in_memory();
        let keep = s.add(&NewClip::text("pinned", "")).unwrap().id();
        s.set_pinned(keep, true);
        for i in 0..5 {
            wait();
            s.add(&NewClip::text(format!("clip {i}"), "")).unwrap();
        }
        assert_eq!(s.list(10)[0].text, "pinned");
        assert_eq!(s.prune(2), 3);
        assert_eq!(s.list(10).iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["pinned", "clip 4", "clip 3"]);
        assert_eq!(s.clear_unpinned(), 2);
        assert_eq!(s.count(), 1);
    }

    #[test]
    fn touching_counts_uses_and_reorders() {
        let s = Store::open_in_memory();
        let first = s.add(&NewClip::text("first", "")).unwrap().id();
        wait();
        s.add(&NewClip::text("second", "")).unwrap();
        wait();
        s.touch(first);
        let list = s.list(10);
        assert_eq!(list[0].id, first);
        assert_eq!(list[0].uses, 1);
    }

    #[test]
    fn images_keep_their_bytes_and_size() {
        let s = Store::open_in_memory();
        let clip = NewClip {
            kind: Kind::Image,
            text: String::new(),
            image_png: Some(vec![1, 2, 3]),
            thumb_png: Some(vec![4]),
            width: 30,
            height: 20,
            source: "mspaint.exe".into(),
        };
        let id = s.add(&clip).unwrap().id();
        assert_eq!(s.image_png(id), Some(vec![1, 2, 3]));
        assert_eq!(s.thumb_png(id), Some(vec![4]));
        let got = s.get(id).unwrap();
        assert_eq!((got.kind, got.width, got.height), (Kind::Image, 30, 20));
        s.delete(id);
        assert_eq!(s.get(id), None);
        assert_eq!(s.image_png(id), None);
    }

    #[test]
    fn a_file_database_reopens_with_its_clips() {
        let dir = std::env::temp_dir().join("clipmark-tests").join(format!("{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("history.db");
        Store::open(&path).unwrap().add(&NewClip::text("kept", "")).unwrap();
        assert_eq!(Store::open(&path).unwrap().list(5)[0].text, "kept");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
