import CommonCrypto
import CryptoKit
import Foundation

/// The parts of a transfer file, as the person picks them.
struct TransferParts: OptionSet, Sendable {
    let rawValue: Int
    static let settings = TransferParts(rawValue: 1)
    static let snippets = TransferParts(rawValue: 2)
    /// Clipmark's pinned clips and collections.
    static let kept = TransferParts(rawValue: 4)
    /// The rest of Clipmark's history.
    static let history = TransferParts(rawValue: 8)

    /// What was copied may be private, so a file holding any of it always gets a password.
    var needsPassword: Bool { !isDisjoint(with: [.kept, .history]) }
}

/// A `.drawer` file: what Drawer's Export writes and Import reads, to move to another device.
/// JSON, or the same JSON sealed with a password (see `seal`). The format is described in
/// `docs/modules/transfer.md`; the names in it are shared with the Windows app.
struct TransferFile: Codable, Sendable {
    static let fileExtension = "drawer"
    static let formatName = "drawer-export"
    static let currentVersion = 1

    var format = Self.formatName
    var version = Self.currentVersion
    var platform = "mac"
    /// When it was made, in Unix milliseconds.
    var exported: Int64
    var settings: Settings?
    /// The same as `snippets.json`.
    var snippets: SnippetLibrary?
    /// Clips of the history, pinned or not.
    var clips: [SavedClip]?
    var collections: [SavedCollection]?

    /// Choices are kept by name and checked when they're applied, so a value this version
    /// doesn't know is left out rather than making the file unreadable.
    struct Settings: Codable, Equatable, Sendable {
        var appearance: String?
        var accent: String?
        /// Which tools are on, by name.
        var tools: [String: Bool]?
        var afterCapture: String?
        var playSound: Bool?
        var closeEditorAfterCopy: Bool?
        var defaultTool: String?
        var annotationSize: String?
        var rowsIntoCollection: Bool?
        var maxClips: Int?
        var maxImageMB: Int?
        var hideFromCapture: Bool?
        var rowsAs: String?
        var fuzzySearch: Bool?
        /// Whether Drawer's panel finds files.
        var panelFiles: Bool?
        /// Whether it lists snippets and clips.
        var panelSnippets: Bool?
        var panelClips: Bool?
        /// Where Drawer's panel searches the web.
        var webSearch: String?
        var expand: String?
        /// What only makes sense on another Mac.
        var mac: Mac?
    }

    struct Mac: Codable, Equatable, Sendable {
        var shortcuts: [String: Shortcut]?
        /// The commands there were, so one without a shortcut can be told from one added since.
        var commands: [String]?
        /// With `~` for the home folder.
        var saveFolder: String?
        var ignoredApps: [String]?
        var excludedApps: [String]?
        var tilemarkCycles: Bool?
        /// Whether Text actions are on (their shortcuts are with the others).
        var textActions: Bool?
        var screenmark: Screenmark?
    }

    /// Screenmark's settings.
    struct Screenmark: Codable, Equatable, Sendable {
        var fps: Int?
        var computerSound: Bool?
        var microphone: Bool?
        var camera: Bool?
        var pointer: Bool?
        var clicks: Bool?
        var keys: Bool?
        var polish: Bool?
        var countdown: Int?
        /// With `~` for the home folder.
        var saveFolder: String?
    }

    // MARK: - What's in it

    func clipCount(pinned: Bool) -> Int { clips?.count { $0.pinned == pinned } ?? 0 }

    var parts: TransferParts {
        var parts: TransferParts = []
        if settings != nil { parts.insert(.settings) }
        if snippets?.all.isEmpty == false { parts.insert(.snippets) }
        if clipCount(pinned: true) > 0 || collections?.isEmpty == false { parts.insert(.kept) }
        if clipCount(pinned: false) > 0 { parts.insert(.history) }
        return parts
    }

    // MARK: - Reading and writing

    enum Failure: LocalizedError, Equatable {
        case notDrawer, newer, wrongPassword, needsPassword, cantSeal

        var errorDescription: String? {
            switch self {
            case .notDrawer: "This isn't a file exported from Drawer, or it's damaged."
            case .newer: "This file is from a newer Drawer. Update Drawer here, then import it again."
            case .wrongPassword: "That password doesn't open this file."
            case .needsPassword: "This file needs its password."
            case .cantSeal: "Couldn't lock the file with the password."
            }
        }
    }

