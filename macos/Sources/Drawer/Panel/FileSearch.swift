import AppKit
import CoreServices

/// A file or folder Drawer's panel can open.
struct PanelFile: Equatable, Sendable {
    let path: String

    var name: String { (path as NSString).lastPathComponent }
    /// The folder it's in, with `~` for the home folder.
    var folder: String { ((path as NSString).deletingLastPathComponent as NSString).abbreviatingWithTildeInPath }
}

/// Finds files by name in the home folder, in Spotlight's index. All of it takes a moment, so it's for
/// the background.
///
/// Without permission macOS doesn't refuse: it leaves Desktop, Documents, Downloads and iCloud Drive out
/// of what's found, without a word. See `FileAccess`.
enum FileSearch {
    /// The most the index is asked for. Fewer is no faster, and what's missing then may be the best.
    private static let most = 5000

    /// The index is asked from this many letters on: two find so much that it takes seconds. In Chinese,
    /// two are a word.
    static func isEnough(_ typed: String) -> Bool { typed.count >= 3 || typed.count == 2 && !typed.allSatisfy(\.isASCII) }

    /// Files with, for every word typed, a word in the name that starts with it, best first.
    /// `used`: how much each was opened from the panel.
    static func find(_ typed: String, used: [String: Double] = [:], home: String = NSHomeDirectory()) -> [PanelFile] {
        guard let query = query(for: typed) else { return [] }
        let folded = PanelRanking.fold(typed)
        struct Found { let file: PanelFile, match: Int, used: Double, opened: Double, length: Int }
        let found = run(query, home: home).map { path, opened in
            let file = PanelFile(path: path), name = PanelRanking.fold(file.name)
            let match = name == folded || (name as NSString).deletingPathExtension == folded ? 0 : name.hasPrefix(folded) ? 1 : 2
            return Found(file: file, match: match, used: used[path] ?? 0, opened: opened, length: path.count)
        }
        return found.sorted { ($0.match, -$0.used, -$0.opened, $0.length, $0.file.path) < ($1.match, -$1.used, -$1.opened, $1.length, $1.file.path) }
            .prefix(20).map(\.file)
    }

    /// The files opened before in any app, newest first.
    static func openedBefore(home: String = NSHomeDirectory()) -> [PanelFile] {
        run("\(kMDItemLastUsedDate as String) == '*' && \(kMDItemContentTypeTree as String) != 'com.apple.application-bundle'", home: home)
            .sorted { $0.opened > $1.opened }.map { PanelFile(path: $0.path) }
    }

    /// The question to the index. What's typed can't be more than words in it.
    static func query(for typed: String) -> String? {
        let words = typed.split(whereSeparator: \.isWhitespace).map { word in
            word.reduce(into: "") { $0 += "\\'\"*".contains($1) ? "\\\($1)" : String($1) }
        }
        guard !words.isEmpty else { return nil }
        // "w" is the start of a word. Without it, for what has a dot or a dash in it: "check-front".
        // Not the display name too, which is seldom another one and takes four times as long.
        return words.map { "(\(kMDItemFSName as String) == '\($0)*'cdw || \(kMDItemFSName as String) == '\($0)*'cd)" }.joined(separator: " && ")
    }

    private static func run(_ query: String, home: String) -> [(path: String, opened: Double)] {
        // The dates come with the answer: asked for one by one, those of 5,000 files take a second. (Paths
        // don't come with it, and are quick.)
        guard let query = MDQueryCreate(nil, query as CFString, [kMDItemLastUsedDate] as CFArray, nil) else { return [] }
        MDQuerySetMaxCount(query, most)
        MDQuerySetSearchScope(query, [home] as CFArray, 0)
        guard MDQueryExecute(query, CFOptionFlags(kMDQuerySynchronous.rawValue)) else { return [] }
        return (0..<MDQueryGetResultCount(query)).compactMap { i in
            guard let raw = MDQueryGetResultAtIndex(query, i) else { return nil }
            let item = Unmanaged<MDItem>.fromOpaque(raw).takeUnretainedValue()
            guard let path = MDItemCopyAttribute(item, kMDItemPath) as? String, !isForPrograms(path, home: home) else { return nil }
            let opened = MDQueryGetAttributeValueOfResultAtIndex(query, kMDItemLastUsedDate, i).map { Unmanaged<CFDate>.fromOpaque($0).takeUnretainedValue() as Date }
            return (path, opened?.timeIntervalSince1970 ?? 0)
        }
    }

