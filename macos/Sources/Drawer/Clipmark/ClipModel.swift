import Foundation

/// What Clipmark keeps: clips of text, images or files, and what a piece of text looks like
/// (a link, an email address, a color…), for icons and `type:` filters.
/// A port of the Windows app's `clipmark/src/model.rs`.
enum ClipKind: Int, Sendable {
    case text = 0, image = 1, files = 2
}

/// One clip in the history (without its image, which is loaded when needed).
struct Clip: Identifiable, Equatable, Sendable {
    var id: Int64
    var kind: ClipKind
    /// The text; for files, their paths, one per line; for images, empty, or for a table row
    /// split by Cropmark, the row's text (columns separated by tabs).
    var text: String
    /// Image size in pixels (0 × 0 for text and files).
    var width: Int = 0
    var height: Int = 0
    /// The app it was copied from, by name (may be empty).
    var source: String = ""
    /// Unix time in milliseconds: first copied, and last copied or pasted.
    var created: Int64 = 0
    var used: Int64 = 0
    var uses: Int64 = 0
    var pinned = false
    /// The text came with formatting (HTML or RTF), which Return pastes and ⇧Return leaves out.
    var formatted = false
    /// The collection it belongs to (rows split by Cropmark), if any, and its place in it.
    var collection: Int64?
    var position: Int64 = 0

    var files: [URL] {
        guard kind == .files else { return [] }
        return text.split(separator: "\n").filter { !$0.isEmpty }.map { URL(fileURLWithPath: String($0)) }
    }

    /// Whether there's text to paste or edit (a table row's image has its row's).
    var hasText: Bool { !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

    var textKind: TextKind {
        kind == .text ? TextKind.of(text) : .plain
    }

    /// The first non-blank line, trimmed and cut to `max` characters (with "…").
    func title(_ max: Int) -> String {
        switch kind {
        case .image where text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty:
            return "Image, \(width) × \(height)"
        case .image, .text:
            return oneLine(text, max)
        case .files:
            let files = self.files
            let first = files.first?.lastPathComponent ?? ""
            return files.count <= 1 ? first : "\(first) and \(files.count - 1) more"
        }
    }
}

/// The first non-blank line of `text`, trimmed and cut to `max` characters (with "…"); tabs
/// (between a row's columns) read as " · ".
func oneLine(_ text: String, _ max: Int) -> String {
    let line = text.split(whereSeparator: \.isNewline).map { $0.trimmingCharacters(in: .whitespaces) }
        .first { !$0.isEmpty } ?? ""
    let joined = line.split(separator: "\t").map { $0.trimmingCharacters(in: .whitespaces) }
        .filter { !$0.isEmpty }.joined(separator: " · ")
    if joined.count > max {
        return String(joined.prefix(Swift.max(max - 1, 0))).trimmingCharacters(in: .whitespaces) + "…"
    }
    return joined.isEmpty ? "(blank)" : joined
}

/// A clip about to be added.
struct NewClip: Equatable, Sendable {
    var kind: ClipKind
    var text: String
    /// PNG bytes for an image, and a small PNG for the list.
    var imagePNG: Data?
    var thumbPNG: Data?
    var width = 0
    var height = 0
    var source = ""
    /// The text's formatted versions, as the app offered them.
    var html: Data?
    var rtf: Data?

    static func text(_ text: String, source: String = "") -> NewClip {
        NewClip(kind: .text, text: text, source: source)
    }

    static func files(_ files: [URL], source: String = "") -> NewClip {
        NewClip(kind: .files, text: files.map(\.path).joined(separator: "\n"), source: source)
    }

    /// The same text with its formatted versions.
    func withFormatting(html: Data?, rtf: Data?) -> NewClip {
        var copy = self
        copy.html = html?.isEmpty == false ? html : nil
        copy.rtf = rtf?.isEmpty == false ? rtf : nil
        return copy
    }

    /// What identifies the content: the same content copied again has the same hash (see
    /// `ClipStore.hash`), so it moves to the top instead of being added twice. Formatting and the
    /// source don't count.
    var hashInput: Data {
        var data = Data([UInt8(kind.rawValue)])
        switch kind {
        case .image: data.append(imagePNG ?? Data())
        default: data.append(Data(text.utf8))
        }
        return data
    }
}

/// What a piece of text looks like, for its icon and `type:` filters.
enum TextKind: Equatable {
    case plain, link, email
    /// A `#rrggbb` (or `#rgb`) color, with its value.
    case color(UInt8, UInt8, UInt8)
    /// A path to a file or folder.
    case path

    static func of(_ text: String) -> TextKind {
        let t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if t.isEmpty || t.contains(where: \.isNewline) { return .plain }
        if let rgb = parseHexColor(t) { return .color(rgb.0, rgb.1, rgb.2) }
        let lower = t.lowercased()
        if !t.contains(where: \.isWhitespace) {
            if ["http://", "https://", "ftp://", "mailto:", "www."].contains(where: lower.hasPrefix) { return .link }
            let parts = t.split(separator: "@", maxSplits: 1, omittingEmptySubsequences: false)
            if parts.count == 2, !parts[0].isEmpty, parts[1].contains("."), !parts[1].hasPrefix("."),
               !parts[1].hasSuffix("."), !parts[1].contains("@") {
                return .email
            }
        }
        // Mac paths: absolute, or from home.
        if (t.hasPrefix("/") && t.count > 1 && !t.hasPrefix("//")) || t.hasPrefix("~/") { return .path }
        return .plain
    }

    /// The name used by `type:` filters.
    var filterName: String {
        switch self {
        case .plain: "text"
        case .link: "link"
        case .email: "email"
        case .color: "color"
        case .path: "path"
        }
    }

    private static func parseHexColor(_ t: String) -> (UInt8, UInt8, UInt8)? {
        guard t.hasPrefix("#") else { return nil }
        let hex = Array(t.dropFirst())
        guard hex.allSatisfy({ $0.isASCII && $0.isHexDigit }) else { return nil }
        func v(_ s: ArraySlice<Character>) -> UInt8? { UInt8(String(s), radix: 16) }
        switch hex.count {
        case 6:
            guard let r = v(hex[0..<2]), let g = v(hex[2..<4]), let b = v(hex[4..<6]) else { return nil }
            return (r, g, b)
        case 3:
            guard let r = v(hex[0..<1]), let g = v(hex[1..<2]), let b = v(hex[2..<3]) else { return nil }
            return (r * 17, g * 17, b * 17)
        default:
            return nil
        }
    }
}

/// "just now", "5 min", "3 h", "yesterday", "4 days", or weeks for older ones.
func clipAge(now: Int64, then: Int64) -> String {
    let s = max(now - then, 0) / 1000
    switch s {
    case 0...59: return "just now"
    case 60...3599: return "\(s / 60) min"
    case 3600...86_399: return "\(s / 3600) h"
    case 86_400...172_799: return "yesterday"
    case _ where s < 30 * 86_400: return "\(s / 86_400) days"
    default: return "\(s / (7 * 86_400)) weeks"
    }
}

func nowMs() -> Int64 {
    Int64(Date().timeIntervalSince1970 * 1000)
}
