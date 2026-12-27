import CryptoKit
import Foundation
import Security
import SQLite3

/// The history, in SQLite at `~/Library/Application Support/Drawer/Clipmark/history.db`.
/// The same schema as the Windows app's `clipmark/src/store.rs`.
///
/// Each clip is one row; images are stored as PNG with a small thumbnail beside them, and text
/// with its formatted versions (HTML, RTF) when the app offered them. Copying the same content
/// again updates its row instead of adding one (`hash` is unique).
///
/// **Everything copied is encrypted** (AES-GCM) with a key kept in the user's Keychain
/// (`HistoryKey`): the text and the app it came from (together, as `body`), images,
/// thumbnails and formatting. The file alone, or a copy of it, shows nothing that was copied.
/// What stays readable is when, how big an image, how often used, and whether pinned. `hash` is
/// an HMAC keyed from the same key, so equal hashes can't be matched against guesses. Deleted
/// rows are overwritten (`secure_delete`).
///
/// Rows that Cropmark splits from a table are kept as collections (`collections`; each row a
/// clip with `collection` and `position`), apart from the history: never pruned or cleared with it.
@MainActor
final class ClipStore {
    private let db: SQLite
    private let key: SymmetricKey
    private let hashKey: SymmetricKey
    /// Each clip's app and text, decrypted once (the list is read again after every copy).
    private var bodies: [Int64: (source: String, text: String)] = [:]

