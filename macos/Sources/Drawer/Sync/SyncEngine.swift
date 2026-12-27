import Foundation

// What changed on this Mac since the last sync, and what the other devices' changes make of it.
// A port of the Windows app's `sync/engine.rs`: both must pass `shared/sync-cases.json`, so change
// them together, with a case first.
//
// Nothing that edits snippets or settings knows about sync. Instead `SyncState` keeps what this
// Mac had after the last sync (`seen…`), and whatever differs from that is a change made here.
// `record` notes those, soon after they're made, so they carry the time of the change and not of
// the next sync. `sync` takes the other devices' and says what has to change here; `done` is
// called once that's been saved.
//
// **The order things are saved in matters**, because Drawer may be stopped at any moment: the
// state after `sync`, then the snippets and settings, then the state after `done`. Stopped after
// the first, the next sync finds the same work to do. Stopped after the second, it finds changes
// that are already in `doc`, which don't count as changes.

/// What's on this Mac: the snippets, and the settings that sync by their names in the files.
struct SyncLocal: Equatable, Sendable {
    var library = SnippetLibrary()
    var settings: [String: JSONValue] = [:]
}

/// What a sync changes on this Mac.
struct SyncPlan: Equatable {
    /// The snippets as they'll be, when they differ.
    var library: SnippetLibrary?
    /// The settings to change.
    var settings: [String: JSONValue] = [:]
    /// How many snippets are added, changed or deleted.
    var snippetsChanged = 0
    /// The devices whose changes these are, by id.
    var from: Set<String> = []

    var isEmpty: Bool { library == nil && settings.isEmpty }
}

/// What joining the other devices does to the snippets here, to say so first.
struct SyncJoining: Equatable {
    /// Already synced, and on this Mac (a new Drawer's examples don't count).
    var synced = 0
    var here = 0
    /// On every device afterwards.
    var after = 0
    /// Abbreviations on both with different text: the synced one is used.
    var replaced: [String] = []
}

/// What this Mac remembers between syncs. (Saved: a field added later has to be optional.)
struct SyncState: Codable, Equatable {
    /// A setting as it was here after the last sync, and the change it came from. The value can
    /// differ from the synced one: another version may not have that choice.
    struct SeenSetting: Codable, Equatable {
        var value: JSONValue
        var stamp: SyncStamp
    }

    var device = SyncDevice()
    /// Everything synced, as this Mac knows it. It's what goes in this Mac's file.
    var doc = SyncDoc()
    /// The ids in the files of the snippets and groups here, by their ids here (each device
    /// numbers its own).
    private var groups: [Int: String] = [:]
    private var snippets: [Int: String] = [:]
    /// nil: they don't sync, or haven't yet.
    private var seenLibrary: SnippetLibrary?
    private var seenSettings: [String: SeenSetting]?
    private(set) var snippetsOff = false
    private(set) var settingsOff = false
    /// `doc` has changed since this Mac's file was written.
    var dirty = false

    init(device: SyncDevice = SyncDevice()) { self.device = device }

    // MARK: - What can be asked of it

    /// The next sync joins again: what's synced replaces what's here where both have it, and
    /// nothing missing here counts as deleted. For when what's here can't be compared with last
    /// time, such as a snippets file that couldn't be read.
    mutating func forgetSnippets() { (seenLibrary, groups, snippets) = (nil, [:], [:]) }
    mutating func forgetSettings() { seenSettings = nil }

    /// Switches a part on or off. Off, it's left alone here but still passed on to the others.
    mutating func syncSnippets(_ on: Bool) { snippetsOff = !on; forgetSnippets() }
    mutating func syncSettings(_ on: Bool) { settingsOff = !on; forgetSettings() }

    private func stamp(_ now: UInt64) -> SyncStamp { SyncStamp(at: doc.nextTime(now), by: device.id) }

