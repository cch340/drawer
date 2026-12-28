import Foundation

/// Gathers what this Drawer has into a `TransferFile`, and puts one's contents in here.
///
/// Importing never deletes: settings are replaced, snippets and clips are added to what's here,
/// and what's here already is left alone. Permissions, open at login and pausing belong to the
/// device, so they aren't in the file.
@MainActor
enum Transfer {
    struct Result: Equatable {
        var settings = false
        var snippets: (added: Int, skipped: Int)?
        var clips: (added: Int, already: Int)?

        static func == (a: Result, b: Result) -> Bool { a.message == b.message }

        var message: String {
            var said: [String] = []
            if settings { said.append("the settings") }
            if let snippets { said.append("\(snippets.added) snippet\(snippets.added == 1 ? "" : "s")") }
            if let clips { said.append("\(clips.added) clip\(clips.added == 1 ? "" : "s")") }
            var text = "Imported " + said.formatted(.list(type: .and).locale(Locale(identifier: "en_US"))) + "."
            let left = (snippets?.skipped ?? 0) + (clips?.already ?? 0)
            if left > 0 { text += " \(left) left out: already here, or empty." }
            return text
        }
    }

    // MARK: - Exporting

    static func gather(_ parts: TransferParts, typemark: TypemarkController?, store: ClipStore?) -> TransferFile {
        var file = TransferFile(exported: nowMs())
        if parts.contains(.settings) { file.settings = settings() }
        if parts.contains(.snippets) { file.snippets = typemark?.model.library }
        if parts.needsPassword, let store {
            let all = store.list(limit: .max).filter { $0.kind != .files }
            file.clips = all.filter { $0.collection == nil && parts.contains($0.pinned ? .kept : .history) }.map { saved($0, store) }
            if parts.contains(.kept) {
                file.collections = store.collections().map { c in
                    SavedCollection(name: c.name, created: c.created, rows: all.filter { $0.collection == c.id }.map { saved($0, store) })
                }
            }
        }
        return file
    }

    private static func saved(_ clip: Clip, _ store: ClipStore) -> SavedClip {
        let image = clip.kind == .image
        let formatting = clip.formatted ? store.formatting(clip.id) : (nil, nil)
        return SavedClip(kind: image ? "image" : "text", text: clip.text,
                         image: image ? store.imagePNG(clip.id) : nil, thumb: image ? store.thumbPNG(clip.id) : nil,
                         html: formatting.0, rtf: formatting.1,
                         width: image ? clip.width : nil, height: image ? clip.height : nil,
                         source: clip.source, created: clip.created, used: clip.used, uses: clip.uses, pinned: clip.pinned)
    }

    static func settings() -> TransferFile.Settings {
        let prefs = Preferences.shared, clip = ClipmarkSettings.shared, type = TypemarkSettings.shared, record = ScreenmarkSettings.shared
        let size = UserDefaults.standard.object(forKey: "annotationSize") as? Int
        return .init(
            appearance: prefs.appearance.rawValue, accent: prefs.accent.rawValue,
            tools: Dictionary(uniqueKeysWithValues: DrawerTool.allCases.map { ($0.rawValue, prefs.isEnabled($0)) }),
            afterCapture: prefs.afterCapture.rawValue, playSound: prefs.playSound,
            closeEditorAfterCopy: prefs.closeEditorAfterCopy, defaultTool: prefs.defaultTool.storedName,
            annotationSize: size.flatMap(StrokeSize.init(rawValue:)).map { String(describing: $0) },
            rowsIntoCollection: prefs.rowsIntoCollection,
            maxClips: clip.maxClips, maxImageMB: clip.maxImageMB, hideFromCapture: clip.hideFromCapture,
            rowsAs: clip.rowsAs.rawValue, fuzzySearch: clip.fuzzySearch,
            panelFiles: prefs.panelFiles, panelSnippets: prefs.panelSnippets, panelClips: prefs.panelClips, webSearch: prefs.webSearch.rawValue, expand: type.expand.rawValue,
            mac: .init(shortcuts: Dictionary(uniqueKeysWithValues: prefs.shortcuts.map { ($0.key.rawValue, $0.value) }),
                       commands: CommandID.allCases.map(\.rawValue),
                       saveFolder: (prefs.saveFolderPath as NSString).abbreviatingWithTildeInPath,
                       ignoredApps: clip.ignoredApps, excludedApps: type.excludedApps, tilemarkCycles: prefs.tilemarkCycles, textActions: clip.textActions,
                       screenmark: .init(fps: record.fps, computerSound: record.computerSound, microphone: record.microphone, camera: record.camera,
                                         pointer: record.pointer, clicks: record.clicks, keys: record.keys, polish: record.polish,
                                         countdown: record.countdown, saveFolder: (record.saveFolderPath as NSString).abbreviatingWithTildeInPath)))
    }