    static var defaultURL: URL {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory())
        return support.appendingPathComponent("Drawer/Clipmark/history.db")
    }

    /// Opens (or makes) the history at `url` with `key`. A history `key` can't open (made with
    /// another key, say the Keychain item was deleted) is set aside as `history-unreadable-….db`.
    init(url: URL, key: SymmetricKey) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        var db = try SQLite(path: url.path)
        if try !Self.keyFits(db, key) {
            db.close()
            let aside = url.deletingLastPathComponent()
                .appendingPathComponent("history-unreadable-\(Int(Date().timeIntervalSince1970)).db")
            try FileManager.default.moveItem(at: url, to: aside)
            for suffix in ["-wal", "-shm"] { try? FileManager.default.removeItem(atPath: url.path + suffix) }
            db = try SQLite(path: url.path)
        }
        self.db = db
        self.key = key
        hashKey = HKDF<SHA256>.deriveKey(inputKeyMaterial: key, info: Data("clipmark hash".utf8), outputByteCount: 32)
        try setUp()
    }

    /// An in-memory history, for the debug harness.
    init(inMemoryWith key: SymmetricKey) throws {
        db = try SQLite(path: ":memory:")
        self.key = key
        hashKey = HKDF<SHA256>.deriveKey(inputKeyMaterial: key, info: Data("clipmark hash".utf8), outputByteCount: 32)
        try setUp()
    }

    private static let schema = """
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
        CREATE INDEX IF NOT EXISTS clips_by_collection ON clips (collection, position);
        CREATE TABLE IF NOT EXISTS collections (
            id      INTEGER PRIMARY KEY,
            name    BLOB    NOT NULL,
            created INTEGER NOT NULL
        );
        """

    private static let columns = "id, kind, body, width, height, created, used, uses, pinned, (html IS NOT NULL OR rtf IS NOT NULL), collection, position"

    private func setUp() throws {
        // WAL keeps reads from waiting on a write; secure_delete overwrites deleted clips
        // instead of leaving them in free pages.
        try? db.exec("PRAGMA journal_mode = WAL")
        try db.exec("PRAGMA secure_delete = ON")
        try db.exec(Self.schema)
        try db.exec("PRAGMA user_version = 3")
        if try db.query("SELECT value FROM meta WHERE name = 'keyCheck'", { $0.blob(0) }).first == nil {
            try db.run("INSERT INTO meta (name, value) VALUES ('keyCheck', ?)", [.blob(seal(Data("clipmark".utf8)))])
        }
    }

    /// Whether `key` opens the history at `url`; nil when there's no history yet to try it on.
    static func opens(_ url: URL, with key: SymmetricKey) -> Bool? {
        guard FileManager.default.fileExists(atPath: url.path), let db = try? SQLite(path: url.path) else { return nil }
        defer { db.close() }
        guard let check = try? db.query("SELECT value FROM meta WHERE name = 'keyCheck'", { $0.blob(0) }).first, check != nil else { return nil }
        return try? keyFits(db, key)
    }

    /// Leaves the key for the version that's replacing this one (see `HistoryKey`).
    func handOverKey(_ keys: HistoryKey = HistoryKey()) {
        keys.handOver(key)
    }

    /// A key made from the history's, to lock something else with. It lasts as long as that one, also
    /// through updates, without macOS asking for anything.
    func key(for purpose: String) -> SymmetricKey {
        HKDF<SHA256>.deriveKey(inputKeyMaterial: key, info: Data(purpose.utf8), outputByteCount: 32)
    }

    /// Whether `key` opens the history at `db` (a new, empty file fits any key).
    private static func keyFits(_ db: SQLite, _ key: SymmetricKey) throws -> Bool {
        let hasMeta = try db.query("SELECT COUNT(*) FROM sqlite_master WHERE name = 'meta'", { $0.int(0) }).first ?? 0
        guard hasMeta > 0 else { return true }
        guard let check = try db.query("SELECT value FROM meta WHERE name = 'keyCheck'", { $0.blob(0) }).first,
              let check else { return true }
        return (try? AES.GCM.open(AES.GCM.SealedBox(combined: check), using: key)) == Data("clipmark".utf8)
    }

    // MARK: - Sealing

    private func seal(_ data: Data) -> Data {
        // AES-GCM with a fresh random nonce never fails for in-memory data.
        (try? AES.GCM.seal(data, using: key).combined) ?? Data()
    }

    private func unseal(_ data: Data?) -> Data? {
        guard let data, let box = try? AES.GCM.SealedBox(combined: data) else { return nil }
        return try? AES.GCM.open(box, using: key)
    }

    /// The app and the text, sealed together: one decryption per clip when listing.
    private func sealBody(source: String, text: String) -> Data {
        var plain = Data(source.utf8)
        plain.append(0)
        plain.append(Data(text.utf8))
        return seal(plain)
    }

    private func openBody(_ sealed: Data?) -> (source: String, text: String)? {
        guard let plain = unseal(sealed), let split = plain.firstIndex(of: 0) else { return nil }
        return (String(decoding: plain[plain.startIndex..<split], as: UTF8.self),
                String(decoding: plain[plain.index(after: split)...], as: UTF8.self))
    }

    /// The keyed hash of a clip's content (see `NewClip.hashInput`).
    func hash(_ clip: NewClip) -> Int64 {
        let mac = HMAC<SHA256>.authenticationCode(for: clip.hashInput, using: hashKey)
        return Data(mac).prefix(8).withUnsafeBytes { Int64(bitPattern: $0.loadUnaligned(as: UInt64.self)) }
    }

    private func clip(_ row: SQLite.Row) -> Clip? {
        let id = row.int(0)
        let body: (source: String, text: String)
        if let cached = bodies[id] {
            body = cached
        } else {
            // A row this key can't open is left out.
            guard let opened = openBody(row.blob(2)) else { return nil }
            bodies[id] = opened
            body = opened
        }
        return Clip(id: id, kind: ClipKind(rawValue: Int(row.int(1))) ?? .text, text: body.text,
                    width: Int(row.int(3)), height: Int(row.int(4)), source: body.source,
                    created: row.int(5), used: row.int(6), uses: row.int(7), pinned: row.int(8) != 0,
                    formatted: row.int(9) != 0, collection: row.isNull(10) ? nil : row.int(10), position: row.int(11))
    }

    // MARK: - The history

    enum Added: Equatable {
        case new(Int64)
        /// It was already there: moved to the top.
        case again(Int64)

        var id: Int64 {
            switch self { case .new(let id), .again(let id): id }
        }
    }

    /// Adds `clip`, or moves the same content to the top (with the new source and formatting).
    @discardableResult
    func add(_ clip: NewClip, now: Int64 = nowMs()) throws -> Added {
        let hash = hash(clip)
        if let id = try db.query("SELECT id FROM clips WHERE hash = ?", [.int(hash)], { $0.int(0) }).first {
            try db.run("UPDATE clips SET used = ? WHERE id = ?", [.int(now), .int(id)])
            if !clip.source.isEmpty {
                try db.run("UPDATE clips SET body = ? WHERE id = ?", [.blob(sealBody(source: clip.source, text: clip.text)), .int(id)])
                bodies[id] = nil
            }
            if clip.kind == .text {
                try db.run("UPDATE clips SET html = ?, rtf = ? WHERE id = ?",
                           [.blob(clip.html.map(seal)), .blob(clip.rtf.map(seal)), .int(id)])
            }
            return .again(id)
        }
        try db.run("""
            INSERT INTO clips (kind, body, image, thumb, html, rtf, width, height, hash, created, used)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            """, [.int(Int64(clip.kind.rawValue)), .blob(sealBody(source: clip.source, text: clip.text)),
                  .blob(clip.imagePNG.map(seal)), .blob(clip.thumbPNG.map(seal)), .blob(clip.html.map(seal)),
                  .blob(clip.rtf.map(seal)), .int(Int64(clip.width)), .int(Int64(clip.height)), .int(hash),
                  .int(now), .int(now)])
        return .new(db.lastInsertID)
    }

    /// Adds table rows to the history as ordinary clips (no collection), listed in table order.
    /// The most recent clip lists first, so the last row goes in first, each a millisecond apart
    /// (a row that was there already keeps its old ID, which would order a tie wrongly).
    func addRows(_ rows: [NewClip]) throws {
        let now = nowMs()
        try db.transaction {
            for (i, row) in rows.enumerated().reversed() { try add(row, now: now - Int64(i)) }
        }
    }

    // MARK: - Editing a clip

    /// Replaces text clip `id`'s text. Its formatting goes (it's for the old text). If another
    /// clip in the history already has this text, the two become one.
    func updateText(_ id: Int64, _ text: String) throws {
        guard let clip = get(id) else { throw ClipStoreError.message("That clip was deleted.") }
        guard clip.kind == .text else { throw ClipStoreError.message("Only text can be edited here.") }
        guard !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { throw ClipStoreError.message("The text is empty.") }
        let hash = hash(.text(text))
        try db.transaction {
            try mergeDuplicate(of: clip, hash: hash)
            try db.run("UPDATE clips SET body = ?, html = NULL, rtf = NULL, hash = ? WHERE id = ?",
                       [.blob(sealBody(source: clip.source, text: text)), .int(finalHash(clip, hash)), .int(id)])
        }
        bodies[id] = nil
    }

    /// Replaces image clip `id`'s picture and thumbnail with `new`'s. Its text (a table row's),
    /// app and place in a collection stay.
    func updateImage(_ id: Int64, _ new: NewClip) throws {
        guard let clip = get(id) else { throw ClipStoreError.message("That clip was deleted.") }
        guard clip.kind == .image, new.kind == .image, let png = new.imagePNG else {
            throw ClipStoreError.message("That clip isn't an image.")
        }
        let hash = hash(new)
        try db.transaction {
            try mergeDuplicate(of: clip, hash: hash)
            try db.run("UPDATE clips SET image = ?, thumb = ?, width = ?, height = ?, hash = ? WHERE id = ?",
                       [.blob(seal(png)), .blob(new.thumbPNG.map(seal)), .int(Int64(new.width)), .int(Int64(new.height)),
                        .int(finalHash(clip, hash)), .int(id)])
        }
    }

    /// Before `clip` takes `hash`: another history clip with that hash is deleted and its pin
    /// carried over (`hash` is unique). Collection rows keep their own keys, so they never clash.
    private func mergeDuplicate(of clip: Clip, hash: Int64) throws {
        guard clip.collection == nil,
              let other = try db.query("SELECT id, pinned FROM clips WHERE hash = ? AND id != ?", [.int(hash), .int(clip.id)],
                                       { (id: $0.int(0), pinned: $0.int(1) != 0) }).first else { return }
        if other.pinned { try db.run("UPDATE clips SET pinned = 1 WHERE id = ?", [.int(clip.id)]) }
        try db.run("DELETE FROM clips WHERE id = ?", [.int(other.id)])
        bodies[other.id] = nil
    }

    /// What `clip`'s row stores as its hash once its content hashes to `hash`: a collection row
    /// keeps the key of its place.
    private func finalHash(_ clip: Clip, _ hash: Int64) -> Int64 {
        clip.collection.map { Self.rowKey($0, clip.position) } ?? hash
    }

    /// Gives collection rows corrected text (read again by Cropmark): each a clip's id, the text
    /// it was corrected from, and the new text. A row deleted, or given other text, since then is
    /// left alone. Returns how many changed.
    func correctRows(_ rows: [(id: Int64, old: String, new: String)]) throws -> Int {
        try db.transaction {
            var changed = 0
            for row in rows {
                guard let clip = get(row.id), clip.collection != nil, clip.text == row.old else { continue }
                // Its hash is the key of its place, so it stays.
                try db.run("UPDATE clips SET body = ? WHERE id = ?", [.blob(sealBody(source: clip.source, text: row.new)), .int(row.id)])
                bodies[row.id] = nil
                changed += 1
            }
            return changed
        }
    }

    // MARK: - Reading

    /// Up to `limit` clips of the history (pinned ones first, then most recently used first),
    /// then every collection's rows (by collection, in their order).
    func list(limit: Int) -> [Clip] {
        let history = (try? db.query("SELECT \(Self.columns) FROM clips WHERE collection IS NULL ORDER BY pinned DESC, used DESC, id DESC LIMIT ?",
                                     [.int(Int64(limit))], clip)) ?? []
        let rows = (try? db.query("SELECT \(Self.columns) FROM clips WHERE collection IS NOT NULL ORDER BY collection DESC, position", [], clip)) ?? []
        return history.compactMap { $0 } + rows.compactMap { $0 }
    }

    func get(_ id: Int64) -> Clip? {
        (try? db.query("SELECT \(Self.columns) FROM clips WHERE id = ?", [.int(id)], clip))?.first ?? nil
    }

    /// A sealed column of one clip, decrypted.
    private func column(_ name: String, _ id: Int64) -> Data? {
        unseal((try? db.query("SELECT \(name) FROM clips WHERE id = ?", [.int(id)], { $0.blob(0) }))?.first ?? nil)
    }

    func imagePNG(_ id: Int64) -> Data? { column("image", id) }
    func thumbPNG(_ id: Int64) -> Data? { column("thumb", id) }

    /// The clip's formatted versions: HTML and RTF, as copied.
    func formatting(_ id: Int64) -> (html: Data?, rtf: Data?) {
        (column("html", id), column("rtf", id))
    }

    /// The clip was pasted: it moves to the top and counts one more use.
    func touch(_ id: Int64) {
        _ = try? db.run("UPDATE clips SET used = ?, uses = uses + 1 WHERE id = ?", [.int(nowMs()), .int(id)])
    }

    /// For the harness's sample history: when a clip was last used.
    func setUsedForTesting(_ id: Int64, _ ms: Int64) {
        _ = try? db.run("UPDATE clips SET used = ?, created = ? WHERE id = ?", [.int(ms), .int(ms), .int(id)])
    }

    func setPinned(_ id: Int64, _ pinned: Bool) {
        _ = try? db.run("UPDATE clips SET pinned = ? WHERE id = ?", [.int(pinned ? 1 : 0), .int(id)])
    }

    func delete(_ id: Int64) {
        _ = try? db.run("DELETE FROM clips WHERE id = ?", [.int(id)])
        bodies[id] = nil
    }

    /// Deletes everything in the history that isn't pinned (collections stay).
    @discardableResult
    func clearUnpinned() -> Int {
        let deleted = (try? db.run("DELETE FROM clips WHERE pinned = 0 AND collection IS NULL")) ?? 0
        forgetDeleted()
        return deleted
    }

    /// Keeps the `keep` most recently used unpinned clips and deletes the rest. Pinned clips
    /// and collections are never deleted.
    @discardableResult
    func prune(keep: Int) -> Int {
        let deleted = (try? db.run("""
            DELETE FROM clips WHERE pinned = 0 AND collection IS NULL AND id NOT IN
            (SELECT id FROM clips WHERE pinned = 0 AND collection IS NULL ORDER BY used DESC, id DESC LIMIT ?)
            """, [.int(Int64(keep))])) ?? 0
        if deleted > 0 { forgetDeleted() }
        return deleted
    }

    /// Unpinned clips in the history (Clear deletes these).
    var unpinnedCount: Int {
        Int((try? db.query("SELECT COUNT(*) FROM clips WHERE pinned = 0 AND collection IS NULL", { $0.int(0) }))?.first ?? 0)
    }

    private func forgetDeleted() {
        let ids = Set((try? db.query("SELECT id FROM clips", { $0.int(0) })) ?? [])
        bodies = bodies.filter { ids.contains($0.key) }
    }

    // MARK: - Collections (rows from Cropmark's Split Rows)

    /// A named group of rows from Cropmark's Split Rows.
    struct Collection: Equatable, Identifiable {
        let id: Int64
        let name: String
        let created: Int64
        let rows: Int
    }

    /// The unique key of row `position` of collection `id`. History hashes are random-looking
    /// 64-bit values, so these can't meet one in practice.
    private static func rowKey(_ id: Int64, _ position: Int64) -> Int64 {
        Int64(bitPattern: (0x7A << 56) | ((UInt64(bitPattern: id) & 0xFF_FFFF_FFFF) << 16) | (UInt64(bitPattern: position) & 0xFFFF))
    }

    private func insertRows(_ id: Int64, from first: Int64, _ rows: [NewClip], now: Int64) throws {
        for (i, clip) in rows.enumerated() {
            let position = first + Int64(i)
            // Every row is kept, even two alike: its key is its place, not its content.
            try db.run("""
                INSERT INTO clips (kind, body, image, thumb, html, rtf, width, height, hash, created, used, collection, position)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """, [.int(Int64(clip.kind.rawValue)), .blob(sealBody(source: clip.source, text: clip.text)),
                      .blob(clip.imagePNG.map(seal)), .blob(clip.thumbPNG.map(seal)), .blob(clip.html.map(seal)),
                      .blob(clip.rtf.map(seal)), .int(Int64(clip.width)), .int(Int64(clip.height)),
                      .int(Self.rowKey(id, position)), .int(now), .int(now), .int(id), .int(position)])
        }
    }

    /// Adds a collection named `name` holding `rows` in this order; returns its id.
    func addCollection(name: String, rows: [NewClip]) throws -> Int64 {
        let now = nowMs()
        return try db.transaction {
            try db.run("INSERT INTO collections (name, created) VALUES (?, ?)", [.blob(seal(Data(name.utf8))), .int(now)])
            let id = db.lastInsertID
            try insertRows(id, from: 0, rows, now: now)
            return id
        }
    }

    /// Adds `rows` to the end of collection `id`; returns how many rows it holds now.
    func appendToCollection(_ id: Int64, rows: [NewClip]) throws -> Int {
        try db.transaction {
            guard (try db.query("SELECT COUNT(*) FROM collections WHERE id = ?", [.int(id)], { $0.int(0) }).first ?? 0) > 0 else {
                throw ClipStoreError.message("That collection was deleted.")
            }
            let next = try db.query("SELECT COALESCE(MAX(position) + 1, 0) FROM clips WHERE collection = ?", [.int(id)], { $0.int(0) }).first ?? 0
            try insertRows(id, from: next, rows, now: nowMs())
            return Int(try db.query("SELECT COUNT(*) FROM clips WHERE collection = ?", [.int(id)], { $0.int(0) }).first ?? 0)
        }
    }

    /// Whether `restore` would leave this clip out: it's here already, or can't be used.
    func wouldSkip(_ saved: SavedClip) -> Bool {
        guard let clip = saved.newClip else { return true }
        return (try? db.query("SELECT id FROM clips WHERE hash = ?", [.int(hash(clip))], { $0.int(0) }))?.isEmpty == false
    }

    /// Adds clips and collections from another Drawer's export, all or none, with their times and
    /// pins. A clip that's here already isn't added again (it stays pinned if either was), and
    /// neither is a collection with the same name and time.
    func restore(_ clips: [SavedClip], collections new: [SavedCollection]) throws -> (added: Int, already: Int) {
        let now = nowMs()
        let here = collections()
        return try db.transaction {
            var added = 0, already = 0
            for saved in clips {
                guard let clip = saved.newClip else { already += 1; continue }
                let hash = hash(clip), used = min(saved.used, now)
                if let id = try db.query("SELECT id FROM clips WHERE hash = ?", [.int(hash)], { $0.int(0) }).first {
                    try db.run("UPDATE clips SET used = MAX(used, ?), pinned = MAX(pinned, ?) WHERE id = ?",
                               [.int(used), .int(saved.pinned ? 1 : 0), .int(id)])
                    already += 1
                    continue
                }
                let id = try add(clip, now: used).id
                try db.run("UPDATE clips SET created = ?, uses = ?, pinned = ? WHERE id = ?",
                           [.int(min(saved.created, used)), .int(max(saved.uses ?? 0, 0)), .int(saved.pinned ? 1 : 0), .int(id)])
                added += 1
            }
            for c in new {
                let rows = c.rows.compactMap(\.newClip)
                if rows.isEmpty || here.contains(where: { $0.name == c.name && $0.created == c.created }) {
                    already += c.rows.count
                    continue
                }
                try db.run("INSERT INTO collections (name, created) VALUES (?, ?)", [.blob(seal(Data(c.name.utf8))), .int(min(c.created, now))])
                try insertRows(db.lastInsertID, from: 0, rows, now: min(c.created, now))
                added += rows.count
                already += c.rows.count - rows.count
            }
            return (added, already)
        }
    }

    /// Every collection, newest first.
    func collections() -> [Collection] {
        (try? db.query("""
            SELECT c.id, c.name, c.created, (SELECT COUNT(*) FROM clips WHERE collection = c.id)
            FROM collections c ORDER BY c.created DESC, c.id DESC
            """, [], { row in
                Collection(id: row.int(0), name: unseal(row.blob(1)).map { String(decoding: $0, as: UTF8.self) } ?? "",
                           created: row.int(2), rows: Int(row.int(3)))
            })) ?? []
    }

    func deleteCollection(_ id: Int64) {
        _ = try? db.run("DELETE FROM clips WHERE collection = ?", [.int(id)])
        _ = try? db.run("DELETE FROM collections WHERE id = ?", [.int(id)])
        forgetDeleted()
    }

    /// Moves a collection's row `by` places (−1 up, 1 down), swapping with the row there.
    @discardableResult
    func moveInCollection(_ clipID: Int64, by: Int64) -> Bool {
        guard let (collection, position) = (try? db.query(
                  "SELECT collection, position FROM clips WHERE id = ? AND collection IS NOT NULL", [.int(clipID)],
                  { ($0.int(0), $0.int(1)) }))?.first,
              let other = (try? db.query("SELECT id FROM clips WHERE collection = ? AND position = ?",
                                         [.int(collection), .int(position + by)], { $0.int(0) }))?.first
        else { return false }
        do {
            try db.transaction {
                try db.run("UPDATE clips SET position = ? WHERE id = ?", [.int(position + by), .int(clipID)])
                try db.run("UPDATE clips SET position = ? WHERE id = ?", [.int(position), .int(other)])
            }
            return true
        } catch {
            return false
        }
    }
}