    /// Notes what changed here since the last time. Nothing, for a part that hasn't synced yet.
    /// `newID` makes ids nothing else has.
    mutating func record(_ local: SyncLocal, now: UInt64, newID: () -> String) {
        let stamp = self.stamp(now)
        if !snippetsOff, let seen = seenLibrary {
            if recordLibrary(local.library, seen: seen, joining: false, stamp, newID) { dirty = true }
            seenLibrary = local.library
        }
        if !settingsOff, seenSettings != nil, recordSettings(local.settings, stamp) { dirty = true }
    }

    /// One sync: notes what changed here, takes the other devices' files, and says what has to
    /// change here. What hasn't synced yet joins what's in the files (see `matchUp`).
    mutating func sync(_ local: SyncLocal, others: [SyncDoc], now: UInt64, newID: () -> String) -> SyncPlan {
        record(local, now: now, newID: newID)
        for other in others where doc.merge(other) { dirty = true }
        let stamp = self.stamp(now)
        // `seenLibrary` stays nil until `done`: stopped before that, it joins again.
        if !snippetsOff, seenLibrary == nil, joinLibrary(local.library, stamp, newID) { dirty = true }
        if !settingsOff, seenSettings == nil, recordSettings(local.settings, stamp) { dirty = true }
        return plan(local)
    }

    /// The plan is carried out and saved: `local` is what's here now.
    mutating func done(_ local: SyncLocal) {
        seenLibrary = snippetsOff ? nil : local.library
        seenSettings = settingsOff ? nil : Dictionary(uniqueKeysWithValues: local.settings.map { name, value in
            (name, SeenSetting(value: value, stamp: doc.settings[name]?.stamp ?? SyncStamp()))
        })
    }

    /// What a first sync with `others` would do to the snippets here. Changes nothing.
    func preview(_ local: SyncLocal, others: [SyncDoc]) -> SyncJoining {
        var state = self
        for other in others { _ = state.doc.merge(other) }
        var before = state
        let synced = before.libraryHere(SnippetLibrary()).all.count
        var n = 0
        _ = state.joinLibrary(local.library, SyncStamp()) { n += 1; return "new \(n)" }
        let replaced = local.library.all.compactMap { _, s -> String? in
            guard let same = state.snippets[s.id].flatMap({ state.doc.snippets[$0]?.value }), Self.text(same, "text") != s.text else { return nil }
            return s.abbreviation
        }
        return SyncJoining(synced: synced, here: Self.sameContent(local.library, .starter()) ? 0 : local.library.all.count,
                           after: state.libraryHere(local.library).all.count, replaced: replaced)
    }

    // MARK: - Reading items

    /// Between the places of two neighbours in a list.
    private static let step = 1 << 10

    private static func text(_ fields: SyncFields?, _ name: String) -> String { fields?[name]?.asString ?? "" }

    private static func order(_ fields: SyncFields?) -> Int { min(max(fields?["order"]?.asInt ?? 0, 0), 1 << 53) }

    /// A group with its snippets, as the files have them.
    private struct Shared {
        var id: String
        var fields: SyncFields?
        var snippets: [(id: String, fields: SyncFields)] = []
    }

    /// The groups and snippets that aren't deleted, in order. A deleted group with a snippet still
    /// in it (put there on another device at the same time) stays, for that snippet.
    private var sharedGroups: [Shared] {
        var found: [String: Shared] = [:]
        for (id, item) in doc.groups where !item.deleted { found[id] = Shared(id: id, fields: item.value) }
        for (id, item) in doc.snippets where !item.deleted {
            guard let fields = item.value else { continue }
            let group = Self.text(fields, "group")
            found[group, default: Shared(id: group, fields: doc.groups[group]?.value)].snippets.append((id, fields))
        }
        return found.values
            .sorted { ($0.fields.map(Self.order) ?? .max, $0.id) < ($1.fields.map(Self.order) ?? .max, $1.id) }
            .map { group in
                var group = group
                group.snippets.sort { (Self.order($0.fields), $0.id) < (Self.order($1.fields), $1.id) }
                return group
            }
    }