    // MARK: - Before importing

    /// What an import would do here, worked out from the file and this Mac before anything changes.
    struct Preview {
        var newSnippets = 0
        /// Abbreviations in the file that a snippet here already uses.
        var takenAbbreviations: [String] = []
        var newPinned = 0, pinnedHere = 0
        var newCollections = 0, collectionsHere = 0
        var newHistory = 0, historyHere = 0
        /// Tools the file's settings switch on or off here.
        var turnsOn: [String] = [], turnsOff: [String] = []
        /// The other Drawer's save folder, when this Mac doesn't have it.
        var missingFolder: String?
        var unpinnedHere = 0
    }

    static func preview(_ file: TransferFile, typemark: TypemarkController?, store: ClipStore?) -> Preview {
        var p = Preview()
        if let library = file.snippets, let typemark {
            var here = typemark.libraryToImportInto
            let taken = Set(here.all.map { $0.snippet.abbreviation.lowercased() })
            p.takenAbbreviations = library.all.map(\.snippet.abbreviation).filter { !$0.isEmpty && taken.contains($0.lowercased()) }
            p.newSnippets = here.add(SnippetImport.found(in: library), source: "Imported").added
        }
        if let store {
            for clip in file.clips ?? [] {
                switch (clip.pinned, store.wouldSkip(clip)) {
                case (true, false): p.newPinned += 1
                case (true, true): p.pinnedHere += 1
                case (false, false): p.newHistory += 1
                case (false, true): p.historyHere += 1
                }
            }
            let here = store.collections()
            for c in file.collections ?? [] {
                if here.contains(where: { $0.name == c.name && $0.created == c.created }) { p.collectionsHere += 1 } else { p.newCollections += 1 }
            }
            p.unpinnedHere = store.unpinnedCount
        }
        for tool in DrawerTool.allCases {
            guard let on = file.settings?.tools?[tool.rawValue], on != Preferences.shared.isEnabled(tool) else { continue }
            if on { p.turnsOn.append(tool.title) } else { p.turnsOff.append(tool.title) }
        }
        if let folder = file.settings?.mac?.saveFolder {
            var isFolder: ObjCBool = false
            let there = FileManager.default.fileExists(atPath: (folder as NSString).expandingTildeInPath, isDirectory: &isFolder)
            if !there || !isFolder.boolValue { p.missingFolder = folder }
        }
        return p
    }

    /// Something an import leaves out or changes, and why.
    struct Note: Equatable, Identifiable {
        var title: String
        var why: String
        var id: String { title }
    }