enum ClipStoreError: LocalizedError {
    case message(String)
    var errorDescription: String? {
        switch self { case .message(let m): m }
    }
}

// MARK: - A small SQLite wrapper

/// Just what `ClipStore` needs from SQLite: statements with bound values, rows read by column.
final class SQLite {
    enum Value {
        case int(Int64)
        case blob(Data?)
    }

    struct Row {
        fileprivate let stmt: OpaquePointer
        func int(_ i: Int32) -> Int64 { sqlite3_column_int64(stmt, i) }
        func isNull(_ i: Int32) -> Bool { sqlite3_column_type(stmt, i) == SQLITE_NULL }
        func blob(_ i: Int32) -> Data? {
            guard !isNull(i), let bytes = sqlite3_column_blob(stmt, i) else { return isNull(i) ? nil : Data() }
            return Data(bytes: bytes, count: Int(sqlite3_column_bytes(stmt, i)))
        }
    }

    private var handle: OpaquePointer?

    init(path: String) throws {
        guard sqlite3_open_v2(path, &handle, SQLITE_OPEN_READWRITE | SQLITE_OPEN_CREATE | SQLITE_OPEN_FULLMUTEX, nil) == SQLITE_OK else {
            let message = handle.map { String(cString: sqlite3_errmsg($0)) } ?? "unknown error"
            sqlite3_close(handle)
            throw ClipStoreError.message("Couldn't open the history: \(message)")
        }
    }

