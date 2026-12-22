//! The history, in SQLite at `%LOCALAPPDATA%\Clipmark\history.db` (local to this PC; it can
//! hold large images, so it doesn't roam).
//!
//! Each clip is one row; images are stored as PNG with a small thumbnail beside them, and text
//! with its formatted versions (HTML, RTF) when the app offered them. Copying the same content
//! again updates its row instead of adding one (`hash` is unique).
//!
//! **Everything copied is encrypted** for the signed-in Windows user (DPAPI,
//! `drawer_win::protect`): the text and the app it came from (together, as `body`), images,
//! thumbnails and formatting. The file alone, or a copy of it, shows nothing that was copied.
//! What stays readable is when, how big an image, how often used, and whether pinned. `hash`
//! is keyed with the history's own random key, itself encrypted in `meta`, so equal hashes
//! can't be matched against guesses. Deleted rows are overwritten (`secure_delete`).
//!
//! Rows that Cropmark split from a table are kept as collections (`collections`; each row a clip
//! with `collection` and `position`), apart from the history: never pruned or cleared with it.
//!
//! Version 1 (Clipmark's first version) kept everything in plain text; opening it converts it
//! in place, then rewrites the file (`VACUUM`) so the plain text is gone from it.

use crate::model::{Clip, Kind, NewClip, now_ms};
use drawer_win::protect::{protect, unprotect};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::{Path, PathBuf};

pub struct Store {
    db: Connection,
    /// The keyed hash's key (see the module docs).
    key: (u64, u64),
    /// Each clip's app and text, decrypted once (a decryption takes ~0.1 ms, and the list is
    /// read again after every copy). Clipmark shows them anyway, so they're in memory regardless.
    bodies: std::cell::RefCell<std::collections::HashMap<i64, (String, String)>>,
}