    /// What importing `parts` of `file` won't bring in.
    static func leftOut(_ file: TransferFile, _ parts: TransferParts, _ p: Preview) -> [Note] {
        var notes: [Note] = []
        if parts.contains(.settings) {
            if file.settings?.mac == nil {
                notes.append(Note(title: "Shortcuts, app lists and save folder", why: "They're different on Windows. Yours stay as they are."))
            } else if let folder = p.missingFolder {
                notes.append(Note(title: "Save folder", why: "This Mac doesn't have “\(folder)”. Yours stays."))
            }
            if let r = file.settings?.mac?.screenmark {
                if r.microphone == true || r.camera == true || r.keys == true {
                    notes.append(Note(title: "Screenmark's microphone, camera and shortcuts you press", why: "Yours stay as they are. Switch them on here if you want them recorded."))
                }
                if let folder = r.saveFolder, folderHere(folder) == nil {
                    notes.append(Note(title: "Folder for recordings", why: "This Mac doesn't have “\(folder)”. Yours stays."))
                }
            }
            notes.append(Note(title: "Permissions, open at login and pausing", why: "Each device has its own. macOS may ask for permissions here."))
        }
        if parts.contains(.snippets) {
            if !p.takenAbbreviations.isEmpty {
                let shown = p.takenAbbreviations.prefix(4).joined(separator: "  ")
                let more = p.takenAbbreviations.count - 4
                notes.append(Note(title: "\(p.takenAbbreviations.count) snippet\(p.takenAbbreviations.count == 1 ? "" : "s") you already have",
                                  why: "Yours stay: \(shown)\(more > 0 ? " and \(more) more" : "")"))
            }
            if file.snippets?.all.contains(where: { $0.snippet.text.contains("{image:") }) == true {
                notes.append(Note(title: "Pictures in snippets", why: "They work only on Windows. Here, {image:…} is typed as text."))
            }
        }
        if parts.needsPassword {
            let here = (parts.contains(.kept) ? p.pinnedHere : 0) + (parts.contains(.history) ? p.historyHere : 0)
            if here > 0 { notes.append(Note(title: "\(here) clip\(here == 1 ? "" : "s")", why: "Already here, or can't be used here.")) }
            if parts.contains(.kept), p.collectionsHere > 0 {
                notes.append(Note(title: "\(p.collectionsHere) collection\(p.collectionsHere == 1 ? "" : "s")", why: "Already here."))
            }
            notes.append(Note(title: "Copied files", why: "Clipmark keeps only where they are on the other device, so they're never exported."))
            let most = ClipmarkSettings.maxClipsChoices.last!
            if parts.contains(.history), p.unpinnedHere + p.newHistory > most {
                notes.append(Note(title: "The oldest clips", why: "Clipmark keeps up to \(most) unpinned clips, so older ones are deleted, including any here."))
            }
        }
        return notes
    }

    // MARK: - Importing

    /// Puts `parts` of `file` in. The clips go first and all together: if they can't be kept,
    /// this throws and nothing has changed.
    static func apply(_ file: TransferFile, _ parts: TransferParts, typemark: TypemarkController?, clipmark: ClipmarkController?) throws -> Result {
        let parts = parts.intersection(file.parts)
        var result = Result()
        if parts.needsPassword, let store = clipmark?.store {
            let clips = (file.clips ?? []).filter { parts.contains($0.pinned ? .kept : .history) }
            result.clips = try store.restore(clips, collections: parts.contains(.kept) ? file.collections ?? [] : [])
        }
        if parts.contains(.snippets), let library = file.snippets {
            result.snippets = typemark?.importLibrary(library)
        }
        let settings = parts.contains(.settings) ? file.settings : nil
        // Before anything prunes: neither the clips that just came in nor the ones that were
        // here are deleted by a smaller limit.
        set(ClipmarkSettings.shared, \.maxClips,
            clipsToKeep(settings?.maxClips ?? ClipmarkSettings.shared.maxClips, have: clipmark?.store.unpinnedCount ?? 0))
        if let settings {
            apply(settings)
            result.settings = true
        }
        clipmark?.applySettings()
        return result
    }

    /// The limit to use: `wanted`, as one of Settings' choices, or the first that keeps all `have` clips.
    static func clipsToKeep(_ wanted: Int, have: Int) -> Int {
        let choices = ClipmarkSettings.maxClipsChoices
        return choices.first { $0 >= max(wanted, have) } ?? choices.last!
    }

    /// Sets a value only if it's different: some settings do something when they're set.
    static func set<Root: AnyObject, T: Equatable>(_ root: Root, _ path: ReferenceWritableKeyPath<Root, T>, _ value: T?) {
        if let value, root[keyPath: path] != value { root[keyPath: path] = value }
    }

