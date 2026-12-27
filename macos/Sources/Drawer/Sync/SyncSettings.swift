import Foundation

/// The settings that sync, by their names in the files. Those every device shares have the names
/// of a `.drawer` file's (`TransferFile.Settings`); a Mac's own start with `mac.`. What stays on
/// its device isn't here: see `docs/modules/sync.md`.
@MainActor
enum SyncSettings {
    /// All shortcuts, as one setting: they come from one device together, so no two clash.
    private static let shortcuts = "mac.shortcuts"

    /// The settings here that sync.
    static func gather() -> [String: JSONValue] {
        let prefs = Preferences.shared, clip = ClipmarkSettings.shared, type = TypemarkSettings.shared, record = ScreenmarkSettings.shared
        var shared = Transfer.settings()
        shared.annotationSize = shared.annotationSize ?? String(describing: StrokeSize.medium) // not chosen yet
        (shared.tools, shared.mac) = (nil, nil)
        var all = JSONValue(shared).asObject ?? [:]
        // A removed one is null: one that's missing is from a version that didn't have it, and is left alone.
        all[shortcuts] = .object(Dictionary(uniqueKeysWithValues: CommandID.allCases.map { id in
            (id.rawValue, prefs.shortcuts[id].map { JSONValue($0) } ?? .null)
        }))
        all["mac.textActions"] = .bool(clip.textActions)
        all["mac.ignoredApps"] = .array(clip.ignoredApps.map(JSONValue.string))
        all["mac.excludedApps"] = .array(type.excludedApps.map(JSONValue.string))
        all["mac.tilemarkCycles"] = .bool(prefs.tilemarkCycles)
        all["mac.recording"] = .object([
            "fps": .int(record.fps), "computerSound": .bool(record.computerSound), "pointer": .bool(record.pointer),
            "clicks": .bool(record.clicks), "polish": .bool(record.polish), "countdown": .int(record.countdown),
        ])
        return all
    }

    /// Changes these settings here. One this version doesn't know, or can't use, is left alone.
    /// `clips`: how many unpinned ones there are, which a smaller limit mustn't delete.
    static func apply(_ changed: [String: JSONValue], clips: Int) {
        var shared: [String: JSONValue] = [:]
        var mac: [String: JSONValue] = [:]
        for (name, value) in changed {
            switch name {
            case shortcuts: apply(shortcuts: value.asObject ?? [:])
            case "maxClips":
                if let wanted = value.asInt { Transfer.set(ClipmarkSettings.shared, \.maxClips, Transfer.clipsToKeep(wanted, have: clips)) }
            case "mac.recording": mac["screenmark"] = value
            case "mac.textActions", "mac.ignoredApps", "mac.excludedApps", "mac.tilemarkCycles": mac[String(name.dropFirst(4))] = value
            case "tools", "mac", "windows": break
            default: if !name.contains(".") { shared[name] = value }
            }
        }
        // One at a time, so a value that can't be read doesn't stop the others.
        for (name, value) in shared {
            if let settings = JSONValue.object([name: value]).read(TransferFile.Settings.self) { Transfer.apply(settings) }
        }
        for (name, value) in mac {
            guard var part = JSONValue.object([name: value]).read(TransferFile.Mac.self) else { continue }
            part.saveFolder = nil
            part.screenmark?.saveFolder = nil
            Transfer.apply(TransferFile.Settings(mac: part))
        }
    }

    private static func apply(shortcuts all: [String: JSONValue]) {
        var stored: [String: Shortcut] = [:], known: [String] = []
        for (name, value) in all {
            if value == .null { known.append(name) } else if let s = value.read(Shortcut.self) { stored[name] = s; known.append(name) }
        }
        Transfer.set(Preferences.shared, \.shortcuts, Transfer.merged(stored, commands: known, into: Preferences.shared.shortcuts))
    }
}
