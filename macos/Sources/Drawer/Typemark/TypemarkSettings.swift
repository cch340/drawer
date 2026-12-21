import Foundation

/// Typemark's settings, kept in UserDefaults under `typemark.*`. Its shortcuts are with the
/// others in `Preferences.shortcuts`; the snippets are in their own file (`SnippetLibrary`).
@MainActor
final class TypemarkSettings: ObservableObject {
    static let shared = TypemarkSettings()
    private let defaults = UserDefaults.standard

    /// While paused, nothing expands and the keyboard isn't watched.
    @Published var paused: Bool { didSet { defaults.set(paused, forKey: "typemark.paused") } }
    /// When snippets expand, unless a snippet says otherwise.
    @Published var expand: ExpandWhen { didSet { defaults.set(expand.rawValue, forKey: "typemark.expand") } }
    /// Nothing expands in these apps (names or bundle IDs, case doesn't matter).
    @Published var excludedApps: [String] { didSet { defaults.set(excludedApps, forKey: "typemark.excludedApps") } }

    private init() {
        paused = defaults.bool(forKey: "typemark.paused")
        expand = ExpandWhen(rawValue: defaults.string(forKey: "typemark.expand") ?? "") ?? .afterSeparator
        excludedApps = defaults.stringArray(forKey: "typemark.excludedApps") ?? ClipmarkSettings.defaultIgnoredApps
    }

    /// App names as they're edited: one per line, each once.
    static func apps(from text: String) -> [String] {
        var apps: [String] = []
        for line in text.split(whereSeparator: \.isNewline).map({ $0.trimmingCharacters(in: .whitespaces) })
        where !line.isEmpty && !apps.contains(where: { $0.caseInsensitiveCompare(line) == .orderedSame }) {
            apps.append(line)
        }
        return apps
    }
}
