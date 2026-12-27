import Foundation

/// Any JSON, for what this version doesn't know and has to keep.
enum JSONValue: Codable, Equatable, Sendable {
    case null, bool(Bool), int(Int), double(Double), string(String), array([JSONValue]), object([String: JSONValue])

    init(from decoder: Decoder) throws {
        let c = try decoder.singleValueContainer()
        if c.decodeNil() { self = .null }
        else if let v = try? c.decode(Bool.self) { self = .bool(v) }
        else if let v = try? c.decode(Int.self) { self = .int(v) }
        else if let v = try? c.decode(Double.self) { self = .double(v) }
        else if let v = try? c.decode(String.self) { self = .string(v) }
        else if let v = try? c.decode([JSONValue].self) { self = .array(v) }
        else { self = .object(try c.decode([String: JSONValue].self)) }
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .null: try c.encodeNil()
        case .bool(let v): try c.encode(v)
        case .int(let v): try c.encode(v)
        case .double(let v): try c.encode(v)
        case .string(let v): try c.encode(v)
        case .array(let v): try c.encode(v)
        case .object(let v): try c.encode(v)
        }
    }

    /// `value` as JSON; `.null` if it can't be.
    init(_ value: some Encodable) {
        self = (try? JSONEncoder().encode([value])).flatMap { try? JSONDecoder().decode([JSONValue].self, from: $0) }?.first ?? .null
    }

    /// Read as `type`, or nil.
    func read<T: Decodable>(_ type: T.Type = T.self) -> T? {
        (try? JSONEncoder().encode([self])).flatMap { try? JSONDecoder().decode([T].self, from: $0) }?.first
    }

    subscript(name: String) -> JSONValue? { asObject?[name] }
    var asObject: [String: JSONValue]? { if case .object(let v) = self { v } else { nil } }
    var asArray: [JSONValue]? { if case .array(let v) = self { v } else { nil } }
    var asString: String? { if case .string(let v) = self { v } else { nil } }
    var asBool: Bool? { if case .bool(let v) = self { v } else { nil } }
    var asInt: Int? { if case .int(let v) = self { v } else { nil } }
}

// What's synced: groups, snippets and settings, each an item with the time of its last change.
// Every device writes only its own file, holding all it knows, and reads the others'; the newest
// change of each item wins, so the order the files are read in doesn't matter. A port of the
// Windows app's `sync/doc.rs`; the format is in `docs/modules/sync.md`.

/// An item's fields. Ones this version doesn't know are kept, so an older Drawer doesn't lose
/// what a newer one wrote.
typealias SyncFields = [String: JSONValue]

/// When something was changed, in Unix milliseconds, and by which device. The later one wins;
/// at the same time, the higher device id, so that every device picks the same.
struct SyncStamp: Codable, Comparable, Sendable {
    var at: UInt64 = 0
    var by = ""

    static func < (a: SyncStamp, b: SyncStamp) -> Bool { (a.at, a.by) < (b.at, b.by) }
}

/// A group, a snippet or a setting.
struct SyncItem<Value: Codable & Equatable & Sendable>: Codable, Equatable, Sendable {
    var stamp: SyncStamp
    /// It's gone. A deleted item stays in the file, or a device that was off would bring it back.
    var deleted = false
    /// Missing for a deleted snippet, so its text doesn't stay in Drive. A deleted group keeps
    /// its name, for a snippet another device put in it at the same time.
    var value: Value?

    private enum Key: String, CodingKey { case at, by, deleted, value }

    init(stamp: SyncStamp, deleted: Bool = false, value: Value?) {
        self.stamp = stamp
        self.deleted = deleted
        self.value = value
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        stamp = SyncStamp(at: try c.decode(UInt64.self, forKey: .at), by: try c.decode(String.self, forKey: .by))
        deleted = try c.decodeIfPresent(Bool.self, forKey: .deleted) ?? false
        value = try c.decodeIfPresent(Value.self, forKey: .value)
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        try c.encode(stamp.at, forKey: .at)
        try c.encode(stamp.by, forKey: .by)
        if deleted { try c.encode(true, forKey: .deleted) }
        try c.encodeIfPresent(value, forKey: .value)
    }
}