    deinit { close() }

    func close() {
        if let handle { sqlite3_close_v2(handle) }
        handle = nil
    }

    var lastInsertID: Int64 { sqlite3_last_insert_rowid(handle) }

    private var error: ClipStoreError {
        .message(String(cString: sqlite3_errmsg(handle)))
    }

    func exec(_ sql: String) throws {
        guard sqlite3_exec(handle, sql, nil, nil, nil) == SQLITE_OK else { throw error }
    }

    private func prepare(_ sql: String, _ values: [Value]) throws -> OpaquePointer {
        var stmt: OpaquePointer?
        guard sqlite3_prepare_v2(handle, sql, -1, &stmt, nil) == SQLITE_OK, let stmt else { throw error }
        let transient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)
        for (i, value) in values.enumerated() {
            let at = Int32(i + 1)
            switch value {
            case .int(let n): sqlite3_bind_int64(stmt, at, n)
            case .blob(nil): sqlite3_bind_null(stmt, at)
            case .blob(let data?):
                _ = data.withUnsafeBytes { sqlite3_bind_blob(stmt, at, $0.baseAddress, Int32($0.count), transient) }
            }
        }
        return stmt
    }

    /// Runs a statement that returns no rows; how many rows it changed.
    @discardableResult
    func run(_ sql: String, _ values: [Value] = []) throws -> Int {
        let stmt = try prepare(sql, values)
        defer { sqlite3_finalize(stmt) }
        guard sqlite3_step(stmt) == SQLITE_DONE else { throw error }
        return Int(sqlite3_changes(handle))
    }

    func query<T>(_ sql: String, _ read: (Row) throws -> T) throws -> [T] {
        try query(sql, [], read)
    }

    func query<T>(_ sql: String, _ values: [Value], _ read: (Row) throws -> T) throws -> [T] {
        let stmt = try prepare(sql, values)
        defer { sqlite3_finalize(stmt) }
        var out: [T] = []
        while true {
            let step = sqlite3_step(stmt)
            if step == SQLITE_DONE { break }
            guard step == SQLITE_ROW else { throw error }
            out.append(try read(Row(stmt: stmt)))
        }
        return out
    }

    func transaction<T>(_ body: () throws -> T) throws -> T {
        try exec("BEGIN IMMEDIATE")
        do {
            let result = try body()
            try exec("COMMIT")
            return result
        } catch {
            try? exec("ROLLBACK")
            throw error
        }
    }
}