    /// The apps a group works in, as this system names them: the ones chosen on this system, or
    /// else the other's with their names changed.
    private static func onlyIn(_ fields: SyncFields?, _ platform: String) -> [String] {
        guard let byPlatform = fields?["onlyIn"]?.asObject else { return [] }
        let list = { (v: JSONValue) in (v.asArray ?? []).compactMap(\.asString) }
        if let here = byPlatform[platform] { return list(here) }
        guard let other = byPlatform.keys.min() else { return [] }
        return list(byPlatform[other]!).map { appName($0, platform) }
    }

    /// Another system's app as `platform` names it: `Slack` on a Mac, `Slack.exe` on Windows.
    private static func appName(_ app: String, _ platform: String) -> String {
        let app = app.trimmingCharacters(in: .whitespacesAndNewlines)
        let isExe = app.lowercased().hasSuffix(".exe")
        if platform == "windows" { return isExe ? app : app + ".exe" }
        return isExe ? String(app.dropLast(4)) : app
    }

    /// A group from the files, as it is here.
    private func groupHere(_ id: Int, _ fields: SyncFields?) -> SnippetGroup {
        // The group of a snippet whose own isn't known.
        guard let fields else { return SnippetGroup(id: id, name: "Snippets") }
        var group = SnippetGroup(id: id, name: Self.text(fields, "name"))
        group.enabled = fields["enabled"]?.asBool ?? true
        group.onlyIn = Self.onlyIn(fields, device.platform)
        return group
    }

    private static func snippetHere(_ id: Int, _ fields: SyncFields) -> Snippet {
        var s = Snippet(id: id)
        s.abbreviation = text(fields, "abbreviation")
        s.text = text(fields, "text")
        s.expand = ExpandWhen(rawValue: text(fields, "expand"))
        s.pattern = fields["pattern"]?.asBool ?? false
        s.formatted = fields["formatted"]?.asBool ?? false
        return s
    }

    // MARK: - Writing items

    /// Writes what differs between `group` and `was` (or everything, for a new one). A list of
    /// apps is this system's own; without one here, the other system's counts (see `onlyIn`).
    private func write(_ group: SnippetGroup, was: SnippetGroup?, to fields: inout SyncFields) {
        if was?.name != group.name { fields["name"] = .string(group.name) }
        if was?.enabled != group.enabled { fields["enabled"] = .bool(group.enabled) }
        if was?.onlyIn != group.onlyIn, Self.onlyIn(fields, device.platform) != group.onlyIn {
            var byPlatform = fields["onlyIn"]?.asObject ?? [:]
            byPlatform[device.platform] = .array(group.onlyIn.map(JSONValue.string))
            fields["onlyIn"] = .object(byPlatform)
        }
    }

    private static func write(_ s: Snippet, was: Snippet?, to fields: inout SyncFields) {
        if was?.abbreviation != s.abbreviation { fields["abbreviation"] = .string(s.abbreviation) }
        if was?.text != s.text { fields["text"] = .string(s.text) }
        if was == nil || was?.expand != s.expand { fields["expand"] = s.expand.map { .string($0.rawValue) } }
        if was?.pattern != s.pattern { fields["pattern"] = s.pattern ? .bool(true) : nil }
        if was?.formatted != s.formatted { fields["formatted"] = s.formatted ? .bool(true) : nil }
    }

    // MARK: - Places in a list

    /// New places for a list's items, where they need one. `list` has each one's id and whether it
    /// was in this list at the last sync, `was` the list's order then, `place` where the files have
    /// it (0: nowhere) and `end` the last place taken. As little as possible changes: added items
    /// go after the others, and only a list put in another order is numbered again, around what
    /// still fits.
    private static func places(_ list: [(id: Int, old: Bool)], was: [Int], end: Int, place: (Int) -> Int) -> [Int?] {
        let known = list.filter(\.old).map(\.id)
        let present = Set(known)
        let addedLast = !list.drop(while: \.old).contains(where: \.old)
        if known == was.filter(present.contains), addedLast { return added(list, end: end) }
        var last = 0
        return list.map { item in
            let current = place(item.id)
            let new = current <= last ? last + 1 : nil
            last = new ?? current
            return new
        }
    }