/// The schema this code writes (`PRAGMA user_version`).
const VERSION: i64 = 3;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (
    name    TEXT PRIMARY KEY,
    value   BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS clips (
    id      INTEGER PRIMARY KEY,
    kind    INTEGER NOT NULL,
    body    BLOB    NOT NULL,
    image   BLOB,
    thumb   BLOB,
    html    BLOB,
    rtf     BLOB,
    width   INTEGER NOT NULL DEFAULT 0,
    height  INTEGER NOT NULL DEFAULT 0,
    hash    INTEGER NOT NULL UNIQUE,
    created INTEGER NOT NULL,
    used    INTEGER NOT NULL,
    uses    INTEGER NOT NULL DEFAULT 0,
    pinned  INTEGER NOT NULL DEFAULT 0,
    collection INTEGER,
    position   INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS clips_by_use ON clips (pinned, used);
CREATE TABLE IF NOT EXISTS collections (
    id      INTEGER PRIMARY KEY,
    name    BLOB    NOT NULL,
    created INTEGER NOT NULL
);
";

const COLUMNS: &str = "id, kind, body, width, height, created, used, uses, pinned, (html IS NOT NULL OR rtf IS NOT NULL), collection, position";

/// The app and the text, sealed together: one decryption per clip when listing.
fn seal_body(source: &str, text: &str) -> Result<Vec<u8>, String> {
    let mut plain = Vec::with_capacity(source.len() + 1 + text.len());
    plain.extend_from_slice(source.as_bytes());
    plain.push(0);
    plain.extend_from_slice(text.as_bytes());
    protect(&plain)
}

fn open_body(sealed: &[u8]) -> Option<(String, String)> {
    let plain = unprotect(sealed).ok()?;
    let split = plain.iter().position(|b| *b == 0)?;
    Some((String::from_utf8_lossy(&plain[..split]).into_owned(), String::from_utf8_lossy(&plain[split + 1..]).into_owned()))
}

fn seal(bytes: Option<&[u8]>) -> Result<Option<Vec<u8>>, String> {
    bytes.map(protect).transpose()
}

/// A clip from a row of `COLUMNS`, its body decrypted (or taken from `bodies`). A row this user
/// can't decrypt (a file from another account or PC) is left out.
fn row_to_clip(r: &rusqlite::Row, bodies: &std::cell::RefCell<std::collections::HashMap<i64, (String, String)>>) -> rusqlite::Result<Option<Clip>> {
    let id: i64 = r.get(0)?;
    let cached = bodies.borrow().get(&id).cloned();
    let (source, text) = match cached {
        Some(body) => body,
        None => {
            let sealed: Vec<u8> = r.get(2)?;
            let Some(body) = open_body(&sealed) else { return Ok(None) };
            bodies.borrow_mut().insert(id, body.clone());
            body
        }
    };
    Ok(Some(Clip {
        id,
        kind: Kind::from_code(r.get(1)?),
        text,
        width: r.get::<_, i64>(3)? as u32,
        height: r.get::<_, i64>(4)? as u32,
        source,
        created: r.get(5)?,
        used: r.get(6)?,
        uses: r.get(7)?,
        pinned: r.get::<_, i64>(8)? != 0,
        formatted: r.get::<_, i64>(9)? != 0,
        collection: r.get(10)?,
        position: r.get(11)?,
    }))
}

/// The unique key of row `position` of collection `id`.
fn row_key(id: i64, position: i64) -> i64 {
    ((0x7Au64 << 56) | ((id as u64 & 0xFF_FFFF_FFFF) << 16) | (position as u64 & 0xFFFF)) as i64
}

/// The hash an edited clip keeps: a collection row keeps the key of its place (collection
/// and position), a history clip takes its new content's `hash`.
fn final_hash(clip: &Clip, hash: i64) -> i64 {
    match clip.collection {
        Some(collection) => row_key(collection, clip.position),
        None => hash,
    }
}

/// Writes `rows` into collection `id` at positions `first`, `first + 1`, …
fn insert_rows(tx: &rusqlite::Transaction, id: i64, first: i64, rows: &[NewClip], now: i64) -> Result<(), String> {
    let fail = |e: rusqlite::Error| format!("couldn't keep the rows: {e}");
    for (i, clip) in rows.iter().enumerate() {
        let position = first + i as i64;
        // Every row is kept, even two alike (a repeated or blank row): its key is its
        // place, not its content. (History hashes are random-looking 64-bit values, so
        // these can't meet one in practice.)
        let hash = row_key(id, position);
        tx.execute(
            "INSERT INTO clips (kind, body, image, thumb, html, rtf, width, height, hash, created, used, collection, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?11, ?12)",
            params![
                clip.kind.code(),
                seal_body(&clip.source, &clip.text)?,
                seal(clip.image_png.as_deref())?,
                seal(clip.thumb_png.as_deref())?,
                seal(clip.html.as_deref())?,
                seal(clip.rtf.as_deref())?,
                clip.width,
                clip.height,
                hash,
                now,
                id,
                position
            ],
        )
        .map_err(fail)?;
    }
    Ok(())
}

/// A named group of rows from Cropmark's Split into rows.
#[derive(Clone, PartialEq, Debug)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub created: i64,
    pub rows: usize,
}

/// A clip from another Drawer's export, with its times (Unix ms), uses and pin.
#[derive(Clone, Debug)]
pub struct SavedClip {
    pub clip: NewClip,
    pub created: i64,
    pub used: i64,
    pub uses: i64,
    pub pinned: bool,
}

/// A collection from another Drawer's export. A row that can't be used here is `None`.
#[derive(Clone, Debug)]
pub struct SavedCollection {
    pub name: String,
    pub created: i64,
    pub rows: Vec<Option<NewClip>>,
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

/// 128 random bits, from the OS (std seeds its hash keys from the system's random source).
fn random_key() -> (u64, u64) {
    use std::hash::BuildHasher;
    let a = std::collections::hash_map::RandomState::new().hash_one(0x5EED_u64);
    let b = std::collections::hash_map::RandomState::new().hash_one(0x00C0_FFEE_u64);
    (a, b)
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
        let fail = |e: rusqlite::Error| format!("couldn't set up the history: {e}");
        // WAL keeps the popup's reads from waiting on a write; secure_delete overwrites
        // deleted clips instead of leaving them in free pages.
        let _ = db.pragma_update(None, "journal_mode", "WAL");
        db.pragma_update(None, "secure_delete", "ON").map_err(fail)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(fail)?;
        let has_v1 = version < VERSION
            && db.query_row("SELECT COUNT(*) FROM pragma_table_info('clips') WHERE name = 'text'", [], |r| r.get::<_, i64>(0)).map_err(fail)? > 0;
        if has_v1 {
            db.execute_batch("ALTER TABLE clips RENAME TO clips_v1; DROP INDEX IF EXISTS clips_by_use;").map_err(fail)?;
        }
        db.execute_batch(SCHEMA).map_err(fail)?;
        // Version 2 histories gain collections (Cropmark's split rows).
        let has_collections = db.query_row("SELECT COUNT(*) FROM pragma_table_info('clips') WHERE name = 'collection'", [], |r| r.get::<_, i64>(0)).map_err(fail)? > 0;
        if !has_collections {
            db.execute_batch("ALTER TABLE clips ADD COLUMN collection INTEGER; ALTER TABLE clips ADD COLUMN position INTEGER NOT NULL DEFAULT 0;").map_err(fail)?;
        }
        db.execute_batch("CREATE INDEX IF NOT EXISTS clips_by_collection ON clips (collection, position);").map_err(fail)?;
        let key = Store::load_key(&db)?;
        let mut store = Store { db, key, bodies: Default::default() };
        if has_v1 {
            store.upgrade_v1()?;
        }
        if version < VERSION {
            store.db.pragma_update(None, "user_version", VERSION).map_err(fail)?;
        }
        Ok(store)
    }

    /// The hash key, made (and stored, encrypted) the first time.
    fn load_key(db: &Connection) -> Result<(u64, u64), String> {
        let sealed: Option<Vec<u8>> =
            db.query_row("SELECT value FROM meta WHERE name = 'hashKey'", [], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        if let Some(sealed) = sealed {
            let plain = unprotect(&sealed).map_err(|e| format!("the history belongs to another Windows user or PC ({e})"))?;
            let bytes: [u8; 16] = plain.try_into().map_err(|_| "the history's key is damaged".to_string())?;
            let (a, b) = bytes.split_at(8);
            return Ok((u64::from_le_bytes(a.try_into().expect("8 bytes")), u64::from_le_bytes(b.try_into().expect("8 bytes"))));
        }
        let key = random_key();
        let mut bytes = key.0.to_le_bytes().to_vec();
        bytes.extend_from_slice(&key.1.to_le_bytes());
        db.execute("INSERT INTO meta (name, value) VALUES ('hashKey', ?1)", [protect(&bytes)?]).map_err(|e| e.to_string())?;
        Ok(key)
    }

    /// Encrypts a version 1 history (`clips_v1`, plain text) into the current table, then
    /// rewrites the file so no plain text is left in it.
    fn upgrade_v1(&mut self) -> Result<(), String> {
        let fail = |e: rusqlite::Error| format!("couldn't encrypt the history: {e}");
        let tx = self.db.transaction().map_err(fail)?;
        {
            let mut read = tx
                .prepare("SELECT kind, text, image, thumb, width, height, source, created, used, uses, pinned FROM clips_v1")
                .map_err(fail)?;
            let mut write = tx
                .prepare(
                    "INSERT OR IGNORE INTO clips (kind, body, image, thumb, width, height, hash, created, used, uses, pinned)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .map_err(fail)?;
            let mut rows = read.query([]).map_err(fail)?;
            while let Some(r) = rows.next().map_err(fail)? {
                let kind = Kind::from_code(r.get(0).map_err(fail)?);
                let text: String = r.get(1).map_err(fail)?;
                let image: Option<Vec<u8>> = r.get(2).map_err(fail)?;
                let thumb: Option<Vec<u8>> = r.get(3).map_err(fail)?;
                let source: String = r.get(6).map_err(fail)?;
                let clip = NewClip { kind, text, image_png: image, thumb_png: thumb, width: 0, height: 0, source, html: None, rtf: None };
                write
                    .execute(params![
                        kind.code(),
                        seal_body(&clip.source, &clip.text)?,
                        seal(clip.image_png.as_deref())?,
                        seal(clip.thumb_png.as_deref())?,
                        r.get::<_, i64>(4).map_err(fail)?,
                        r.get::<_, i64>(5).map_err(fail)?,
                        clip.content_hash(self.key),
                        r.get::<_, i64>(7).map_err(fail)?,
                        r.get::<_, i64>(8).map_err(fail)?,
                        r.get::<_, i64>(9).map_err(fail)?,
                        r.get::<_, i64>(10).map_err(fail)?,
                    ])
                    .map_err(fail)?;
            }
        }
        tx.execute_batch("DROP TABLE clips_v1;").map_err(fail)?;
        tx.commit().map_err(fail)?;
        // The plain text is still in the WAL and in free pages: fold the WAL in, then rewrite.
        self.db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM; PRAGMA wal_checkpoint(TRUNCATE);").map_err(fail)?;
        Ok(())
    }

    /// Adds `clip`, or moves the same content to the top (with the new source and formatting).
    pub fn add(&self, clip: &NewClip) -> Result<Added, String> {
        let now = now_ms();
        let hash = clip.content_hash(self.key);
        let existing: Option<i64> =
            self.db.query_row("SELECT id FROM clips WHERE hash = ?1", [hash], |r| r.get(0)).optional().map_err(|e| e.to_string())?;
        if let Some(id) = existing {
            self.db.execute("UPDATE clips SET used = ?1 WHERE id = ?2", params![now, id]).map_err(|e| e.to_string())?;
            if !clip.source.is_empty() {
                self.db.execute("UPDATE clips SET body = ?1 WHERE id = ?2", params![seal_body(&clip.source, &clip.text)?, id]).map_err(|e| e.to_string())?;
                self.bodies.borrow_mut().remove(&id);
            }
            if clip.kind == Kind::Text {
                self.db
                    .execute("UPDATE clips SET html = ?1, rtf = ?2 WHERE id = ?3", params![seal(clip.html.as_deref())?, seal(clip.rtf.as_deref())?, id])
                    .map_err(|e| e.to_string())?;
            }
            return Ok(Added::Again(id));
        }
        self.db
            .execute(
                "INSERT INTO clips (kind, body, image, thumb, html, rtf, width, height, hash, created, used)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                params![
                    clip.kind.code(),
                    seal_body(&clip.source, &clip.text)?,
                    seal(clip.image_png.as_deref())?,
                    seal(clip.thumb_png.as_deref())?,
                    seal(clip.html.as_deref())?,
                    seal(clip.rtf.as_deref())?,
                    clip.width,
                    clip.height,
                    hash,
                    now
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(Added::New(self.db.last_insert_rowid()))
    }

    /// Up to `limit` clips of the history (pinned ones first, then most recently used first),
    /// then every collection's rows (by collection, in their order).
    pub fn list(&self, limit: usize) -> Vec<Clip> {
        let query = |sql: &str, params: &[&dyn rusqlite::ToSql]| -> Vec<Clip> {
            let Ok(mut stmt) = self.db.prepare(sql) else { return Vec::new() };
            stmt.query_map(params, |r| row_to_clip(r, &self.bodies)).map(|rows| rows.flatten().flatten().collect()).unwrap_or_default()
        };
        let mut clips = query(&format!("SELECT {COLUMNS} FROM clips WHERE collection IS NULL ORDER BY pinned DESC, used DESC, id DESC LIMIT ?1"), &[&(limit as i64)]);
        clips.extend(query(&format!("SELECT {COLUMNS} FROM clips WHERE collection IS NOT NULL ORDER BY collection DESC, position"), &[]));
        clips
    }

    /// Adds a collection named `name` holding `rows` in this order; returns its id. Rows are
    /// kept until the collection is deleted (never pruned or cleared with the history).
    /// Adds table rows to the history as ordinary clips (no collection), so they list in table
    /// order: the newest clip lists first, so the last row goes in first.
    pub fn add_rows(&self, rows: &[NewClip]) -> Result<(), String> {
        for row in rows.iter().rev() {
            self.add(row)?;
        }
        Ok(())
    }

    pub fn add_collection(&mut self, name: &str, rows: &[NewClip]) -> Result<i64, String> {
        let fail = |e: rusqlite::Error| format!("couldn't keep the rows: {e}");
        let now = now_ms();
        let tx = self.db.transaction().map_err(fail)?;
        tx.execute("INSERT INTO collections (name, created) VALUES (?1, ?2)", params![protect(name.as_bytes())?, now]).map_err(fail)?;
        let id = tx.last_insert_rowid();
        insert_rows(&tx, id, 0, rows, now)?;
        tx.commit().map_err(fail)?;
        Ok(id)
    }

    /// Adds `rows` to the end of collection `id` (the next page of a table, say); returns how
    /// many rows it holds now.
    pub fn append_to_collection(&mut self, id: i64, rows: &[NewClip]) -> Result<usize, String> {
        let fail = |e: rusqlite::Error| format!("couldn't keep the rows: {e}");
        let tx = self.db.transaction().map_err(fail)?;
        let exists: bool = tx.query_row("SELECT EXISTS (SELECT 1 FROM collections WHERE id = ?1)", [id], |r| r.get(0)).map_err(fail)?;
        if !exists {
            return Err("that collection was deleted".into());
        }
        let next: i64 = tx.query_row("SELECT COALESCE(MAX(position) + 1, 0) FROM clips WHERE collection = ?1", [id], |r| r.get(0)).map_err(fail)?;
        insert_rows(&tx, id, next, rows, now_ms())?;
        let total: i64 = tx.query_row("SELECT COUNT(*) FROM clips WHERE collection = ?1", [id], |r| r.get(0)).map_err(fail)?;
        tx.commit().map_err(fail)?;
        Ok(total as usize)
    }

    /// Whether `clip` is in the history already (so importing it would add nothing).
    pub fn would_skip(&self, clip: &NewClip) -> bool {
        self.db.query_row("SELECT EXISTS (SELECT 1 FROM clips WHERE hash = ?1)", [clip.content_hash(self.key)], |r| r.get(0)).unwrap_or(false)
    }

    /// Unpinned clips in the history (collections aside).
    pub fn unpinned_count(&self) -> usize {
        self.db.query_row("SELECT COUNT(*) FROM clips WHERE pinned = 0 AND collection IS NULL", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize
    }

    /// Adds clips and collections from another Drawer's export, all or none, with their times
    /// and pins (`None`: a clip that can't be used here). A clip that's here already isn't
    /// added again (it's pinned if either was), and neither is a collection with the same name
    /// and time. No time is put in the future. Returns how many were added and how many left
    /// out (here already, or unusable).
    pub fn restore(&mut self, clips: &[Option<SavedClip>], collections: &[SavedCollection]) -> Result<(usize, usize), String> {
        let fail = |e: rusqlite::Error| format!("couldn't add the clips: {e}");
        let now = now_ms();
        let here = self.collections();
        let key = self.key;
        let (mut added, mut already) = (0, 0);
        let tx = self.db.transaction().map_err(fail)?;
        for saved in clips {
            let Some(saved) = saved else {
                already += 1;
                continue;
            };
            let clip = &saved.clip;
            let hash = clip.content_hash(key);
            let used = saved.used.min(now);
            let existing: Option<i64> = tx.query_row("SELECT id FROM clips WHERE hash = ?1", [hash], |r| r.get(0)).optional().map_err(fail)?;
            if let Some(id) = existing {
                tx.execute("UPDATE clips SET used = MAX(used, ?1), pinned = MAX(pinned, ?2) WHERE id = ?3", params![used, saved.pinned as i64, id]).map_err(fail)?;
                already += 1;
                continue;
            }
            tx.execute(
                "INSERT INTO clips (kind, body, image, thumb, html, rtf, width, height, hash, created, used, uses, pinned)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    clip.kind.code(),
                    seal_body(&clip.source, &clip.text)?,
                    seal(clip.image_png.as_deref())?,
                    seal(clip.thumb_png.as_deref())?,
                    seal(clip.html.as_deref())?,
                    seal(clip.rtf.as_deref())?,
                    clip.width,
                    clip.height,
                    hash,
                    saved.created.min(used),
                    used,
                    saved.uses.max(0),
                    saved.pinned as i64
                ],
            )
            .map_err(fail)?;
            added += 1;
        }
        for c in collections {
            let rows: Vec<NewClip> = c.rows.iter().flatten().cloned().collect();
            if rows.is_empty() || here.iter().any(|h| h.name == c.name && h.created == c.created) {
                already += c.rows.len();
                continue;
            }
            let created = c.created.min(now);
            tx.execute("INSERT INTO collections (name, created) VALUES (?1, ?2)", params![protect(c.name.as_bytes())?, created]).map_err(fail)?;
            let id = tx.last_insert_rowid();
            insert_rows(&tx, id, 0, &rows, created)?;
            added += rows.len();
            already += c.rows.len() - rows.len();
        }
        tx.commit().map_err(fail)?;
        Ok((added, already))
    }

    /// Every collection, newest first.
    pub fn collections(&self) -> Vec<Collection> {
        let Ok(mut stmt) = self.db.prepare(
            "SELECT c.id, c.name, c.created, (SELECT COUNT(*) FROM clips WHERE collection = c.id) FROM collections c ORDER BY c.created DESC, c.id DESC",
        ) else {
            return Vec::new();
        };
        stmt.query_map([], |r| {
            let name: Vec<u8> = r.get(1)?;
            Ok(Collection {
                id: r.get(0)?,
                name: unprotect(&name).map(|n| String::from_utf8_lossy(&n).into_owned()).unwrap_or_default(),
                created: r.get(2)?,
                rows: r.get::<_, i64>(3)? as usize,
            })
        })
        .map(|rows| rows.flatten().collect())
        .unwrap_or_default()
    }

    /// Deletes a collection and its rows.
    pub fn delete_collection(&self, id: i64) {
        let _ = self.db.execute("DELETE FROM clips WHERE collection = ?1", [id]);
        let _ = self.db.execute("DELETE FROM collections WHERE id = ?1", [id]);
        self.forget_deleted();
    }

    /// Moves a collection's row `by` places (−1 up, 1 down), swapping with the row there.
    /// Returns whether it moved.
    pub fn move_in_collection(&mut self, clip: i64, by: i64) -> bool {
        let Ok(Some((collection, position))) = self
            .db
            .query_row("SELECT collection, position FROM clips WHERE id = ?1 AND collection IS NOT NULL", [clip], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))
            .optional()
        else {
            return false;
        };
        let target = position + by;
        let Ok(Some(other)) = self
            .db
            .query_row("SELECT id FROM clips WHERE collection = ?1 AND position = ?2", params![collection, target], |r| r.get::<_, i64>(0))
            .optional()
        else {
            return false;
        };
        let Ok(tx) = self.db.transaction() else { return false };
        let ok = tx.execute("UPDATE clips SET position = ?1 WHERE id = ?2", params![target, clip]).is_ok()
            && tx.execute("UPDATE clips SET position = ?1 WHERE id = ?2", params![position, other]).is_ok();
        ok && tx.commit().is_ok()
    }

    /// Replaces text clip `id`'s text with `text` (edited in the history): its formatting is
    /// dropped, since it no longer matches. Another clip with the same text merges into this
    /// one (keeping its pin), so the history still has each text once.
    pub fn update_text(&self, id: i64, text: &str) -> Result<(), String> {
        let clip = self.get(id).ok_or("that clip was deleted")?;
        if clip.kind != Kind::Text {
            return Err("only text can be edited here".into());
        }
        if text.trim().is_empty() {
            return Err("the text is empty".into());
        }
        let hash = NewClip::text(text, clip.source.as_str()).content_hash(self.key);
        self.merge_duplicate(id, clip.collection, hash)?;
        self.db
            .execute(
                "UPDATE clips SET body = ?1, html = NULL, rtf = NULL, hash = ?2 WHERE id = ?3",
                params![seal_body(&clip.source, text)?, final_hash(&clip, hash), id],
            )
            .map_err(|e| e.to_string())?;
        self.bodies.borrow_mut().remove(&id);
        Ok(())
    }

    /// Replaces image clip `id`'s picture (edited in Cropmark's editor). Its text, a table
    /// row's, stays. Another clip with the same picture merges into this one.
    pub fn update_image(&self, id: i64, image: &image::RgbaImage) -> Result<(), String> {
        let clip = self.get(id).ok_or("that clip was deleted")?;
        if clip.kind != Kind::Image {
            return Err("that clip isn't an image".into());
        }
        let new = crate::capture::image_clip(image, &clip.source);
        let hash = new.content_hash(self.key);
        self.merge_duplicate(id, clip.collection, hash)?;
        self.db
            .execute(
                "UPDATE clips SET image = ?1, thumb = ?2, width = ?3, height = ?4, hash = ?5 WHERE id = ?6",
                params![
                    seal(new.image_png.as_deref())?,
                    seal(new.thumb_png.as_deref())?,
                    new.width,
                    new.height,
                    final_hash(&clip, hash),
                    id
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Gives collection rows corrected text: clip id, the text it was corrected from, the new
    /// text. A row deleted or changed since is left alone. Returns how many changed.
    pub fn correct_rows(&mut self, rows: &[(i64, String, String)]) -> Result<usize, String> {
        let current: Vec<(Clip, &String)> = rows
            .iter()
            .filter_map(|(id, old, new)| self.get(*id).filter(|c| c.collection.is_some() && c.text == *old).map(|c| (c, new)))
            .collect();
        let fail = |e: rusqlite::Error| format!("couldn't change the rows: {e}");
        let tx = self.db.transaction().map_err(fail)?;
        for (clip, text) in &current {
            // A row's hash is its place in the collection, not its content: it stays.
            tx.execute("UPDATE clips SET body = ?1 WHERE id = ?2", params![seal_body(&clip.source, text)?, clip.id]).map_err(fail)?;
        }
        tx.commit().map_err(fail)?;
        for (clip, _) in &current {
            self.bodies.borrow_mut().remove(&clip.id);
        }
        Ok(current.len())
    }

    /// Before clip `id` takes `hash`: another history clip with that hash is deleted, its pin
    /// carried over. Collection rows keep their own keys, so they never clash.
    fn merge_duplicate(&self, id: i64, collection: Option<i64>, hash: i64) -> Result<(), String> {
        if collection.is_some() {
            return Ok(());
        }
        let other: Option<(i64, i64)> = self
            .db
            .query_row("SELECT id, pinned FROM clips WHERE hash = ?1 AND id != ?2", params![hash, id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((other, pinned)) = other {
            if pinned != 0 {
                self.set_pinned(id, true);
            }
            self.delete(other);
        }
        Ok(())
    }


    pub fn get(&self, id: i64) -> Option<Clip> {
        self.db.query_row(&format!("SELECT {COLUMNS} FROM clips WHERE id = ?1"), [id], |r| row_to_clip(r, &self.bodies)).optional().ok().flatten().flatten()
    }

    /// A sealed column of one clip, decrypted.
    fn column(&self, column: &str, id: i64) -> Option<Vec<u8>> {
        let sealed: Option<Vec<u8>> =
            self.db.query_row(&format!("SELECT {column} FROM clips WHERE id = ?1"), [id], |r| r.get(0)).optional().ok().flatten().flatten();
        sealed.and_then(|s| unprotect(&s).ok())
    }

    pub fn image_png(&self, id: i64) -> Option<Vec<u8>> {
        self.column("image", id)
    }

    pub fn thumb_png(&self, id: i64) -> Option<Vec<u8>> {
        self.column("thumb", id)
    }

    /// The clip's formatted versions: HTML (``HTML Format``) and RTF, as copied.
    pub fn formatting(&self, id: i64) -> (Option<Vec<u8>>, Option<Vec<u8>>) {
        (self.column("html", id), self.column("rtf", id))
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
        self.bodies.borrow_mut().remove(&id);
    }

    /// Deletes everything that isn't pinned.
    pub fn clear_unpinned(&self) -> usize {
        let deleted = self.db.execute("DELETE FROM clips WHERE pinned = 0 AND collection IS NULL", []).unwrap_or(0);
        self.forget_deleted();
        deleted
    }

    /// Keeps the `keep` most recently used unpinned clips and deletes the rest. Pinned clips
    /// are never deleted.
    pub fn prune(&self, keep: usize) -> usize {
        let deleted = self
            .db
            .execute(
                "DELETE FROM clips WHERE pinned = 0 AND collection IS NULL AND id NOT IN
                 (SELECT id FROM clips WHERE pinned = 0 AND collection IS NULL ORDER BY used DESC, id DESC LIMIT ?1)",
                [keep as i64],
            )
            .unwrap_or(0);
        if deleted > 0 {
            self.forget_deleted();
        }
        deleted
    }

    /// Drops the cached text of clips no longer in the history.
    fn forget_deleted(&self) {
        let Ok(mut stmt) = self.db.prepare("SELECT id FROM clips") else { return };
        let ids: std::collections::HashSet<i64> = stmt.query_map([], |r| r.get(0)).map(|rows| rows.flatten().collect()).unwrap_or_default();
        self.bodies.borrow_mut().retain(|id, _| ids.contains(id));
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

    fn tempdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join("clipmark-tests").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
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
            html: None,
            rtf: None,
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
    fn formatting_is_kept_and_follows_the_latest_copy() {
        let s = Store::open_in_memory();
        let html = b"Version:0.9\r\n<b>bold</b>".to_vec();
        let id = s.add(&NewClip::text("bold", "WINWORD.EXE").with_formatting(Some(html.clone()), Some(b"{\\rtf1 x}".to_vec()))).unwrap().id();
        assert!(s.get(id).unwrap().formatted);
        assert_eq!(s.formatting(id), (Some(html), Some(b"{\\rtf1 x}".to_vec())));
        // The same text copied again as plain text: same clip, now without formatting.
        assert_eq!(s.add(&NewClip::text("bold", "notepad.exe")).unwrap(), Added::Again(id));
        assert!(!s.get(id).unwrap().formatted);
        assert_eq!(s.formatting(id), (None, None));
    }

    #[test]
    fn nothing_copied_is_readable_in_the_file() {
        let dir = tempdir("sealed");
        let path = dir.join("history.db");
        {
            let s = Store::open(&path).unwrap();
            s.add(&NewClip::text("TopSecretPhrase", "SecretApp.exe").with_formatting(Some(b"<i>TopSecretPhrase</i>".to_vec()), None))
                .unwrap();
        }
        let bytes = [std::fs::read(&path).unwrap(), std::fs::read(path.with_extension("db-wal")).unwrap_or_default()].concat();
        for needle in [&b"TopSecretPhrase"[..], b"SecretApp"] {
            assert!(!bytes.windows(needle.len()).any(|w| w == needle), "{} is in the file", String::from_utf8_lossy(needle));
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.list(5)[0].text, "TopSecretPhrase", "and it reads back");
        assert_eq!(s.add(&NewClip::text("TopSecretPhrase", "")).unwrap(), Added::Again(s.list(5)[0].id), "the key survives reopening");
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_first_version_history_is_encrypted_in_place() {
        let dir = tempdir("upgrade");
        let path = dir.join("history.db");
        std::fs::create_dir_all(&dir).unwrap();
        {
            // Clipmark's first schema, with a pinned text clip and an image.
            let db = Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE clips (id INTEGER PRIMARY KEY, kind INTEGER NOT NULL, text TEXT NOT NULL, image BLOB, thumb BLOB,
                 width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0, hash INTEGER NOT NULL UNIQUE,
                 source TEXT NOT NULL DEFAULT '', created INTEGER NOT NULL, used INTEGER NOT NULL,
                 uses INTEGER NOT NULL DEFAULT 0, pinned INTEGER NOT NULL DEFAULT 0);
                 CREATE INDEX clips_by_use ON clips (pinned, used);
                 INSERT INTO clips (kind, text, hash, source, created, used, uses, pinned)
                     VALUES (0, 'OldPlainSecret', 11, 'OldApp.exe', 1, 5, 2, 1);
                 INSERT INTO clips (kind, text, image, thumb, width, height, hash, created, used)
                     VALUES (1, '', x'0102', x'03', 30, 20, 12, 2, 4);",
            )
            .unwrap();
        }
        let s = Store::open(&path).unwrap();
        let list = s.list(10);
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].text.as_str(), list[0].source.as_str(), list[0].pinned, list[0].uses), ("OldPlainSecret", "OldApp.exe", true, 2));
        assert_eq!((list[1].kind, list[1].width, list[1].height), (Kind::Image, 30, 20));
        assert_eq!(s.image_png(list[1].id), Some(vec![1, 2]));
        assert_eq!(s.add(&NewClip::text("OldPlainSecret", "")).unwrap(), Added::Again(list[0].id), "rehashed with the new key");
        drop(s);
        let bytes = std::fs::read(&path).unwrap();
        assert!(!bytes.windows(14).any(|w| w == b"OldPlainSecret"), "no plain text left after the rewrite");
        assert_eq!(Store::open(&path).unwrap().list(10).len(), 2, "opening again changes nothing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// How long listing a full history takes (each clip is one decryption). Run by hand:
    /// `cargo test -p clipmark --release -- --ignored listing_a_full_history`.
    #[test]
    #[ignore = "a timing, not a check"]
    fn listing_a_full_history() {
        let s = Store::open_in_memory();
        for i in 0..1500 {
            s.add(&NewClip::text(format!("clip number {i} with a line of ordinary text in it"), "notepad.exe")).unwrap();
        }
        let start = std::time::Instant::now();
        let n = s.list(2000).len();
        println!("LIST {n} clips in {} ms", start.elapsed().as_millis());
        let again = std::time::Instant::now();
        s.list(2000);
        println!("AGAIN in {} ms", again.elapsed().as_millis());
    }
    fn row(text: &str) -> NewClip {
        let mut c = NewClip::text(text, "Cropmark");
        c.kind = Kind::Image;
        c.image_png = Some(text.as_bytes().to_vec());
        c.thumb_png = Some(vec![1]);
        c
    }

    #[test]
    fn collections_keep_their_order_apart_from_the_history() {
        let mut s = Store::open_in_memory();
        s.add(&NewClip::text("history clip", "notepad.exe")).unwrap();
        let id = s.add_collection("Invoices", &[row("INV-1\tAcme"), row("INV-2\tBolt"), row("INV-3\tCore")]).unwrap();
        let cols = s.collections();
        assert_eq!((cols.len(), cols[0].name.as_str(), cols[0].rows), (1, "Invoices", 3));
        let list = s.list(10);
        assert_eq!(list[0].text, "history clip", "the history first");
        let rows: Vec<&str> = list.iter().filter(|c| c.collection == Some(id)).map(|c| c.text.as_str()).collect();
        assert_eq!(rows, ["INV-1\tAcme", "INV-2\tBolt", "INV-3\tCore"]);
        // Two rows alike (a repeated or blank one) are both kept.
        let twins = s.add_collection("Twins", &[row("same"), row("same")]).unwrap();
        assert_eq!(s.list(20).iter().filter(|c| c.collection == Some(twins)).count(), 2);
        // The same row in another collection is its own clip.
        let again = s.add_collection("Again", &[row("INV-1\tAcme")]).unwrap();
        assert_ne!(again, id);
        assert_eq!(s.collections().len(), 3);
    }

    #[test]
    fn edited_text_replaces_the_clip_and_merges_a_duplicate() {
        let s = Store::open_in_memory();
        let Added::New(id) = s.add(&NewClip::text("Hello wrold", "notepad.exe").with_formatting(Some(b"<b>x</b>".to_vec()), None)).unwrap() else { panic!() };
        let Added::New(twin) = s.add(&NewClip::text("Hello world", "word.exe")).unwrap() else { panic!() };
        s.set_pinned(twin, true);
        s.update_text(id, "Hello world").unwrap();
        let clip = s.get(id).unwrap();
        assert_eq!((clip.text.as_str(), clip.source.as_str(), clip.formatted, clip.pinned), ("Hello world", "notepad.exe", false, true));
        assert!(s.get(twin).is_none(), "the same text is kept once");
        // Copying the edited text again finds the edited clip.
        assert!(matches!(s.add(&NewClip::text("Hello world", "notepad.exe")).unwrap(), Added::Again(i) if i == id));
        assert!(s.update_text(id, "   ").is_err());
        let Added::New(files) = s.add(&NewClip::files(&[PathBuf::from("C:\\a.txt")], "explorer.exe")).unwrap() else { panic!() };
        assert!(s.update_text(files, "C:\\b.txt").is_err(), "files can't be edited");
    }

    #[test]
    fn an_edited_image_replaces_the_picture_and_keeps_a_rows_text() {
        let mut s = Store::open_in_memory();
        let img = |v: u8, w: u32| image::RgbaImage::from_pixel(w, 10, image::Rgba([v, v, v, 255]));
        let Added::New(id) = s.add(&crate::capture::image_clip(&img(10, 20), "SnippingTool.exe")).unwrap() else { panic!() };
        s.update_image(id, &img(200, 40)).unwrap();
        let clip = s.get(id).unwrap();
        assert_eq!((clip.width, clip.height), (40, 10));
        let png = s.image_png(id).unwrap();
        assert_eq!(image::load_from_memory(&png).unwrap().to_rgba8().get_pixel(0, 0)[0], 200);
        let mut r = crate::capture::image_clip(&img(1, 30), "Cropmark");
        r.text = "INV-1\tAcme".into();
        let coll = s.add_collection("Invoices", &[r]).unwrap();
        let row = s.list(10).into_iter().find(|c| c.collection == Some(coll)).unwrap();
        s.update_image(row.id, &img(2, 30)).unwrap();
        let row = s.get(row.id).unwrap();
        assert_eq!((row.text.as_str(), row.collection, row.position), ("INV-1\tAcme", Some(coll), 0));
        assert!(s.update_image(row.id + 1000, &img(3, 5)).is_err());
    }

    #[test]
    fn corrected_rows_keep_their_place_and_picture() {
        let mut s = Store::open_in_memory();
        let id = s.add_collection("Orders", &[row("INV-l\tAcrne"), row("INV-2\tBolt"), row("INV-3\tCare")]).unwrap();
        let Added::New(loose) = s.add(&NewClip::text("INV-l", "")).unwrap() else { panic!() };
        let ids: Vec<i64> = s.list(10).into_iter().filter(|c| c.collection == Some(id)).map(|c| c.id).collect();
        let fixes = [
            (ids[0], "INV-l\tAcrne".to_string(), "INV-1\tAcme".to_string()),
            (ids[2], "what it said before".into(), "INV-3\tCore".into()),
            (loose, "INV-l".into(), "INV-1".into()),
            (9999, "".into(), "gone".into()),
        ];
        assert_eq!(s.correct_rows(&fixes).unwrap(), 1, "only a row still as it was read");
        let rows: Vec<(i64, String)> = s.list(10).into_iter().filter(|c| c.collection == Some(id)).map(|c| (c.position, c.text)).collect();
        assert_eq!(rows, [(0, "INV-1\tAcme".to_string()), (1, "INV-2\tBolt".into()), (2, "INV-3\tCare".into())]);
        assert_eq!(s.get(loose).unwrap().text, "INV-l", "history clips are left alone");
    }

    #[test]
    fn rows_without_a_collection_join_the_history_in_table_order() {
        let s = Store::open_in_memory();
        s.add(&NewClip::text("older clip", "notepad.exe")).unwrap();
        wait();
        s.add_rows(&[row("INV-1\tAcme"), row("INV-2\tBolt"), row("INV-3\tCore")]).unwrap();
        let texts: Vec<String> = s.list(10).into_iter().map(|c| c.text).collect();
        assert_eq!(texts, ["INV-1\tAcme", "INV-2\tBolt", "INV-3\tCore", "older clip"]);
        assert!(s.list(10).iter().all(|c| c.collection.is_none()));
        assert!(s.collections().is_empty());
    }

    #[test]
    fn the_next_page_of_rows_goes_on_the_end() {
        let mut s = Store::open_in_memory();
        let id = s.add_collection("Orders", &[row("1"), row("2")]).unwrap();
        let other = s.add_collection("Other", &[row("x")]).unwrap();
        // Moving a row first, so positions aren't simply 0..n.
        let first = s.list(10).iter().find(|c| c.text == "2").unwrap().id;
        assert!(s.move_in_collection(first, -1));
        assert_eq!(s.append_to_collection(id, &[row("3"), row("4"), row("2")]).unwrap(), 5);
        let rows: Vec<String> = s.list(20).into_iter().filter(|c| c.collection == Some(id)).map(|c| c.text).collect();
        assert_eq!(rows, ["2", "1", "3", "4", "2"], "after the existing rows, in order; a repeat is kept");
        assert_eq!(s.collections().iter().find(|c| c.id == other).unwrap().rows, 1, "other collections are untouched");
        s.delete_collection(other);
        assert!(s.append_to_collection(other, &[row("y")]).is_err(), "a deleted collection can't take rows");
    }

    #[test]
    fn pruning_and_clearing_leave_collections_alone() {
        let mut s = Store::open_in_memory();
        s.add_collection("Rows", &[row("a"), row("b")]).unwrap();
        for i in 0..5 {
            wait();
            s.add(&NewClip::text(format!("clip {i}"), "")).unwrap();
        }
        s.prune(1);
        assert_eq!(s.count(), 1 + 2);
        s.clear_unpinned();
        assert_eq!(s.count(), 2, "only the collection's rows are left");
    }

    #[test]
    fn rows_move_within_their_collection_and_collections_delete_whole() {
        let mut s = Store::open_in_memory();
        let id = s.add_collection("Rows", &[row("a"), row("b"), row("c")]).unwrap();
        let ids: Vec<i64> = s.list(10).iter().map(|c| c.id).collect();
        assert!(s.move_in_collection(ids[2], -1), "c moves up");
        assert!(!s.move_in_collection(ids[0], -1), "a is already first");
        let order: Vec<String> = s.list(10).into_iter().map(|c| c.text).collect();
        assert_eq!(order, ["a", "c", "b"]);
        s.delete_collection(id);
        assert_eq!((s.count(), s.collections().len()), (0, 0));
    }

    #[test]
    fn a_version_2_history_gains_collections() {
        let dir = tempdir("v2");
        let path = dir.join("history.db");
        std::fs::create_dir_all(&dir).unwrap();
        {
            let s = Store::open(&path).unwrap();
            s.add(&NewClip::text("kept from before", "")).unwrap();
            // Back to version 2's table, as the previous Clipmark made it.
            s.db.execute_batch("DROP INDEX clips_by_collection; ALTER TABLE clips DROP COLUMN position; ALTER TABLE clips DROP COLUMN collection; PRAGMA user_version = 2;").unwrap();
        }
        let mut s = Store::open(&path).unwrap();
        assert_eq!(s.list(5)[0].text, "kept from before");
        s.add_collection("New", &[row("x")]).unwrap();
        assert_eq!(s.collections()[0].rows, 1);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_file_database_reopens_with_its_clips() {
        let dir = tempdir("reopen");
        let path = dir.join("nested").join("history.db");
        Store::open(&path).unwrap().add(&NewClip::text("kept", "")).unwrap();
        assert_eq!(Store::open(&path).unwrap().list(5)[0].text, "kept");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
