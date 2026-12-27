import Foundation

/// The copies kept before sync changes anything here (Settings › Sync › Earlier Versions), one
/// file each, named by its time. The rules are the Windows app's (`sync/backup.rs`).
struct SyncCopies {
    var folder: URL

    struct Copy: Codable, Equatable {
        /// Unix milliseconds.
        var at: UInt64
        /// What came next: "Before Desk PC changed 2 snippets."
        var why: String
        var snippets: SnippetLibrary
        var settings: [String: JSONValue]

        var local: SyncLocal { SyncLocal(library: snippets, settings: settings) }
    }

    private static let hour: UInt64 = 60 * 60 * 1000
    /// Copies are kept this long.
    private static let keep = 30 * 24 * hour
    /// Every copy of the last two days is kept; before that, the first of each hour.
    private static let keepAll = 48 * hour

    /// Keeps what's here now, and deletes the copies that are too old. An error means there's no
    /// copy, so sync mustn't change anything.
    func add(_ local: SyncLocal, why: String, now: UInt64) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var at = now
        while FileManager.default.fileExists(atPath: url(at).path) { at += 1 }
        let copy = Copy(at: at, why: why, snippets: local.library, settings: local.settings)
        try JSONEncoder().encode(copy).write(to: url(at), options: .atomic)
        for old in Self.tooOld(times, now: now) { try? FileManager.default.removeItem(at: url(old)) }
    }

    /// The copies there are, newest first. One that can't be read is left out.
    var all: [Copy] {
        times.reversed().compactMap { at in (try? Data(contentsOf: url(at))).flatMap { try? JSONDecoder().decode(Copy.self, from: $0) } }
    }

    private func url(_ at: UInt64) -> URL { folder.appendingPathComponent("\(at).json") }

    /// Oldest first. Only files with a name of ours count, so no other is ever deleted.
    private var times: [UInt64] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.compactMap { $0.hasSuffix(".json") ? UInt64($0.dropLast(5)) : nil }.sorted()
    }

    /// Which of `times` (oldest first) to delete.
    static func tooOld(_ times: [UInt64], now: UInt64) -> [UInt64] {
        var hours: Set<UInt64> = []
        return times.filter { at in
            let age = now > at ? now - at : 0
            return age > keep || (age > keepAll && !hours.insert(at / hour).inserted)
        }
    }
}
