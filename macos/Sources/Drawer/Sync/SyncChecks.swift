import CryptoKit
import Foundation

/// `Drawer --debug-sync-checks`: sync without UI. It runs `shared/sync-cases.json`, which the
/// Windows app runs too (`sync/cases.rs`), random changes on three devices, and two Macs that sync
/// through a pretend Google on this Mac. Settings go to the harness's own defaults, and are put back.
@MainActor
enum SyncChecks {
    private static var failures = 0
    private static var count = 0

    private struct Failed: Error, CustomStringConvertible { var description: String }

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok { failures += 1; print("FAIL \(what) (line \(line))") }
    }

    private static func same<T: Equatable>(_ is: T, _ expected: T, _ what: String, line: Int = #line) {
        check(`is` == expected, "\(what): \(`is`), not \(expected)", line: line)
    }

    private nonisolated static func need(_ ok: Bool, _ what: @autoclosure () -> String) throws {
        if !ok { throw Failed(description: what()) }
    }

    private nonisolated static func some<T>(_ value: T?, _ what: String) throws -> T {
        guard let value else { throw Failed(description: "no \(what)") }
        return value
    }

    /// `cases`: the file, when Drawer isn't run from the repo or from `macos/`.
    static func run(cases: String?) -> Bool {
        let paths = [cases, "../shared/sync-cases.json", "shared/sync-cases.json"].compactMap { $0 }
        let parts: [(String, () throws -> Void)] = [
            ("the shared cases", { try sharedCases(paths) }), ("random changes", { try randomChanges(seeds: 100) }), ("the format", { try theFormat() }),
            ("the copies", { try theCopies() }), ("the settings", { settings() }), ("times", { times() }), ("two Macs", { try twoMacs() }),
        ]
        for (name, part) in parts {
            let start = Date()
            do { try part() } catch { check(false, "\(name): \(error)") }
            print("\(name): \(String(format: "%.1f", -start.timeIntervalSinceNow)) s")
        }
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    // MARK: - Made-up devices

    /// What's on a device, what it remembers, and its clock.
    private struct Machine {
        enum Stop: String { case beforeSnippets = "before saving the snippets", afterSnippets = "after saving the snippets" }

        var state: SyncState
        var local = SyncLocal()
        var clock = 0
        /// Settings it uses another value for than the synced one.
        var uses: [String: JSONValue] = [:]
        var ids = 0
        var copy: SyncLocal?

        /// Saving and loading what it remembers, as between two starts of Drawer.
        private mutating func restart() throws {
            state = try JSONDecoder().decode(SyncState.self, from: JSONEncoder().encode(state))
        }

        mutating func record(_ now: Int) throws {
            var made = ids
            let id = state.device.id
            state.record(local, now: UInt64(now + clock)) { made += 1; return "\(id)-\(made)" }
            ids = made
            try restart()
        }

        /// True: something changed here. `stop`: where Drawer is stopped halfway.
        mutating func sync(_ now: Int, _ cloud: inout [String: Data], stop: Stop? = nil) throws -> Bool {
            let id = state.device.id
            let others = try cloud.filter { $0.key != id }.sorted { $0.key < $1.key }.map { try SyncFile.decode($0.value).doc }
            var made = ids
            let plan = state.sync(local, others: others, now: UInt64(now + clock)) { made += 1; return "\(id)-\(made)" }
            ids = made
            try restart()
            if stop == .beforeSnippets { return true }
            if let library = plan.library { local.library = library }
            for (name, value) in plan.settings { local.settings[name] = uses[name] ?? value }
            if stop == .afterSnippets { return true }
            state.done(local)
            if state.dirty {
                cloud[id] = try SyncFile(device: state.device, synced: UInt64(now + clock), doc: state.doc).encoded()
                state.dirty = false
            }
            try restart()
            return !plan.isEmpty
        }

        func snippet(_ abbreviation: String) throws -> Int {
            try some(local.library.all.first { $0.snippet.abbreviation == abbreviation }?.snippet.id, abbreviation)
        }

        func group(_ name: String) -> Int? { local.library.groups.first { $0.name == name }?.id }
    }

    /// Every device syncs until nothing changes. That has to take two rounds at most, and then
    /// nobody has anything to send.
    private static func settle(_ machines: inout [String: Machine], _ now: Int, _ cloud: inout [String: Data]) throws {
        let names = machines.keys.sorted()
        for _ in 0..<2 { for name in names { _ = try machines[name]!.sync(now, &cloud) } }
        let before = cloud
        for name in names {
            let changed = try machines[name]!.sync(now, &cloud)
            try need(!changed, "\(name) still changes")
        }
        try need(cloud == before, "files still change")
    }

    // MARK: - The shared cases

    private static func sharedCases(_ paths: [String]) throws {
        let data = try some(paths.lazy.compactMap { FileManager.default.contents(atPath: $0) }.first, "sync-cases.json: run this in the repo, or give its path")
        let cases = try some(JSONDecoder().decode(JSONValue.self, from: data)["cases"]?.asArray, "cases")
        check(cases.count > 20, "all the cases are read")
        for one in cases {
            let name = one["name"]?.asString ?? "?"
            do { try run(one); check(true, name) } catch { check(false, "“\(name)”: \(error)") }
        }
    }

    private static func library(_ from: JSONValue?) throws -> SnippetLibrary {
        if from?.asString == "examples" { return .starter() }
        var library = SnippetLibrary()
        for g in from?.asArray ?? [] {
            let id = library.addGroup(try some(g["group"]?.asString, "group's name"))
            for s in g["snippets"]?.asArray ?? [] {
                let parts = try some(s.asArray, "snippet")
                let snippet = library.addSnippet(to: id)
                var fields = parts.count > 2 ? parts[2].asObject ?? [:] : [:]
                (fields["id"], fields["abbreviation"], fields["text"]) = (.int(snippet), parts[0], parts[1])
                let made = try some(JSONValue.object(fields).read(Snippet.self), "snippet from \(fields)")
                library.updateSnippet(snippet) { $0 = made }
            }
            library.updateGroup(id) { $0.enabled = g["enabled"]?.asBool ?? true; $0.onlyIn = strings(g["onlyIn"]) }
        }
        return library
    }

    private static func strings(_ from: JSONValue?) -> [String] { (from?.asArray ?? []).compactMap(\.asString) }

    private static func run(_ one: JSONValue) throws {
        var machines: [String: Machine] = [:]
        for (name, d) in try some(one["devices"]?.asObject, "devices") {
            let device = SyncDevice(id: name, name: name, platform: try some(d["platform"]?.asString, "platform"))
            machines[name] = Machine(state: SyncState(device: device), local: SyncLocal(library: try library(d["library"]), settings: d["settings"]?.asObject ?? [:]),
                                     clock: d["clock"]?.asInt ?? 0, uses: d["uses"]?.asObject ?? [:])
        }
        var cloud: [String: Data] = [:]
        var now = 1_000_000_000
        for (i, step) in try some(one["steps"]?.asArray, "steps").enumerated() {
            now += 1000
            do {
                if try !everywhere(step, now, &machines, &cloud) {
                    let on = try some(step["on"]?.asString, "on")
                    var m = try some(machines[on], on)
                    try run(step, on: &m, now, &cloud)
                    machines[on] = m
                }
            } catch {
                throw Failed(description: "step \(i + 1) (\(step["do"]?.asString ?? "?")): \(error)")
            }
        }
    }

    /// The steps that aren't on one device. False: this one is.
    private static func everywhere(_ step: JSONValue, _ now: Int, _ machines: inout [String: Machine], _ cloud: inout [String: Data]) throws -> Bool {
        func s(_ name: String) throws -> String { try some(step[name]?.asString, name) }
        switch try s("do") {
        case "settle": try settle(&machines, now, &cloud)
        case "removeFile": _ = try some(cloud.removeValue(forKey: s("of")), "file")
        case "putFile": cloud[try s("of")] = try JSONEncoder().encode(some(step["file"], "file"))
        case "expectFile":
            let file = try JSONDecoder().decode(JSONValue.self, from: some(cloud[s("of")], "file"))
            let value = try file[s("kind")]?[s("id")]?["value"]
            try need(value ?? .null == step["value"] ?? .null, "\(String(describing: value))")
        case "expectNowhere":
            let text = try s("text")
            try need(cloud.values.allSatisfy { !String(decoding: $0, as: UTF8.self).contains(text) }, "\(text) is there")
        default: return false
        }
        return true
    }

    private static func run(_ step: JSONValue, on m: inout Machine, _ now: Int, _ cloud: inout [String: Data]) throws {
        func s(_ name: String) throws -> String { try some(step[name]?.asString, name) }
        func group() throws -> Int { try some(m.group(s("group")), "that group") }
        switch try s("do") {
        case "sync": _ = try m.sync(now, &cloud, stop: step["stop"].map { try some($0.asString.flatMap(Machine.Stop.init(rawValue:)), "such stop") })
        case "record":
            let before = m.state.doc
            try m.record(now)
            try need(step["expectNothing"] == nil || m.state.doc == before, "something was noted")
        case "set":
            let text = try s("text")
            m.local.library.updateSnippet(try m.snippet(s("snippet"))) { $0.text = text }
        case "add":
            let group = try m.group(s("group")) ?? m.local.library.addGroup(s("group"))
            let id = m.local.library.addSnippet(to: group)
            let (abbreviation, text) = (try s("snippet"), try s("text"))
            m.local.library.updateSnippet(id) { $0.abbreviation = abbreviation; $0.text = text }
        case "delete": m.local.library.deleteSnippet(try m.snippet(s("snippet")))
        case "move": m.local.library.moveSnippet(try m.snippet(s("snippet")), to: try group())
        case "reverse":
            m.local.library.groups.reverse()
            for g in m.local.library.groups.indices { m.local.library.groups[g].snippets.reverse() }
        case "deleteGroup": m.local.library.deleteGroup(try group())
        case "setGroup":
            m.local.library.updateGroup(try group()) {
                $0.name = step["name"]?.asString ?? $0.name
                $0.enabled = step["enabled"]?.asBool ?? $0.enabled
                if step["onlyIn"]?.asArray != nil { $0.onlyIn = strings(step["onlyIn"]) }
            }
        case "setting": m.local.settings[try s("name")] = step["value"] ?? .null
        case "switch":
            let on = try some(step["to"]?.asBool, "to")
            if try s("part") == "snippets" { m.state.syncSnippets(on) } else { m.state.syncSettings(on) }
        case "lose":
            m.local = SyncLocal(library: .starter(), settings: step["settings"]?.asObject ?? [:])
            m.state.forgetSnippets()
            m.state.forgetSettings()
        case "keepCopy": m.copy = m.local
        case "restoreCopy": m.local = try some(m.copy, "copy")
        case "expect":
            if step["library"]?.asArray != nil {
                let expected = try library(step["library"]).withoutIDs
                try need(m.local.library.withoutIDs == expected, "\(m.local.library.withoutIDs), not \(expected)")
            }
            if let settings = step["settings"]?.asObject { try need(m.local.settings == settings, "\(m.local.settings)") }
        case "expectJoining":
            let before = m.state
            let joining = m.state.preview(m.local, others: try cloud.values.map { try SyncFile.decode($0).doc })
            let expected = SyncJoining(synced: step["synced"]?.asInt ?? 0, here: step["here"]?.asInt ?? 0, after: step["after"]?.asInt ?? 0, replaced: strings(step["replaced"]))
            try need(joining == expected, "\(joining)")
            try need(m.state == before, "a preview changed something")
        case let other: throw Failed(description: "no step “\(other)”")
        }
    }

    // MARK: - Random changes

    /// Random changes on three devices, noted and synced at random, some syncs cut short: everyone
    /// ends up with the same, and a snippet nobody deleted is never lost.
    private static func randomChanges(seeds: Int) throws {
        for seed in 1...seeds {
            var x = UInt64(seed) &* 0x9E37_79B9_7F4A_7C15
            func random(_ below: Int) -> Int {
                x ^= x << 13
                x ^= x >> 7
                x ^= x << 17
                return Int((x >> 16) % UInt64(below))
            }
            var machines: [String: Machine] = [:]
            for (name, clock) in [("a", 0), ("b", -50_000), ("c", 70_000)] {
                machines[name] = Machine(state: SyncState(device: SyncDevice(id: name, name: name, platform: "mac")), clock: clock)
            }
            var cloud: [String: Data] = [:]
            var now = 1_000_000_000, made = 0
            var deleted: Set<String> = []
            try settle(&machines, now, &cloud)
            for _ in 0..<60 {
                now += random(5000)
                let name = ["a", "b", "c"][random(3)]
                var m = machines[name]!
                let all = m.local.library.all.map(\.snippet), groups = m.local.library.groups.map(\.id)
                let picked = all.isEmpty ? nil : all[random(all.count)]
                let group = groups.isEmpty ? nil : groups[random(groups.count)]
                switch (random(12), picked, group) {
                case (0...2, _, _):
                    let id = m.local.library.addSnippet(to: group ?? m.local.library.addGroup("First"))
                    made += 1
                    m.local.library.updateSnippet(id) { $0.abbreviation = ";\(made)"; $0.text = "made \(made)" }
                case (3, _, _): _ = m.local.library.addGroup("Group \(now)")
                case (4, let s?, _): m.local.library.updateSnippet(s.id) { $0.text = "text \(now)" }
                case (5, let s?, _):
                    deleted.insert(s.abbreviation)
                    m.local.library.deleteSnippet(s.id)
                case (6, let s?, let group?): m.local.library.moveSnippet(s.id, to: group)
                case (7, _, let group?) where random(3) == 0:
                    deleted.formUnion(m.local.library.group(group)!.snippets.map(\.abbreviation))
                    m.local.library.deleteGroup(group)
                case (8, _, _): m.local.library.groups.reverse()
                case (9, _, _): try m.record(now)
                case (10, _, _): _ = try m.sync(now, &cloud, stop: random(2) == 0 ? .beforeSnippets : .afterSnippets)
                default: _ = try m.sync(now, &cloud)
                }
                machines[name] = m
            }
            do {
                try settle(&machines, now + 200_000, &cloud)
                let all = machines.values.map(\.local.library.withoutIDs)
                try need(all[0] == all[1] && all[1] == all[2], "they differ")
                let left = all[0].all.map(\.snippet.abbreviation)
                try need(Set(left).count == left.count, "something is there twice")
                for n in 1...max(made, 1) where made > 0 { try need(left.contains(";\(n)") || deleted.contains(";\(n)"), ";\(n) is lost") }
                check(true, "random changes")
            } catch {
                check(false, "random changes, seed \(seed): \(error)")
            }
        }
    }

    // MARK: - The files

    private static func theFormat() throws {
        func item(_ at: UInt64, _ by: String, _ value: String) -> SyncItem<JSONValue> { SyncItem(stamp: SyncStamp(at: at, by: by), value: .string(value)) }
        func doc(_ item: SyncItem<JSONValue>) -> SyncDoc { var doc = SyncDoc(); doc.settings["a"] = item; return doc }
        let docs = [item(5, "a", "first"), item(9, "a", "tie, lower id"), item(9, "b", "tie, higher id"), item(7, "c", "older")].map(doc)
        for order in [[0, 1, 2, 3], [3, 2, 1, 0], [2, 0, 3, 1]] {
            var all = SyncDoc()
            for i in order { _ = all.merge(docs[i]) }
            same(all.settings["a"]?.value, .string("tie, higher id"), "the newest wins in any order")
            check(!all.merge(docs[2]), "nothing new the second time")
        }
        same([doc(item(500, "x", "")).nextTime(900), doc(item(500, "x", "")).nextTime(100), SyncDoc().nextTime(0)], [900, 501, 0], "a clock that's behind still wins")

        // Written by the Windows app (its test has this text).
        let windows = #"{"format":"drawer-sync","version":1,"device":{"id":"x","name":"PC","platform":"windows"},"synced":7,"groups":{},"snippets":{},"settings":{"a":{"at":5,"by":"x","value":"y"}}}"#
        let file = SyncFile(device: SyncDevice(id: "x", name: "PC", platform: "windows"), synced: 7, doc: doc(item(5, "x", "y")))
        same(try SyncFile.decode(Data(windows.utf8)), file, "the Windows app's file")
        same(try JSONDecoder().decode(JSONValue.self, from: file.encoded()), try JSONDecoder().decode(JSONValue.self, from: Data(windows.utf8)), "ours is the same")
        func refused(_ from: String, _ to: String) -> SyncFile.Unreadable? {
            do { _ = try SyncFile.decode(Data(windows.replacingOccurrences(of: from, with: to).utf8)); return nil } catch { return error as? SyncFile.Unreadable }
        }
        same(refused(#""version":1"#, #""version":2"#), .newer, "a newer version")
        same(refused("drawer-sync", "drawer-export"), .damaged, "another file")
        same(refused(#""at":5"#, #""at":9007199254740992"#), .damaged, "a time with none after it")
        same(refused(#""at":5"#, #""at":-5"#), .damaged, "a time before 1970")
        same(refused(windows, ""), .damaged, "an empty file")
    }

    private static func folder(_ name: String) -> URL {
        FileManager.default.temporaryDirectory.appendingPathComponent("drawer-sync-checks-\(ProcessInfo.processInfo.processIdentifier)/\(name)")
    }

    private static func theCopies() throws {
        let hour: UInt64 = 60 * 60 * 1000
        let copies = SyncCopies(folder: folder("copies"))
        defer { try? FileManager.default.removeItem(at: copies.folder) }
        check(copies.all.isEmpty, "none at first")
        let local = SyncLocal(library: .starter(), settings: ["appearance": .string("dark")])
        try copies.add(local, why: "Before one.", now: 40 * 24 * hour)
        try copies.add(SyncLocal(), why: "Before two.", now: 40 * 24 * hour)
        let notes = copies.folder.appendingPathComponent("notes.json")
        try Data("mine".utf8).write(to: notes)
        same(copies.all.map(\.why), ["Before two.", "Before one."], "two at the same time are both kept")
        same(copies.all.last?.local, local, "it comes back as it was")
        try copies.add(local, why: "Later.", now: 80 * 24 * hour)
        same(copies.all.count, 1, "after 30 days they go")
        check(FileManager.default.fileExists(atPath: notes.path), "nothing else does")
        let now = 100 * 24 * hour, old = now - 72 * hour
        let times = [now - 31 * 24 * hour, old, old + 1, old + hour - 1, old + hour, now - hour, now - hour + 1, now]
        same(SyncCopies.tooOld(times, now: now), [times[0], old + 1, old + hour - 1], "after two days the first of each hour stays")
    }

    private static func settings() {
        let prefs = Preferences.shared, clip = ClipmarkSettings.shared, record = ScreenmarkSettings.shared
        let before = SyncSettings.gather()
        let private_ = (prefs.saveFolderPath, record.microphone)
        defer {
            SyncSettings.apply(before, clips: 0)
            (prefs.saveFolderPath, record.microphone) = private_
            same(SyncSettings.gather(), before, "the harness's settings are back")
        }
        prefs.appearance = .dark
        prefs.playSound = false
        prefs.shortcuts[.area] = nil
        prefs.saveFolderPath = "/Elsewhere"
        (clip.ignoredApps, clip.textActions, record.fps, record.microphone) = (["Secret App"], false, 30, true)
        let all = SyncSettings.gather()
        let text = (try? JSONEncoder().encode(all)).map { String(decoding: $0, as: UTF8.self) } ?? ""
        for name in ["Elsewhere", "aveFolder", "microphone", "camera", "paused", "\"tools\""] { check(!text.contains(name), "\(name) stays here: \(text)") }
        same(all["mac.shortcuts"]?["area"], .null, "a removed shortcut is there as removed")
        // Another Mac's, with other choices.
        (prefs.appearance, prefs.playSound, prefs.shortcuts, clip.ignoredApps, clip.textActions, record.fps) = (.light, true, [:], [], true, 60)
        prefs.saveFolderPath = "/Here"
        record.microphone = false
        SyncSettings.apply(all, clips: 0)
        same(SyncSettings.gather(), all, "the same afterwards")
        check(prefs.saveFolderPath == "/Here" && !record.microphone, "what belongs to this Mac stays")
        let most = ClipmarkSettings.maxClipsChoices.last!
        SyncSettings.apply(["maxClips": .int(ClipmarkSettings.maxClipsChoices[0])], clips: most)
        same(clip.maxClips, most, "a smaller limit deletes no clip")
        SyncSettings.apply(all, clips: 0)

        let odd: [String: JSONValue] = [
            "appearance": .string("sepia"), "playSound": .string("loud"), "defaultTool": .int(7), "brandNew": .int(1), "maxClips": .string("many"),
            "tools": .object(["cropmark": .bool(false)]), "windows.shortcuts": .object([:]), "mac.somethingNew": .bool(true),
            "mac.textActions": .string("maybe"), "mac.recording": .object(["fps": .string("fast")]),
            "mac.shortcuts": .object(["newCommand": .null, "area": .string("?")]), "mac": .object(["saveFolder": .string("/tmp")]),
        ]
        SyncSettings.apply(odd, clips: 0)
        same(SyncSettings.gather(), all, "what this version can't use is left alone")
    }

    private static func times() {
        let minute: UInt64 = 60_000
        same([syncAgo(0, now: 30_000), syncAgo(0, now: minute), syncAgo(0, now: 59 * minute), syncAgo(0, now: 60 * minute), syncAgo(0, now: 49 * 60 * minute), syncAgo(9, now: 0)],
             ["just now", "1 minute ago", "59 minutes ago", "1 hour ago", "2 days ago", "just now"], "times read as people say them")
    }

    // MARK: - Two Macs

    /// Google, as far as Drawer uses it, on this Mac.
    private final class PretendGoogle: @unchecked Sendable {
        struct Drive {
            var files: [String: (text: Data, version: Int)] = [:]
            var made = 0
            /// The PKCE challenge of the sign-in under way.
            var challenge = ""
            /// Google wants the person to sign in again.
            var signedOut = false
            /// Access keys given out; only the last works.
            var keys = 0
            var broken = false
            /// What Drawer asked for that it shouldn't have.
            var wrong: [String] = []
            var stopped = false
        }

        private let server: LocalServer
        private let lock = NSLock()
        private var drive = Drive()

        init() throws {
            server = try LocalServer()
            Thread.detachNewThread { [self] in
                while !with({ $0.stopped }) {
                    if let request = server.next(milliseconds: 100) { with { Self.serve(request, &$0) } }
                }
            }
        }

        @discardableResult func with<T>(_ body: (inout Drive) -> T) -> T { lock.withLock { body(&drive) } }

        var service: GoogleService {
            let at = "http://127.0.0.1:\(server.port)"
            return GoogleService(signIn: "\(at)/auth", token: "\(at)/token", api: at, id: "the id", secret: "the secret")
        }

        private static func serve(_ request: LocalServer.Request, _ d: inout Drive) {
            let (status, answer) = reply(request, &d)
            request.answer("\(status) x", type: "application/json", answer)
        }

        private static func reply(_ request: LocalServer.Request, _ d: inout Drive) -> (Int, Data) {
            func json(_ value: JSONValue) -> Data { (try? JSONEncoder().encode(value)) ?? Data() }
            func place(_ id: String, _ version: Int) -> JSONValue { .object(["id": .string(id), "modifiedTime": .string("time \(version)")]) }
            let parts = request.target.split(separator: "?", maxSplits: 1).map(String.init)
            let path = parts[0], query = parts.count > 1 ? parts[1] : "", id = String(path.split(separator: "/").last ?? "")
            if path == "/token" {
                let fields = SyncChecks.fields(String(decoding: request.body, as: UTF8.self))
                if fields["client_id"] != "the%20id" || fields["client_secret"] != "the%20secret" { d.wrong.append("the client") }
                if let verifier = fields["code_verifier"] {
                    let proof = Data(SHA256.hash(data: Data(verifier.utf8))).base64EncodedString()
                        .replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
                    if proof != d.challenge || fields["code"] != "a%2Fcode" { d.wrong.append("the proof or the code") }
                    d.signedOut = false
                }
                d.keys += 1
                if d.signedOut { return (400, json(.object(["error": .string("invalid_grant")]))) }
                return (200, json(.object(["access_token": .string("key \(d.keys)"), "refresh_token": .string("a refresh key"), "scope": .string(GoogleService.scope)])))
            }
            if d.broken { return (503, Data()) }
            guard request.head.components(separatedBy: "\r\n").contains("Authorization: Bearer key \(d.keys)") else { return (401, Data()) }
            switch (request.method, path) {
            case ("GET", "/drive/v3/about"): return (200, json(.object(["user": .object(["emailAddress": .string("alex@example.com")])])))
            case ("GET", "/drive/v3/files"):
                if !query.contains("spaces=appDataFolder") { d.wrong.append("files outside Drawer's folder") }
                return (200, json(.object(["files": .array(d.files.sorted { $0.key < $1.key }.map { place($0.key, $0.value.version) })])))
            case ("POST", _):
                let parts = String(decoding: request.body, as: UTF8.self).components(separatedBy: "\r\n\r\n").map { $0.components(separatedBy: "\r\n--")[0] }
                guard parts.count == 3 else { d.wrong.append("a file in \(parts.count) parts"); return (400, Data()) }
                let about = try? JSONDecoder().decode(JSONValue.self, from: Data(parts[1].utf8))
                if about?["parents"] != .array([.string("appDataFolder")]) { d.wrong.append("a file outside Drawer's folder") }
                d.made += 1
                d.files["file\(d.made)"] = (Data(parts[2].utf8), 1)
                return (200, json(place("file\(d.made)", 1)))
            case ("PATCH", _):
                guard let file = d.files[id] else { return (404, Data()) }
                d.files[id] = (request.body, file.version + 1)
                return (200, json(place(id, file.version + 1)))
            case ("GET", _): return d.files[id].map { (200, $0.text) } ?? (404, Data())
            case ("DELETE", _):
                d.files[id] = nil
                return (204, Data())
            default: return (404, Data())
            }
        }
    }

    /// An address's or a form's fields, as they were sent.
    private nonisolated static func fields(_ text: String) -> [String: String] {
        var fields: [String: String] = [:]
        for pair in text.split(whereSeparator: { $0 == "?" || $0 == "&" }) {
            let parts = pair.split(separator: "=", maxSplits: 1)
            if parts.count == 2 { fields[String(parts[0])] = String(parts[1]) }
        }
        return fields
    }

    /// Runs what's waiting on the main thread until `done`.
    private static func wait(_ what: String, seconds: TimeInterval = 20, _ done: () -> Bool) throws {
        let until = Date().addingTimeInterval(seconds)
        while !done() {
            try need(Date() < until, "waited \(seconds) s for \(what)")
            RunLoop.main.run(until: Date().addingTimeInterval(0.01))
        }
    }

    /// One Mac: its snippets and settings in memory, what sync keeps in a temporary folder.
    @MainActor
    private final class Mac {
        var local = SyncLocal(library: .starter(), settings: ["appearance": .string("system")])
        var readable = true
        let folder: URL
        let key = SymmetricKey(size: .bits256)
        let google: PretendGoogle
        private(set) var sync: SyncController!

        init(_ name: String, _ google: PretendGoogle) {
            folder = SyncChecks.folder(name)
            self.google = google
            restart()
        }

        /// Drawer quits and starts again, maybe on another Mac.
        func restart(on machine: String = "one") {
            sync = SyncController(folder: folder, service: google.service, key: key, tools: .init(
                local: { [unowned self] in readable ? local : nil },
                apply: { [unowned self] library, settings in
                    if let library { local.library = library }
                    local.settings.merge(settings) { $1 }
                },
                save: {}), machine: machine)
            sync.open = { _ in true }
        }

        func finish() throws { try wait("an answer") { !sync.busy } }

        func now() throws { sync.syncNow(); try finish() }

        /// The person signs in in the browser. Gives the page it ends on.
        func signIn(_ says: String) throws -> String {
            sync.connect()
            let field = SyncChecks.fields(try some(sync.address, "address"))
            same(field["scope"], "https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fdrive.appdata", "Drawer asks for its own folder only")
            google.with { $0.challenge = field["code_challenge"] ?? "" }
            let back = try some(field["redirect_uri"]?.removingPercentEncoding, "address to come back to")
            func visit(_ path: String) throws -> (Int, String) {
                var page: (Int, String)?
                Task {
                    let answer = try? await GoogleService.send("GET", back + path)
                    page = (answer?.status ?? 0, String(decoding: answer?.body ?? Data(), as: UTF8.self))
                }
                try wait("the page") { page != nil }
                return page!
            }
            same(try visit("/favicon.ico").0, 404, "a browser asking for an icon")
            same(try visit("/?state=made-up&code=stolen").0, 404, "only an answer to this sign-in counts")
            let page = try visit("/?state=\(field["state"] ?? "")&\(says)").1
            try finish()
            return page
        }

        func add(_ abbreviation: String, _ text: String) {
            let id = local.library.addSnippet(to: nil)
            local.library.updateSnippet(id) { $0.abbreviation = abbreviation; $0.text = text }
        }

        func has(_ abbreviation: String) -> String? { local.library.all.first { $0.snippet.abbreviation == abbreviation }?.snippet.text }
    }

    private static func twoMacs() throws {
        let google = try PretendGoogle()
        defer {
            google.with { $0.stopped = true }
            try? FileManager.default.removeItem(at: folder("desk").deletingLastPathComponent())
        }
        let desk = Mac("desk", google), laptop = Mac("laptop", google)
        desk.add(";addr", "1 Synced Street")
        desk.local.settings["appearance"] = .string("dark")

        // Saying no changes nothing.
        check(try desk.signIn("error=access_denied").contains("isn't connected"), "the page says it isn't connected")
        check(desk.sync.view == .off && desk.sync.problem == nil, "saying no: \(desk.sync.view), \(desk.sync.problem ?? "no problem")")
        // Or cancelling in Drawer.
        desk.sync.connect()
        desk.sync.cancel()
        check(desk.sync.view == .off && !desk.sync.busy, "cancelled")
        // The first device starts straight away.
        check(try desk.signIn("code=a%2Fcode&scope=x").contains("Drawer is connected"), "the page says it's connected")
        check(desk.sync.view == .on(busy: false) && desk.sync.account == "alex@example.com" && desk.sync.problem == nil, "on: \(desk.sync.view), \(desk.sync.problem ?? "")")
        same(google.with { $0.files.count }, 1, "its file")
        let sealed = desk.folder.appendingPathComponent("google.dat")
        check(try Data(contentsOf: sealed).range(of: Data("refresh".utf8)) == nil, "the key isn't readable on disk")
        same(try FileManager.default.attributesOfItem(atPath: sealed.path)[.posixPermissions] as? Int, 0o600, "nor is the file by others")

        // The second one says first what will happen.
        laptop.add(";addr", "2 Laptop Lane")
        laptop.add(";mine", "only here")
        _ = try laptop.signIn("code=a%2Fcode")
        guard case .found(_, _, let joining) = laptop.sync.view else { throw Failed(description: "found: \(laptop.sync.view), \(laptop.sync.problem ?? "")") }
        same(joining, SyncJoining(synced: 6, here: 7, after: 7, replaced: [";addr"]), "what joining does")
        check(laptop.has(";addr") == "2 Laptop Lane" && google.with { $0.files.count } == 1, "nothing yet")
        laptop.sync.join()
        try laptop.finish()
        same([laptop.has(";addr"), laptop.has(";mine")], ["1 Synced Street", "only here"], "joined")
        same(laptop.local.settings["appearance"], .string("dark"), "its settings")
        same(laptop.sync.versions.first?.why, "Before sync was turned on.", "a copy first")
        same(laptop.sync.devices.count, 2, "both devices")

        // A change is noticed, and reaches the other after a restart.
        laptop.add(";new", "from the laptop")
        laptop.sync.noteChanges()
        check(laptop.sync.hasUnsent, "to be sent")
        laptop.restart()
        check(laptop.sync.hasUnsent && laptop.sync.view == .on(busy: false), "still to be sent")
        try laptop.now()
        check(!laptop.sync.hasUnsent, "sent")
        try desk.now()
        same([desk.has(";new"), desk.has(";mine")], ["from the laptop", "only here"], "it's on the other")
        let copies = desk.sync.versions
        check(copies.first?.why.contains("changed 2 snippets.") == true, "\(copies)")
        func writes() -> Int { google.with { $0.files.values.map(\.version).reduce(0, +) } }
        try laptop.now()
        try desk.now()
        let before = writes()
        try laptop.now()
        try desk.now()
        same(writes(), before, "nothing changed, nothing written")

        // Going back counts as the newest change.
        desk.sync.restore(try some(copies.first?.at, "copy"))
        try desk.finish()
        try desk.now()
        try laptop.now()
        check(desk.has(";new") == nil && laptop.has(";new") == nil && laptop.has(";addr") != nil, "restored on both")

        // Trouble: nothing is lost, and it goes on afterwards.
        google.with { $0.broken = true }
        desk.add(";late", "while Drive was down")
        desk.sync.noteChanges()
        try desk.now()
        check(desk.sync.problem?.contains("503") == true && desk.sync.hasUnsent, "it says so: \(desk.sync.problem ?? "")")
        google.with { ($0.broken, $0.signedOut) = (false, true); $0.keys += 1 }
        try desk.now()
        check(desk.sync.view == .signIn, "Google wants a new sign-in: \(desk.sync.view)")
        _ = try desk.signIn("code=a%2Fcode")
        check(desk.sync.view == .on(busy: false) && desk.sync.problem == nil, "it goes on where it was: \(desk.sync.view), \(desk.sync.problem ?? "")")
        try laptop.now()
        same(laptop.has(";late"), "while Drive was down", "nothing was lost")
        same(google.with { $0.files.count }, 2, "still a file each")

        // Snippets that can't be read aren't taken for deleted ones.
        laptop.readable = false
        try laptop.now()
        check(laptop.sync.problem?.contains("can't be read") == true, "\(laptop.sync.problem ?? "no problem")")
        laptop.readable = true
        try laptop.now()
        check(laptop.sync.problem == nil && laptop.has(";late") != nil, "it goes on")

        // Moved to a new Mac while the old one goes on: a device of its own, with nothing twice.
        laptop.restart(on: "another")
        try laptop.now()
        same(google.with { $0.files.count }, 3, "a file of its own")
        same(laptop.local.library.all.count, desk.local.library.all.count, "the same snippets")
        laptop.restart(on: "another")
        try laptop.now()
        same(google.with { $0.files.count }, 3, "only once")

        // Leaving keeps what's here. The others go on.
        laptop.sync.disconnect(delete: false)
        check(laptop.sync.view == .off && laptop.has(";late") != nil, "left")
        check(!FileManager.default.fileExists(atPath: laptop.folder.appendingPathComponent("google.dat").path) && !laptop.sync.versions.isEmpty, "the copies stay")
        for _ in 0..<50 where desk.sync.devices.count > 2 {
            RunLoop.main.run(until: Date().addingTimeInterval(0.02))
            try desk.now()
        }
        same(desk.sync.devices.count, 2, "it's no longer listed (the Mac it was moved from is)")
        desk.sync.disconnect(delete: true)
        try desk.finish()
        check(desk.sync.view == .off && google.with { $0.files.isEmpty } && desk.has(";late") != nil, "the copy in Drive is deleted, the snippets stay")
        same(google.with { $0.wrong }, [], "what Google was asked")
    }
}
