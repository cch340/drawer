import AppKit

/// What pasting a table row (split by Cropmark) puts on the clipboard.
enum RowsAs: String, CaseIterable, Identifiable {
    /// The row's picture (the text stays searchable).
    case image
    /// The row's text, columns separated by tabs (lands in a spreadsheet's cells).
    case text
    /// Both: each app takes what it prefers.
    case both

    var id: String { rawValue }

    var title: String {
        switch self {
        case .image: "As an image"
        case .text: "As text (columns separated by tabs)"
        case .both: "As both: each app takes what it prefers"
        }
    }
}

/// Clipmark's settings, kept in UserDefaults under `clipmark.*` (the same fields as the Windows
/// app's `settings.json`). Its shortcut is with the others in `Preferences.shortcuts`.
@MainActor
final class ClipmarkSettings: ObservableObject {
    static let shared = ClipmarkSettings()
    private let defaults = UserDefaults.standard

    /// How many unpinned clips Settings offers to keep.
    static let maxClipsChoices = [100, 250, 500, 1000, 2000, 5000]

    static let defaultIgnoredApps = ["1Password", "Bitwarden", "KeePassXC", "Dashlane", "LastPass", "Passwords", "Keychain Access"]

    /// Unpinned clips to keep; older ones are deleted. Pinned clips are always kept.
    @Published var maxClips: Int { didSet { defaults.set(maxClips, forKey: "clipmark.maxClips") } }
    /// Images bigger than this (in MB, as the app offered them) aren't kept.
    @Published var maxImageMB: Int { didSet { defaults.set(maxImageMB, forKey: "clipmark.maxImageMB") } }
    /// While paused, nothing new is kept.
    @Published var paused: Bool { didSet { defaults.set(paused, forKey: "clipmark.paused") } }
    /// Keep the history out of screenshots, recordings and screen sharing.
    @Published var hideFromCapture: Bool { didSet { defaults.set(hideFromCapture, forKey: "clipmark.hideFromCapture") } }
    /// Copies from these apps (names or bundle IDs, case doesn't matter) are never kept.
    @Published var ignoredApps: [String] { didSet { defaults.set(ignoredApps, forKey: "clipmark.ignoredApps") } }
    /// What pasting a table row puts on the clipboard.
    @Published var rowsAs: RowsAs { didSet { defaults.set(rowsAs.rawValue, forKey: "clipmark.rowsAs") } }
    /// Pasting presses ⌘V in the app in front (needs Accessibility permission). Off, the clip is
    /// only put on the clipboard.
    @Published var pasteDirectly: Bool { didSet { defaults.set(pasteDirectly, forKey: "clipmark.pasteDirectly") } }
    /// Search also matches a word's letters in order (`gcm` finds "git commit -m"). Off by
    /// default: with IDs, hashes and amounts it mostly adds noise.
    @Published var fuzzySearch: Bool { didSet { defaults.set(fuzzySearch, forKey: "clipmark.fuzzySearch") } }

    private init() {
        maxClips = defaults.object(forKey: "clipmark.maxClips") as? Int ?? 500
        maxImageMB = defaults.object(forKey: "clipmark.maxImageMB") as? Int ?? 20
        paused = defaults.bool(forKey: "clipmark.paused")
        hideFromCapture = defaults.object(forKey: "clipmark.hideFromCapture") as? Bool ?? true
        ignoredApps = defaults.stringArray(forKey: "clipmark.ignoredApps") ?? Self.defaultIgnoredApps
        rowsAs = RowsAs(rawValue: defaults.string(forKey: "clipmark.rowsAs") ?? "") ?? .image
        pasteDirectly = defaults.object(forKey: "clipmark.pasteDirectly") as? Bool ?? true
        fuzzySearch = defaults.bool(forKey: "clipmark.fuzzySearch")
    }

    func ignores(appName: String, bundleID: String) -> Bool {
        ignoredApps.contains { ignored in
            (!appName.isEmpty && ignored.caseInsensitiveCompare(appName) == .orderedSame)
                || (!bundleID.isEmpty && ignored.caseInsensitiveCompare(bundleID) == .orderedSame)
        }
    }

    /// The ignored apps as Settings edits them: one per line.
    var ignoredAppsText: String {
        get { ignoredApps.joined(separator: "\n") }
        set {
            var apps: [String] = []
            for line in newValue.split(whereSeparator: \.isNewline).map({ $0.trimmingCharacters(in: .whitespaces) })
            where !line.isEmpty && !apps.contains(where: { $0.caseInsensitiveCompare(line) == .orderedSame }) {
                apps.append(line)
            }
            ignoredApps = apps
        }
    }
}