    /// Whether `path` is where programs keep things, up to half of what's found on a developer's Mac:
    /// anything hidden, what builds leave behind, the inside of apps, and `~/Library` but for iCloud Drive
    /// and other clouds' folders. (Apps in `~/Applications` are in the panel already.)
    static func isForPrograms(_ path: String, home: String) -> Bool {
        guard path.hasPrefix(home + "/") else { return true }
        var parts = path.dropFirst(home.count + 1).split(separator: "/")
        if parts.first == "Library" {
            guard parts.count > 2, parts[1] == "Mobile Documents" || parts[1] == "CloudStorage" else { return true }
            parts.removeFirst(2)
        }
        if parts.first == "Applications" { return true }
        let isInside = parts.dropLast().contains { part in insides.contains { part.hasSuffix($0) } }
        return isInside || parts.contains { $0.hasPrefix(".") || forBuilds.contains(String($0)) }
    }

    private static let forBuilds: Set = ["node_modules", "build", "target", "Pods", "DerivedData", "__pycache__"]
    private static let insides = [".app", ".framework", ".bundle", ".photoslibrary", ".xcodeproj", ".xcassets"]
}

/// The files opened before, read each time the panel opens, so the first letters find them at once.
@MainActor
final class FileList {
    private(set) var recent: [PanelFile] = []

    /// Reads them in the background, then calls `done`.
    func refresh(_ done: @escaping ([PanelFile]) -> Void = { _ in }) {
        Task {
            recent = await Task.detached(priority: .userInitiated) { FileSearch.openedBefore() }.value
            done(recent)
        }
    }
}

/// The folders macOS lets Drawer look in only when the person allows it. The ordinary permission for each
/// is enough: it doesn't take Full Disk Access.
@MainActor
enum FileAccess {
    struct Folder: Sendable, Equatable {
        let name: String, path: String
    }

    static let folders: [Folder] = {
        let home = NSHomeDirectory()
        return [Folder(name: "Desktop", path: home + "/Desktop"), Folder(name: "Documents", path: home + "/Documents"), Folder(name: "Downloads", path: home + "/Downloads"),
                Folder(name: "iCloud Drive", path: home + "/Library/Mobile Documents/com~apple~CloudDocs")].filter { FileManager.default.fileExists(atPath: $0.path) }
    }()

    /// macOS asked about them, whatever the answers. There's no way to look that up.
    static var asked: Bool {
        get { UserDefaults.standard.bool(forKey: "filesAsked") }
        set { UserDefaults.standard.set(newValue, forKey: "filesAsked") }
    }

    /// Has macOS ask about each folder it hasn't asked about yet, one after the other. The folders Drawer
    /// can't look in.
    static func ask() async -> [Folder] {
        let refused = await refused()
        asked = true
        return refused
    }

    /// The folders Drawer can't look in. Only once `asked`, or macOS asks now.
    static func refused() async -> [Folder] {
        let folders = folders
        // Looking in one is what makes macOS ask, and waits for the answer.
        return await Task.detached { folders.filter { (try? FileManager.default.contentsOfDirectory(atPath: $0.path)) == nil } }.value
    }

    /// For the harness: a few files to find and preview, in a temporary folder.
    nonisolated static func samples() -> [PanelFile] {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("Drawer samples/Documents")
        try? FileManager.default.createDirectory(at: folder.appendingPathComponent("Invoices 2026"), withIntermediateDirectories: true)
        return [("Invoice March.txt", "Invoice 1041\n\nAcme Ltd\n3 desks\n1,200.00\n"), ("Budget 2026.csv", "Item,Cost\nDesks,1200\nLamps,300\n"),
                ("Release notes.txt", "Drawer finds your files.\n"), ("Invoice April with a rather long name, sent twice.txt", "Invoice 1042\n")].map { name, text in
            let file = folder.appendingPathComponent(name)
            try? text.write(to: file, atomically: true, encoding: .utf8)
            return PanelFile(path: file.path)
        } + [PanelFile(path: folder.appendingPathComponent("Invoices 2026").path)]
    }

    static func openSystemSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders") { NSWorkspace.shared.open(url) }
    }
}
