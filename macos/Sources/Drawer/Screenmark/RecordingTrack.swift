import AppKit

/// What the pointer did during a recording, kept beside the video (`<name>.track.json`) when
/// it's to be polished: where it was, what it looked like, the clicks, and the shortcuts
/// pressed. Times are milliseconds into the video; places are pixels in it, from the top left.
/// The file is the same as on Windows, so a recording can be polished on either.
struct RecordingTrack: Codable, Equatable, Sendable {
    var version = 1
    /// The video's size.
    var width: Int
    var height: Int
    /// The screen's scale: the pointer was drawn this much bigger than at 100%.
    var scale: Double
    var shapes: [Shape] = []
    var moves: [Move] = []
    var clicks: [Click] = []
    var keys: [Keys] = []

    /// A pointer shape: an arrow, a hand, a text cursor.
    struct Shape: Codable, Equatable, Sendable {
        /// As a PNG, in hexadecimal.
        var png: String
        /// The point that clicks, in the PNG's pixels: x, y.
        var hotspot: [Double]
        /// How wide it was in the video, in pixels (the PNG may be sharper).
        var width: Double
    }

    /// The pointer at one moment. `shape`: its number, or -1 when it's hidden.
    struct Move: Equatable, Sendable { var time, x, y: Double; var shape: Int }
    /// A mouse button going down, and when it was let go.
    struct Click: Equatable, Sendable { var time, x, y, up: Double }
    /// A shortcut's keys ("⌘C", or "Ctrl+C" from Windows).
    struct Keys: Equatable, Sendable { var time: Double; var keys: String }

    static func file(beside video: URL) -> URL {
        video.deletingPathExtension().appendingPathExtension("track.json")
    }

    static func load(beside video: URL) -> RecordingTrack? {
        guard let data = try? Data(contentsOf: file(beside: video)),
              let track = try? JSONDecoder().decode(RecordingTrack.self, from: data),
              track.version == 1, track.width > 0, track.height > 0 else { return nil }
        return track
    }

    func save(beside video: URL) throws {
        try JSONEncoder().encode(self).write(to: Self.file(beside: video), options: .atomic)
    }

    /// Adds where the pointer is, unless it hasn't moved: then only its last moment there is
    /// kept, so a still pointer doesn't fill the file and doesn't drift either.
    mutating func moved(_ m: Move) {
        func same(_ a: Move) -> Bool { a.x == m.x && a.y == m.y && a.shape == m.shape }
        let n = moves.count
        if n >= 2, same(moves[n - 1]), same(moves[n - 2]) {
            moves[n - 1].time = m.time
        } else {
            moves.append(m)
        }
    }

    static func hex(_ data: Data) -> String {
        data.map { String(format: "%02x", $0) }.joined()
    }

    static func data(hex: String) -> Data? {
        let digits = hex.utf8.map { Character(UnicodeScalar($0)).hexDigitValue }
        guard digits.count.isMultiple(of: 2), !digits.contains(nil) else { return nil }
        return Data(stride(from: 0, to: digits.count, by: 2).map { UInt8(digits[$0]! << 4 | digits[$0 + 1]!) })
    }
}

/// Moves, clicks and keys are lists in the file ([time, x, y, …]): there are thousands.
private func tenth(_ v: Double) -> Double { (v * 10).rounded() / 10 }

extension RecordingTrack.Move: Codable {
    init(from decoder: Decoder) throws {
        var c = try decoder.unkeyedContainer()
        self.init(time: try c.decode(Double.self), x: try c.decode(Double.self), y: try c.decode(Double.self), shape: try c.decode(Int.self))
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.unkeyedContainer()
        for v in [time, x, y] { try c.encode(tenth(v)) }
        try c.encode(shape)
    }
}

extension RecordingTrack.Click: Codable {
    init(from decoder: Decoder) throws {
        var c = try decoder.unkeyedContainer()
        self.init(time: try c.decode(Double.self), x: try c.decode(Double.self), y: try c.decode(Double.self), up: try c.decode(Double.self))
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.unkeyedContainer()
        for v in [time, x, y, up] { try c.encode(tenth(v)) }
    }
}

extension RecordingTrack.Keys: Codable {
    init(from decoder: Decoder) throws {
        var c = try decoder.unkeyedContainer()
        self.init(time: try c.decode(Double.self), keys: try c.decode(String.self))
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.unkeyedContainer()
        try c.encode(tenth(time))
        try c.encode(keys)
    }
}