    /// A place after `end` for each item that wasn't in the list.
    private static func added(_ list: [(id: Int, old: Bool)], end: Int) -> [Int?] {
        var end = end
        return list.map { item in
            if item.old { return nil }
            end += step
            return end
        }
    }

    // MARK: - Comparing

    /// Whether `snippet` is another one than what had its number: nothing of that is left.
    private static func another(_ snippet: Snippet, _ abbreviation: String, _ text: String) -> Bool {
        let wasEmpty = abbreviation.isEmpty && text.isEmpty
        return !wasEmpty && snippet.abbreviation != abbreviation && snippet.text != text
    }

    /// Whether two libraries hold the same, whatever their ids.
    private static func sameContent(_ a: SnippetLibrary, _ b: SnippetLibrary) -> Bool { a.withoutIDs == b.withoutIDs }

    private mutating func joinLibrary(_ local: SnippetLibrary, _ stamp: SyncStamp, _ newID: () -> String) -> Bool {
        let (mine, matched, dropped) = matchUp(local, stamp)
        return recordLibrary(mine, seen: matched, joining: true, stamp, newID) || dropped
    }

    private mutating func recordSettings(_ local: [String: JSONValue], _ stamp: SyncStamp) -> Bool {
        var changed = false
        for (name, value) in local {
            let synced = doc.settings[name]
            var stamp = stamp
            if let seen = seenSettings?[name] {
                if seen.value == value || (synced != nil && synced?.value == value) { continue }
            } else {
                // Not compared before: the synced one is used, if there is one. Otherwise this one
                // is the first, and loses to a change made anywhere.
                if synced != nil { continue }
                stamp = SyncStamp(at: 0, by: device.id)
            }
            doc.settings[name] = SyncItem(stamp: stamp, value: value)
            changed = true
        }
        return changed
    }