    func encoded(password: String?) throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys, .withoutEscapingSlashes]
        let json = try encoder.encode(self)
        guard let password, !password.isEmpty else { return json }
        return try Self.seal(json, password: password)
    }

    static func decode(_ data: Data, password: String? = nil) throws -> TransferFile {
        var json = data
        if isSealed(data) {
            guard let password else { throw Failure.needsPassword }
            json = try open(data, password: password)
        }
        struct Header: Decodable { var format: String; var version: Int }
        guard let header = try? JSONDecoder().decode(Header.self, from: json), header.format == formatName else { throw Failure.notDrawer }
        guard header.version <= currentVersion else { throw Failure.newer }
        guard let file = try? JSONDecoder().decode(TransferFile.self, from: json) else { throw Failure.notDrawer }
        return file
    }

    // MARK: - The password

    // A sealed file is a header, then the JSON sealed with AES-256-GCM:
    //   "DRAWERX1" · PBKDF2 rounds (4 bytes, big-endian) · salt (16) · nonce (12) · ciphertext · tag (16)
    // The key is PBKDF2-HMAC-SHA256 of the password (UTF-8, NFC). The header is authenticated too.
    private static let magic = Data("DRAWERX1".utf8)
    private static let headerLength = 28
    private static let rounds: UInt32 = 600_000

    static func isSealed(_ data: Data) -> Bool { data.starts(with: magic) }

    private static func seal(_ json: Data, password: String) throws -> Data {
        var salt = Data(count: 16)
        let status = salt.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 16, $0.baseAddress!) }
        guard status == errSecSuccess else { throw Failure.cantSeal }
        var header = magic
        withUnsafeBytes(of: rounds.bigEndian) { header.append(contentsOf: $0) }
        header.append(salt)
        guard let key = key(password, salt: salt, rounds: rounds),
              let sealed = try AES.GCM.seal(json, using: key, authenticating: header).combined else { throw Failure.cantSeal }
        return header + sealed
    }

    private static func open(_ data: Data, password: String) throws -> Data {
        let data = Data(data) // indices from 0
        guard data.count > headerLength + 28 else { throw Failure.notDrawer }
        let header = data.prefix(headerLength)
        let rounds = header[8..<12].reduce(UInt32(0)) { $0 << 8 | UInt32($1) }
        // A made-up number of rounds could otherwise keep the Mac busy for hours.
        guard (1...10_000_000).contains(rounds), let key = key(password, salt: Data(header[12..<28]), rounds: rounds),
              let box = try? AES.GCM.SealedBox(combined: data.dropFirst(headerLength)) else { throw Failure.notDrawer }
        guard let json = try? AES.GCM.open(box, using: key, authenticating: header) else { throw Failure.wrongPassword }
        return json
    }

    private static func key(_ password: String, salt: Data, rounds: UInt32) -> SymmetricKey? {
        let bytes = Array(password.precomposedStringWithCanonicalMapping.utf8CString)
        let saltBytes = [UInt8](salt)
        var key = [UInt8](repeating: 0, count: 32)
        let status = CCKeyDerivationPBKDF(CCPBKDFAlgorithm(kCCPBKDF2), bytes, bytes.count - 1, saltBytes, saltBytes.count,
                                          CCPseudoRandomAlgorithm(kCCPRFHmacAlgSHA256), rounds, &key, key.count)
        return status == kCCSuccess ? SymmetricKey(data: key) : nil
    }
}

/// A clip in a transfer file. Copied files aren't in one: they're only paths, to files the
/// other device doesn't have.
struct SavedClip: Codable, Equatable, Sendable {
    /// "text" or "image".
    var kind: String
    var text: String
    /// PNG, in base64 (as `Data` is written in JSON), like the thumbnail.
    var image: Data?
    var thumb: Data?
    /// Plain HTML, without the header Windows' clipboard puts before it.
    var html: Data?
    var rtf: Data?
    var width: Int?
    var height: Int?
    var source: String?
    var created: Int64
    var used: Int64
    var uses: Int64?
    var pinned = false

    /// The clip to add, or nil if this one can't be used here.
    var newClip: NewClip? {
        switch kind {
        case "text":
            guard !text.isEmpty else { return nil }
            return NewClip.text(text, source: source ?? "").withFormatting(html: html, rtf: rtf)
        case "image":
            guard let image, let width, let height, (1...100_000).contains(width), (1...100_000).contains(height) else { return nil }
            return NewClip(kind: .image, text: text, imagePNG: image, thumbPNG: thumb, width: width, height: height, source: source ?? "")
        default:
            return nil
        }
    }
}

struct SavedCollection: Codable, Equatable, Sendable {
    var name: String
    var created: Int64
    var rows: [SavedClip]
}
