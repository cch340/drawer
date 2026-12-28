import AppKit

/// The apps on this Mac, for Drawer's panel, and their icons.
@MainActor
final class AppList {
    private(set) var apps: [PanelApp] = []
    private var isReading = false
    /// It has only the apps it was given.
    private let isFixed: Bool

    /// `only`: for the harness.
    init(only: [PanelApp]? = nil) {
        apps = only ?? []
        isFixed = only != nil
    }

    /// Reads them again in the background. The panel that's open keeps the list it has.
    func refresh() {
        guard !isReading, !isFixed else { return }
        isReading = true
        Task {
            apps = await Task.detached(priority: .utility) { Self.read() }.value
            isReading = false
        }
    }

    /// The apps now, read on the spot when they haven't been yet (about 20 ms).
    func now() -> [PanelApp] {
        if apps.isEmpty { apps = Self.read() }
        return apps
    }

    /// The apps in the usual folders and the folders directly in them, by name. Not from
    /// Spotlight's index, which has every helper inside another app but no Safari.
    nonisolated static func read() -> [PanelApp] {
        let files = FileManager.default
        var paths: Set = ["/System/Library/CoreServices/Finder.app"]
        // Hidden ones too: Safari is one in /Applications.
        func look(in folder: String, deeper: Bool) {
            for name in (try? files.contentsOfDirectory(atPath: folder)) ?? [] {
                let path = folder + "/" + name
                if name.hasSuffix(".app") {
                    paths.insert(path)
                } else if deeper, !name.hasPrefix(".") {
                    look(in: path, deeper: false)
                }
            }
        }
        for folder in ["/Applications", "/System/Applications", "/System/Library/CoreServices/Applications", NSHomeDirectory() + "/Applications"] {
            look(in: folder, deeper: true)
        }
        paths.remove(Bundle.main.bundlePath) // opening Drawer again only shows this panel
        return paths.map { path in
            let shown = files.displayName(atPath: path) // ends in .app when Finder shows extensions
            return PanelApp(path: path, name: shown.hasSuffix(".app") ? String(shown.dropLast(4)) : shown)
        }
        .sorted { ($0.name.lowercased(), $0.path) < ($1.name.lowercased(), $1.path) }
    }

    /// For the harness and the checks: apps every Mac has.
    nonisolated static let samples = [("Calendar", "/System/Applications"), ("Notes", "/System/Applications"), ("Reminders", "/System/Applications"), ("Safari", "/Applications"),
                                      ("System Settings", "/System/Applications"), ("Terminal", "/System/Applications/Utilities"), ("TextEdit", "/System/Applications")]
        .map { PanelApp(path: "\($1)/\($0).app", name: $0) }

    // MARK: - Icons

    private static var icons: [String: NSImage] = [:]

    static func cachedIcon(_ path: String) -> NSImage? { icons[path] }

    /// The first time takes about 15 ms each, so it's done in the background.
    static func icon(_ path: String) async -> NSImage {
        if let icon = icons[path] { return icon }
        let icon = await Task.detached(priority: .userInitiated) {
            // Safari is a link in /Applications, and a link's icon has an arrow on it.
            NSWorkspace.shared.icon(forFile: URL(fileURLWithPath: path).resolvingSymlinksInPath().path)
        }.value
        icons[path] = icon
        return icon
    }
}