    /// Notes what differs between `local` and `seen`. While joining, `seen` has what matched as it
    /// is here, so only additions differ. True: something did.
    private mutating func recordLibrary(_ local: SnippetLibrary, seen: SnippetLibrary, joining: Bool, _ stamp: SyncStamp, _ newID: () -> String) -> Bool {
        var changed = false
        // One without an id in the files is only here for the snippets in it that have one.
        let wasGroups = Dictionary(seen.groups.filter { groups[$0.id] != nil }.map { ($0.id, $0) }) { $1 }
        var wasSnippets = Dictionary(seen.all.map { ($0.snippet.id, (group: $0.group.id, snippet: $0.snippet)) }) { $1 }

        // Deleted here.
        var here = Set(local.all.map(\.snippet.id))
        // The number of a deleted snippet is given to the next one added. That's not a change of
        // the old one, which another device may delete later.
        var replaced: [Int] = []
        for (_, s) in local.all {
            if let was = wasSnippets[s.id]?.snippet {
                if Self.another(s, was.abbreviation, was.text) {
                    here.remove(s.id)
                    replaced.append(s.id)
                }
            } else if let shared = snippets[s.id] {
                // Numbered by a sync that was cut short before the snippets were saved.
                let fields = doc.snippets[shared]?.value
                if fields == nil || Self.another(s, Self.text(fields, "abbreviation"), Self.text(fields, "text")) {
                    snippets[s.id] = nil
                }
            }
        }
        for id in wasSnippets.keys where !here.contains(id) {
            guard let shared = snippets.removeValue(forKey: id), doc.snippets[shared]?.deleted == false else { continue }
            doc.snippets[shared] = SyncItem(stamp: stamp, deleted: true, value: nil)
            changed = true
        }
        for id in replaced { wasSnippets[id] = nil }
        for g in local.groups where wasGroups[g.id] == nil {
            let fields = groups[g.id].flatMap { doc.groups[$0]?.value }
            if fields == nil || Self.text(fields, "name") != g.name { groups[g.id] = nil }
        }
        for id in wasGroups.keys where local.group(id) == nil {
            guard let shared = groups.removeValue(forKey: id), doc.groups[shared]?.deleted == false else { continue }
            doc.groups[shared]?.stamp = stamp
            doc.groups[shared]?.deleted = true
            changed = true
        }

        // Added or changed here.
        let end = doc.groups.values.filter { !$0.deleted }.map { Self.order($0.value) }.max() ?? 0
        let list = local.groups.map { (id: $0.id, old: wasGroups[$0.id] != nil) }
        let current = groups.mapValues { Self.order(doc.groups[$0]?.value) }
        let newPlaces = joining ? Self.added(list, end: end) : Self.places(list, was: seen.groups.map(\.id), end: end) { current[$0] ?? 0 }
        for (group, newPlace) in zip(local.groups, newPlaces) {
            let was = wasGroups[group.id]
            let shared = groups[group.id] ?? newID()
            groups[group.id] = shared
            let before = doc.groups[shared]?.value ?? [:]
            var fields = before
            write(group, was: was, to: &fields)
            // One that's new here but not in the files is theirs, from a sync that was cut short.
            if let newPlace, was != nil || before.isEmpty { fields["order"] = .int(newPlace) }
            if fields != before {
                doc.groups[shared] = SyncItem(stamp: stamp, value: fields)
                changed = true
            }
        }
        for group in local.groups {
            let sharedGroup = groups[group.id] ?? ""
            let stayed = { (id: Int) in wasSnippets[id]?.group == group.id }
            let list = group.snippets.map { (id: $0.id, old: stayed($0.id)) }
            let was = wasGroups[group.id]?.snippets.map(\.id) ?? []
            let end = doc.snippets.values.filter { !$0.deleted && $0.value != nil && Self.text($0.value, "group") == sharedGroup }
                .map { Self.order($0.value) }.max() ?? 0
            let current = Dictionary(group.snippets.map { ($0.id, Self.order(snippets[$0.id].flatMap { doc.snippets[$0]?.value })) }) { $1 }
            let newPlaces = joining ? Self.added(list, end: end) : Self.places(list, was: was, end: end) { current[$0] ?? 0 }
            for (snippet, newPlace) in zip(group.snippets, newPlaces) {
                let shared = snippets[snippet.id] ?? newID()
                snippets[snippet.id] = shared
                let before = doc.snippets[shared]?.value ?? [:]
                var fields = before
                // Moved here, or new; but not when the files say so already, as above.
                let moved = !stayed(snippet.id) && Self.text(fields, "group") != sharedGroup
                Self.write(snippet, was: wasSnippets[snippet.id]?.snippet, to: &fields)
                if moved { fields["group"] = .string(sharedGroup) }
                if let newPlace, moved || stayed(snippet.id) { fields["order"] = .int(newPlace) }
                if fields != before {
                    doc.snippets[shared] = SyncItem(stamp: stamp, value: fields)
                    changed = true
                }
            }
        }
        return changed
    }

    /// For the first sync: which snippets and groups here are ones already synced. Gives the
    /// library to record, what of it counts as seen (the matching ones, so that the synced ones
    /// replace them), and whether something synced was deleted.
    ///
    /// The examples of a new Drawer make way for real snippets, on either side.
    private mutating func matchUp(_ local: SnippetLibrary, _ stamp: SyncStamp) -> (mine: SnippetLibrary, seen: SnippetLibrary, dropped: Bool) {
        forgetSnippets()
        let examples = SnippetLibrary.starter()
        if Self.sameContent(local, examples), !(doc.groups.isEmpty && doc.snippets.isEmpty) { return (SnippetLibrary(), SnippetLibrary(), false) }
        let synced = libraryHere(SnippetLibrary())
        if Self.sameContent(synced, examples), !local.all.isEmpty {
            forgetSnippets()
            for (id, item) in doc.groups where !item.deleted { doc.groups[id] = SyncItem(stamp: stamp, deleted: true, value: item.value) }
            for (id, item) in doc.snippets where !item.deleted { doc.snippets[id] = SyncItem(stamp: stamp, deleted: true, value: nil) }
            return (local, SnippetLibrary(), true)
        }
        let (groupIDs, snippetIDs) = (groups, snippets)
        (groups, snippets) = ([:], [:])
        var free: [[String]: Int] = [:]
        for (_, s) in synced.all {
            if let identity = SnippetImport.identity(s), free[identity] == nil { free[identity] = s.id }
        }
        var freeGroups = synced.groups
        var seen = SnippetLibrary()
        let bare = { (g: SnippetGroup) in g.name.trimmingCharacters(in: .whitespacesAndNewlines) }
        for group in local.groups {
            let same = freeGroups.firstIndex { bare($0) == bare(group) }.map { freeGroups.remove(at: $0) }
            if let same { groups[group.id] = groupIDs[same.id] }
            var matched = group
            matched.snippets = group.snippets.filter { s in
                guard let same = SnippetImport.identity(s).flatMap({ free.removeValue(forKey: $0) }) else { return false }
                snippets[s.id] = snippetIDs[same]
                return true
            }
            if same != nil || !matched.snippets.isEmpty { seen.groups.append(matched) }
        }
        // A group here whose snippets are all synced ones, kept in other groups, isn't needed.
        var mine = local
        mine.groups = local.groups.filter { g in
            groups[g.id] != nil || g.snippets.isEmpty || !g.snippets.allSatisfy { snippets[$0.id] != nil }
        }
        seen.groups = seen.groups.filter { mine.group($0.id) != nil }
        return (mine, seen, false)
    }

