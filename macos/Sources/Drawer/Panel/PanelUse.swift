import Foundation

/// What was chosen in Drawer's panel, how much and when last, so that it comes first. Kept in
/// `~/Library/Application Support/Drawer/panel.json`. What was typed isn't kept, and nothing of
/// this is exported or synced.
@MainActor
final class PanelUse {
    struct Entry: Codable, Equatable {
        /// Each time counts 1, and half as much every two weeks.
        var count: Double
        /// Unix time.
        var last: Double
    }

    private static let most = 200
    private static let half: Double = 14 * 24 * 3600
    private(set) var entries: [String: Entry]
    private let file: URL?

    static var defaultFile: URL? {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?.appendingPathComponent("Drawer/panel.json")
    }

    /// `file`: nil keeps nothing (the harness). `before`: the features used last when there's no file
    /// yet, newest first, as versions up to 1.5.1 kept them.
    init(file: URL? = nil, before: [String] = []) {
        self.file = file
        if let file, let data = try? Data(contentsOf: file), let saved = try? JSONDecoder().decode([String: Entry].self, from: data) {
            entries = saved
        } else {
            let now = Date().timeIntervalSince1970
            entries = Dictionary(before.enumerated().map { ($1, Entry(count: 1, last: now - Double($0))) }, uniquingKeysWith: { a, _ in a })
        }
    }

    /// Newest first.
    var recent: [String] { entries.sorted { ($0.value.last, $1.key) > ($1.value.last, $0.key) }.map(\.key) }

    /// How much `id` is used; 0 for never.
    func weight(_ id: String, now: Date = Date()) -> Double {
        guard let entry = entries[id] else { return 0 }
        return entry.count * pow(0.5, max(0, now.timeIntervalSince1970 - entry.last) / Self.half)
    }

    /// The weight of everything used.
    var weights: [String: Double] {
        let now = Date()
        return Dictionary(uniqueKeysWithValues: entries.keys.map { ($0, weight($0, now: now)) })
    }

    func note(_ id: String, now: Date = Date()) {
        entries[id] = Entry(count: weight(id, now: now) + 1, last: now.timeIntervalSince1970)
        for old in recent.dropFirst(Self.most) { entries[old] = nil }
        save()
    }

    func forget() {
        entries = [:]
        save()
    }

    private func save() {
        guard let file, let data = try? JSONEncoder().encode(entries) else { return }
        try? FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? data.write(to: file, options: .atomic)
    }
}