    static func apply(_ s: TransferFile.Settings) {
        let prefs = Preferences.shared, clip = ClipmarkSettings.shared, type = TypemarkSettings.shared
        set(prefs, \.appearance, s.appearance.flatMap(AppearanceChoice.init(rawValue:)))
        set(prefs, \.accent, s.accent.flatMap(AccentChoice.init(rawValue:)))
        set(prefs, \.afterCapture, s.afterCapture.flatMap(AfterCapture.init(rawValue:)))
        set(prefs, \.playSound, s.playSound)
        set(prefs, \.closeEditorAfterCopy, s.closeEditorAfterCopy)
        set(prefs, \.defaultTool, Tool.starting(named: s.defaultTool))
        set(prefs, \.rowsIntoCollection, s.rowsIntoCollection)
        if let size = StrokeSize.allCases.first(where: { String(describing: $0) == s.annotationSize }) {
            UserDefaults.standard.set(size.rawValue, forKey: "annotationSize")
        }
        set(clip, \.maxImageMB, s.maxImageMB.flatMap { (1...1000).contains($0) ? $0 : nil })
        set(clip, \.hideFromCapture, s.hideFromCapture)
        set(clip, \.rowsAs, s.rowsAs.flatMap(RowsAs.init(rawValue:)))
        set(clip, \.fuzzySearch, s.fuzzySearch)
        set(prefs, \.panelFiles, s.panelFiles)
        set(prefs, \.panelSnippets, s.panelSnippets)
        set(prefs, \.panelClips, s.panelClips)
        set(prefs, \.webSearch, s.webSearch.flatMap(WebSearch.init(rawValue:)))
        set(type, \.expand, s.expand.flatMap(ExpandWhen.init(rawValue:)))
        if let mac = s.mac {
            if let shortcuts = mac.shortcuts {
                set(prefs, \.shortcuts, merged(shortcuts, commands: mac.commands ?? [], into: prefs.shortcuts))
            }
            set(prefs, \.saveFolderPath, folderHere(mac.saveFolder))
            set(clip, \.ignoredApps, mac.ignoredApps)
            set(type, \.excludedApps, mac.excludedApps)
            set(prefs, \.tilemarkCycles, mac.tilemarkCycles)
            set(clip, \.textActions, mac.textActions)
            if let r = mac.screenmark {
                let record = ScreenmarkSettings.shared
                set(record, \.fps, r.fps.flatMap { ScreenmarkSettings.fpsChoices.contains($0) ? $0 : nil })
                set(record, \.countdown, r.countdown.flatMap { ScreenmarkSettings.countdownChoices.contains($0) ? $0 : nil })
                set(record, \.computerSound, r.computerSound)
                set(record, \.pointer, r.pointer)
                set(record, \.clicks, r.clicks)
                set(record, \.polish, r.polish)
                set(record, \.saveFolderPath, folderHere(r.saveFolder))
                // Never the microphone, the camera or the shortcuts: those are switched on here, by
                // the person, not by a file. `leftOut` says so.
            }
        }
        // Last: switching one on may ask for a permission.
        set(prefs, \.cropmarkEnabled, s.tools?["cropmark"])
        set(prefs, \.clipmarkEnabled, s.tools?["clipmark"])
        set(prefs, \.typemarkEnabled, s.tools?["typemark"])
        set(prefs, \.tilemarkEnabled, s.tools?["tilemark"])
        set(prefs, \.screenmarkEnabled, s.tools?["screenmark"])
    }

    /// A folder from the file, if this Mac has it: otherwise the one here stays.
    private static func folderHere(_ path: String?) -> String? {
        guard let folder = path.map({ ($0 as NSString).expandingTildeInPath }) else { return nil }
        var isFolder: ObjCBool = false
        return FileManager.default.fileExists(atPath: folder, isDirectory: &isFolder) && isFolder.boolValue ? folder : nil
    }

    /// The file's shortcuts over `current`'s. A command the other Drawer had but gave no shortcut
    /// loses its one here; a command it didn't have keeps its own, unless another took it.
    static func merged(_ stored: [String: Shortcut], commands: [String], into current: [CommandID: Shortcut]) -> [CommandID: Shortcut] {
        let mods = 0x1B00 // Carbon's ⌘ ⇧ ⌥ ⌃
        var map: [CommandID: Shortcut] = [:]
        for id in CommandID.allCases {
            if let s = stored[id.rawValue], (0...127).contains(s.keyCode), s.carbonModifiers & ~mods == 0, !map.values.contains(s) { map[id] = s }
        }
        for (id, s) in current where !commands.contains(id.rawValue) && map[id] == nil && !map.values.contains(s) { map[id] = s }
        return map
    }
}