    /// The synced snippets as they are on this Mac, where it has `local` now: the same ids for
    /// those it has, new ones for the rest.
    private mutating func libraryHere(_ local: SnippetLibrary) -> SnippetLibrary {
        let knownGroups = Dictionary(groups.map { ($1, $0) }) { max($0, $1) }
        let knownSnippets = Dictionary(snippets.map { ($1, $0) }) { max($0, $1) }
        let used = local.groups.map(\.id) + local.all.map(\.snippet.id) + groups.keys + snippets.keys
        var next = (used.max() ?? 0) + 1
        func id(_ known: Int?) -> Int {
            if let known { return known }
            defer { next += 1 }
            return next
        }
        var library = SnippetLibrary()
        var (groupIDs, snippetIDs): ([Int: String], [Int: String]) = ([:], [:])
        for shared in sharedGroups {
            var group = groupHere(id(knownGroups[shared.id]), shared.fields)
            groupIDs[group.id] = shared.id
            for item in shared.snippets {
                let snippet = Self.snippetHere(id(knownSnippets[item.id]), item.fields)
                snippetIDs[snippet.id] = item.id
                group.snippets.append(snippet)
            }
            library.groups.append(group)
        }
        (groups, snippets) = (groupIDs, snippetIDs)
        return library
    }

    /// What has to change on this Mac for it to have what's in `doc`.
    private mutating func plan(_ local: SyncLocal) -> SyncPlan {
        var plan = SyncPlan()
        if !snippetsOff {
            let library = libraryHere(local.library)
            if library != local.library {
                struct Placed: Equatable { var group: Int; var snippet: Snippet }
                let placed = { (l: SnippetLibrary) in Dictionary(l.all.map { ($0.snippet.id, Placed(group: $0.group.id, snippet: $0.snippet)) }) { a, _ in a } }
                let (new, old) = (placed(library), placed(local.library))
                for id in Set(new.keys).union(old.keys) where new[id] != old[id] {
                    plan.snippetsChanged += 1
                    if let by = snippets[id].flatMap({ doc.snippets[$0]?.stamp.by }) { plan.from.insert(by) }
                }
                plan.library = library
            }
        }
        if !settingsOff {
            for (name, here) in local.settings {
                guard let item = doc.settings[name], let value = item.value, value != here, seenSettings?[name]?.stamp != item.stamp else { continue }
                plan.settings[name] = value
                plan.from.insert(item.stamp.by)
            }
        }
        return plan
    }
}

extension SnippetLibrary {
    /// To compare what's in it: each device numbers its own.
    var withoutIDs: SnippetLibrary {
        var plain = self
        for g in plain.groups.indices {
            plain.groups[g].id = 0
            for s in plain.groups[g].snippets.indices { plain.groups[g].snippets[s].id = 0 }
        }
        return plain
    }
}