struct SyncDoc: Codable, Equatable, Sendable {
    var groups: [String: SyncItem<SyncFields>] = [:]
    var snippets: [String: SyncItem<SyncFields>] = [:]
    var settings: [String: SyncItem<JSONValue>] = [:]

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        groups = try c.decodeIfPresent([String: SyncItem<SyncFields>].self, forKey: .groups) ?? [:]
        snippets = try c.decodeIfPresent([String: SyncItem<SyncFields>].self, forKey: .snippets) ?? [:]
        settings = try c.decodeIfPresent([String: SyncItem<JSONValue>].self, forKey: .settings) ?? [:]
    }

    private static func takeNewer<T>(_ into: inout [String: SyncItem<T>], _ from: [String: SyncItem<T>]) -> Bool {
        var changed = false
        for (id, item) in from where into[id].map({ item.stamp > $0.stamp }) ?? true {
            into[id] = item
            changed = true
        }
        return changed
    }

    /// Takes what's newer in `other`. True: something was.
    mutating func merge(_ other: SyncDoc) -> Bool {
        let g = Self.takeNewer(&groups, other.groups)
        let s = Self.takeNewer(&snippets, other.snippets)
        return Self.takeNewer(&settings, other.settings) || g || s
    }

    fileprivate var latest: UInt64? {
        [groups.values.map(\.stamp.at).max(), snippets.values.map(\.stamp.at).max(), settings.values.map(\.stamp.at).max()].compactMap { $0 }.max()
    }

    /// The time for a change made now: after every change known here, even when this device's
    /// clock is behind the one that made it.
    func nextTime(_ now: UInt64) -> UInt64 { max(now, latest.map { $0 + 1 } ?? 0) }

    var isEmpty: Bool { groups.isEmpty && snippets.isEmpty && settings.isEmpty }
}

/// A device, as the others show it.
struct SyncDevice: Codable, Equatable, Sendable {
    var id = ""
    /// The computer's name.
    var name = ""
    /// `windows` or `mac`.
    var platform = ""

    init(id: String = "", name: String = "", platform: String = "") {
        self.id = id
        self.name = name
        self.platform = platform
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
        platform = try c.decodeIfPresent(String.self, forKey: .platform) ?? ""
    }
}

/// One device's file.
struct SyncFile: Codable, Equatable, Sendable {
    static let formatName = "drawer-sync"
    static let currentVersion = 1
    /// The largest time a file may have: what a JSON number holds exactly everywhere.
    private static let latest: UInt64 = 1 << 53

    var device: SyncDevice
    /// When it was written, in Unix milliseconds.
    var synced: UInt64
    /// The device was disconnected. Its file stays, as it may have changes nobody has read yet,
    /// but it's no longer one of the person's devices.
    var left = false
    var doc: SyncDoc

    /// Why a file can't be read: damaged (or not one of these), or from a newer Drawer, with
    /// changes this one would lose.
    enum Unreadable: Error { case damaged, newer }

    private enum Key: String, CodingKey { case format, version, device, synced, left }

    init(device: SyncDevice, synced: UInt64, doc: SyncDoc) {
        self.device = device
        self.synced = synced
        self.doc = doc
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: Key.self)
        device = try c.decode(SyncDevice.self, forKey: .device)
        synced = try c.decode(UInt64.self, forKey: .synced)
        left = try c.decodeIfPresent(Bool.self, forKey: .left) ?? false
        doc = try SyncDoc(from: decoder)
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: Key.self)
        try c.encode(Self.formatName, forKey: .format)
        try c.encode(Self.currentVersion, forKey: .version)
        try c.encode(device, forKey: .device)
        try c.encode(synced, forKey: .synced)
        if left { try c.encode(true, forKey: .left) }
        try doc.encode(to: encoder)
    }

    func encoded() throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        return try encoder.encode(self)
    }

    static func decode(_ data: Data) throws -> SyncFile {
        struct Header: Decodable { var format: String; var version: Int }
        guard let header = try? JSONDecoder().decode(Header.self, from: data), header.format == formatName else { throw Unreadable.damaged }
        guard header.version <= currentVersion else { throw Unreadable.newer }
        // A time past the end would leave no later one for the next change.
        guard let file = try? JSONDecoder().decode(SyncFile.self, from: data), (file.doc.latest ?? 0) < latest else { throw Unreadable.damaged }
        return file
    }
}
