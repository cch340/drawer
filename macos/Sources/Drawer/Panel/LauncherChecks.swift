import AppKit
import Carbon.HIToolbox
import Foundation

/// `Drawer --debug-launcher-checks`: Drawer's panel without UI (the Windows app's tests in
/// `drawer/src/launcher.rs`, ported, plus its keys and Tilemark), and what it finds and works out
/// (`shared/panel-cases.json`). Prints each failure and a RESULT line.
@MainActor
enum LauncherChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok { failures += 1; print("FAIL \(what) (LauncherChecks.swift:\(line))") }
    }

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String = "", line: Int = #line) {
        check(a == b, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", line: line)
    }

    /// `cases`: the file, when Drawer isn't run from the repo or from `macos/`.
    static func run(cases: String?) -> Bool {
        shared(cases)
        offered()
        starting()
        searching()
        finding()
        use()
        installed()
        files()
        texts()
        space()
        arrows()
        keys()
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    private static func sample(_ name: String) -> PanelApp { AppList.samples.first { $0.name == name }! }

    private static let every = Set(DrawerTool.allCases)

    private static func entries(_ tools: Set<DrawerTool> = every, textActions: Bool = true, recording: Bool? = nil) -> [Launcher.Entry] {
        Launcher.entries(tools: tools, textActions: textActions, shortcuts: Preferences.defaultShortcuts, recording: recording)
    }

    private static func offered() {
        let some = entries([.cropmark, .clipmark]).map(\.feature)
        check(some.contains(.command(.area)) && some.contains(.command(.textActions)), "features of tools that are on")
        check(!some.contains(.command(.searchSnippets)) && !some.contains(.command(.recordArea)) && !some.contains(.command(.leftHalf)), "not of tools that are off")
        eq(some.filter { $0 == .settings }.count, 1, "one Settings")
        check(!entries(textActions: false).map(\.feature).contains(.command(.textActions)), "Text actions have their own switch")
        eq(Launcher.starting(entries([]), recent: []).map(\.id), ["settings"], "with every tool off")

        let keys = Set((entries() + entries(recording: false)).map(\.feature.key))
        eq(keys.count, 6 + 2 + 2 + TileAction.allCases.count + 7 + 1, "names kept in the settings are all different")
        eq(entries().first { $0.feature == .command(.area) }?.keys, Preferences.defaultShortcuts[.area]?.display, "its shortcut shows")
        eq(Launcher.entries(tools: every, textActions: true, shortcuts: [:], recording: nil).compactMap(\.keys), [], "none that doesn't work")
        for tool in DrawerTool.allCases {
            let model = LauncherModel(entries: entries())
            model.show(tool)
            check(!model.shown.isEmpty && model.shown.allSatisfy { $0.entry?.tool == tool }, "\(tool)'s tiles")
        }
    }

    private static func starting() {
        let all = entries()
        let suggested = ["area", "clipboardHistory", "recordArea", "text", "textActions", "searchSnippets"]
        eq(Launcher.starting(all, recent: []).map(\.id), suggested, "suggested")
        let safari = sample("Safari")
        let list = Launcher.starting(all, apps: AppList.samples, recent: ["clipboardHistory", safari.path, "goneInThisVersion", "/Applications/Gone.app", "recordScreen"]).map(\.id)
        eq(list, ["clipboardHistory", safari.path, "recordScreen", "area", "recordArea", "text"], "used last, then suggestions, once each")

        let recording = Launcher.starting(entries(recording: false), recent: ["recordArea"]).map(\.id)
        eq(Array(recording.prefix(2)), ["stopRecording", "pauseRecording"], "a recording is stopped first")
        check(recording.count == Launcher.recentCount && !recording.contains("recordArea"), "and no other started")
        eq(Launcher.starting(entries(recording: true), recent: [])[1].name, "Resume Recording")
    }

    private static func searching() {
        let all = entries()
        let things = all.map { (item: PanelItem.feature($0), name: Launcher.name($0)) }
        func find(_ typed: String) -> [Feature] { PanelRanking.best(typed, things) { _ in 0 }.compactMap(\.entry?.feature) }
        eq(Array(find("rec").prefix(2)), [.command(.recordArea), .command(.recordScreen)])
        eq(find("ocr"), [.command(.text)])
        eq(find("area rec"), [.command(.recordArea)], "every word, in any order")
        eq(find("  TEXT act "), [.command(.textActions)])
        eq(find("shot").count, CommandID.captures.count, "a part of a word")
        eq(find("left half"), [.command(.leftHalf)])
        for typed in ["setting", "settings", "preferences", "drawer", "theme", "shortcut", "update", "permission", "clipmark set"] {
            eq(find(typed), [.settings], typed)
        }
        eq(find("zzz"), [])
        eq(find("clip"), [.command(.clipboardHistory), .command(.textActions), .settings], "the tool's features before Settings")
    }

    /// Features and apps together, and what's around them.
    private static func finding() {
        func rows(_ typed: String, used: [String] = []) -> [String] {
            let use = PanelUse()
            used.forEach { use.note($0) }
            let model = LauncherModel(entries: entries(), apps: AppList.samples, use: use, web: .duckduckgo)
            model.query = typed
            return model.shown.map(\.name)
        }
        let search = { (text: String) in "Search DuckDuckGo for “\(text)”" }
        eq(rows("saf"), ["Safari", search("saf")], "an app")
        eq(rows("zzz"), [search("zzz")], "the web when there's nothing else, so Return searches it")
        eq(rows(" what is  this "), [search("what is  this")])
        eq(rows("github.com"), ["Open github.com"], "an address")
        eq(rows("2+3"), ["5", search("2+3")], "a sum")
        eq(rows("10 kg in lb").first, "22.0462 lb", "a conversion")
        eq(rows("settings"), ["Drawer Settings", "System Settings", search("settings")])
        eq(rows("te").prefix(4), ["Text Actions", "Terminal", "TextEdit", "Copy Text from Screen"], "a feature, then an app, while neither was used")
        let terminal = sample("Terminal")
        eq(rows("te", used: [terminal.path]).prefix(2), ["Terminal", "Text Actions"], "what's used comes first")
        eq(rows("text", used: [terminal.path, "text"]).prefix(3), ["Text Actions", "TextEdit", "Copy Text from Screen"], "but not before a better match")
        eq(rows("re", used: ["recordScreen", "recordScreen", "recordArea"]).prefix(2), ["Record Full Screen", "Record Area or Window"], "used more, more first")
        check(rows("c").count <= PanelRanking.most + 2, "not too many")

        // An app whose shown name is in another language.
        let calendar = PanelApp(path: "/System/Applications/Calendar.app", name: "Kalender")
        let model = LauncherModel(entries: [], apps: [calendar])
        model.query = "calen"
        eq(model.shown.first, .app(calendar), "found by its file's name")

        eq(WebSearch.google.url(for: "c++ a&b=100% 微信").absoluteString, "https://www.google.com/search?q=c%2B%2B%20a%26b%3D100%25%20%E5%BE%AE%E4%BF%A1", "what a search sends")
        eq(Set(WebSearch.allCases.map { $0.url(for: "x").host() }).count, 3)
    }

    /// What was used, and how long that counts.
    private static func use() {
        let file = FileManager.default.temporaryDirectory.appendingPathComponent("drawer-panel-\(UUID().uuidString)/panel.json")
        defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
        let now = Date().addingTimeInterval(1)
        let use = PanelUse(file: file, before: ["area", "text"])
        eq(use.recent, ["area", "text"], "from versions up to 1.5.1")
        use.note("text", now: now)
        eq(PanelUse(file: file, before: ["area"]).recent, ["text", "area"], "kept, and the old list isn't read again")
        eq(PanelUse(file: file).entries, use.entries)
        check(use.weight("text", now: now) > use.weight("area", now: now) && use.weight("never") == 0, "used more")
        let later = now.addingTimeInterval(14 * 24 * 3600)
        check(abs(use.weight("text", now: later) * 2 - use.weight("text", now: now)) < 0.001, "half as much after two weeks")
        for i in 0..<250 { use.note("app\(i)", now: now.addingTimeInterval(Double(i + 1))) }
        check(use.entries.count == 200 && use.recent.first == "app249" && use.weight("area") == 0, "the 200 used last")
        use.forget()
        eq(PanelUse(file: file, before: ["area"]).recent, [], "forgotten")
    }

    /// The apps of the Mac this runs on.
    private static func installed() {
        let apps = AppList.read()
        for name in ["Finder.app", "Safari.app", "System Settings.app", "Terminal.app"] {
            check(apps.contains { $0.path.hasSuffix("/" + name) }, "\(name) is found")
        }
        check(!apps.contains { $0.name.hasSuffix(".app") || $0.name.isEmpty }, "names without .app")
        check(!apps.contains { $0.path.dropLast(4).contains(".app/") }, "no helpers inside other apps")
        eq(Set(apps.map(\.path)).count, apps.count, "each once")
    }

    // MARK: - Files

    /// Lets what waits on the main actor run, until `done` or for two seconds.
    private static func wait(until done: () -> Bool) {
        let end = Date().addingTimeInterval(2)
        while !done(), Date() < end { RunLoop.main.run(until: Date().addingTimeInterval(0.005)) }
    }

    private static func files() {
        // Which are left out.
        let home = "/Users/me"
        for path in ["Documents/Budget.xlsx", "Desktop", "Library/Mobile Documents/com~apple~CloudDocs/Notes.txt", "Library/CloudStorage/Dropbox/Notes.txt", "Buildings/plan.pdf", "Documents/Applications/form.pdf", "Documents/Tool.app"] {
            check(!FileSearch.isForPrograms(home + "/" + path, home: home), "\(path) is the person's")
        }
        for path in ["Library/Caches/x.txt", "Library", "Library/Mobile Documents/com~apple~CloudDocs/.Trash/x", ".zshrc", ".Trash/old.txt", "code/.git/config", "code/node_modules/a/readme.md", "code/build/out.txt",
                     "Applications/Chrome Apps/x.app", "Documents/Tool.app/Contents/Info.plist", "Pictures/Photos.photoslibrary/originals/1.jpg"] {
            check(FileSearch.isForPrograms(home + "/" + path, home: home), "\(path) is a program's")
        }
        check(FileSearch.isForPrograms("/Users/other/Documents/a.txt", home: home), "only the home folder")

        check(FileSearch.query(for: "  ") == nil, "nothing to look for")
        eq(FileSearch.query(for: "a b")?.components(separatedBy: " && ").count, 2, "every word")
        eq(FileSearch.query(for: #"x'*"\y"#), #"(kMDItemFSName == 'x\'\*\"\\y*'cdw || kMDItemFSName == 'x\'\*\"\\y*'cd)"#, "what's typed is only words")
        eq(["re", "rea", "发票", "发"].map(FileSearch.isEnough), [false, true, true, false])

        // What's found joins the list below what's there.
        func file(_ name: String) -> PanelFile { PanelFile(path: "/Users/me/Documents/" + name) }
        let invoices = (1...9).map { file("Invoice \($0).pdf") }, web = PanelItem.search("inv", .google)
        eq(PanelRanking.adding([invoices[0]], to: [web]).map(\.name), ["Invoice 1.pdf", web.name], "before the web")
        let listed: [PanelItem] = [.app(sample("Notes")), .file(invoices[4]), web, .allowFiles]
        eq(PanelRanking.adding(invoices, to: listed).map(\.id), [sample("Notes").path] + [4, 0, 1, 2, 3, 5].map { invoices[$0].path } + [web.id, "=allowFiles"], "once each, six at most, those there first")
        eq(PanelRanking.adding([], to: listed), listed, "nothing found")

        // Those opened before are there at once; the index's come later.
        var asked: [String] = []
        func model(canAllow: Bool = false, used: [String] = []) -> LauncherModel {
            asked = []
            let model = LauncherModel(entries: entries(), apps: AppList.samples, files: .init(canAllow: canAllow, find: { typed in asked.append(typed); return invoices }, pause: .milliseconds(20)), use: PanelUse(before: used))
            model.setOpened([file("Budget.xlsx"), file("Old invoice.pdf"), file("Invoice 7.pdf")])
            return model
        }
        func names(_ model: LauncherModel) -> [String] { model.shown.map(\.name) }
        var m = model()
        m.query = "in"
        eq(Array(names(m).suffix(3)), ["Invoice 7.pdf", "Old invoice.pdf", "Search Google for “in”"], "opened before, from two letters")
        check(m.search == nil, "the index isn't asked about two letters")
        m.query = "invo"
        m.query = "invoice"
        eq(m.at, 0)
        wait { m.shown.count > 4 }
        eq(asked, ["invoice"], "asked once typing pauses")
        eq(names(m), ["Invoice 7.pdf", "Old invoice.pdf", "Invoice 1.pdf", "Invoice 2.pdf", "Invoice 3.pdf", "Invoice 4.pdf", "Search Google for “invoice”"])
        eq(m.at, 0, "the first row stays marked while the person didn't move")

        m = model()
        m.query = "invoice"
        _ = m.key(kVK_DownArrow, down: true)
        _ = m.key(kVK_DownArrow, down: true)
        eq(m.marked?.id, "=search")
        wait { m.shown.count > 4 }
        eq(m.marked?.id, "=search", "the row the person moved to stays marked")

        m = model()
        m.query = "invoice"
        _ = m.key(kVK_Return, down: true)
        let before = m.shown
        wait { !asked.isEmpty }
        wait { m.shown != before || asked.isEmpty }
        eq(m.shown, before, "nothing moves while Return is down")
        var chosen: LauncherModel.Answer?
        m.onAnswer = { chosen = $0 }
        _ = m.key(kVK_Return, down: false)
        eq(chosen, .choose(.file(file("Invoice 7.pdf"))))

        m = model()
        m.query = "2+3"
        check(m.search == nil && !names(m).contains { $0.hasSuffix(".pdf") }, "a sum isn't looked for")
        m = model(used: [file("Old invoice.pdf").path])
        eq(m.hasRecent, false, "files aren't in the first list")
        check(!m.shown.contains { $0.path?.contains("invoice") == true }, "though it was used")
        eq(FileSearch.isEnough("abc") && model(canAllow: true).shown.contains(.allowFiles), false, "nor is the offer to find more")
        m = model(canAllow: true)
        m.query = "in"
        check(!m.shown.contains(.allowFiles), "not while they aren't")
        m.query = "inv"
        eq(m.shown.last, .allowFiles, "offered last, when files are looked for")
        eq(LauncherModel(entries: entries(), apps: []).shown.count, Launcher.recentCount)

        // An address stays what Return opens, whatever files have its name.
        let page = file("github.com.html"), page2 = file("github.com copy.html")
        m = LauncherModel(entries: entries(), apps: AppList.samples, files: .init(find: { _ in [page2] }, pause: .milliseconds(20)))
        m.query = "github.com"
        eq(names(m), ["Open github.com"])
        wait { m.shown.count > 1 }
        eq(names(m), ["Open github.com", page2.name], "files come in below an address")
        eq(m.marked?.id, "=open")
        m = LauncherModel(entries: entries(), apps: AppList.samples, files: .init(find: { _ in [page2] }, pause: .milliseconds(20)))
        m.setOpened([page])
        m.query = "github.com"
        eq(names(m), ["Open github.com", page.name], "so do those opened before")
        wait { m.shown.count > 2 }
        eq(names(m), ["Open github.com", page.name, page2.name])

        // The preview.
        m = model()
        var widths: [Bool] = []
        m.onPreview = { widths.append($0) }
        m.query = "invoice"
        check(!m.key(kVK_Space, down: true), "Space is typed after typing")
        let y = KeyboardLayout.keyCode(forCommand: "y") ?? kVK_ANSI_Y
        check(!m.key(y, down: true), "and so is y")
        check(m.key(y, down: true, flags: .command) && m.isPreviewing, "⌘Y previews")
        _ = m.key(kVK_Escape, down: true)
        check(!m.isPreviewing && m.query == "invoice", "Esc closes the preview first")
        _ = m.key(kVK_DownArrow, down: true)
        check(m.key(kVK_Space, down: true) && m.isPreviewing, "Space does after an arrow")
        _ = m.key(kVK_UpArrow, down: true)
        eq(m.previewed, file("Invoice 7.pdf"), "the arrows go on")
        m.query = "safari"
        check(!m.isPreviewing, "typing that leaves no file marked ends it")
        eq(widths, [true, false, true, false])
        _ = m.key(kVK_DownArrow, down: true)
        check(!m.key(kVK_Space, down: true), "no preview of what isn't a file")
    }

    // MARK: - Snippets and clips

    private static func texts() {
        // Snippets.
        var library = SnippetLibrary()
        let work = library.addGroup("Work")
        func add(_ abbreviation: String, _ text: String, to group: Int, _ change: (inout Snippet) -> Void = { _ in }) {
            let id = library.addSnippet(to: group)
            library.updateSnippet(id) { $0.abbreviation = abbreviation; $0.text = text }
            library.updateSnippet(id, change)
        }
        add(";sig", "Best regards,\nThe reply team", to: work)
        add(";reply", "Hi {ask:Name},\nthanks for writing.", to: work)
        add("", "Kept without an abbreviation", to: work)
        add(#"rep(\d+)"#, "a pattern", to: work) { $0.pattern = true }
        add(";report", "", to: work)
        let off = library.addGroup("Off")
        library.updateGroup(off) { $0.enabled = false }
        add(";replace", "of a group that's off", to: off)

        func snippets(_ typed: String) -> [String] { PanelTexts(snippets: library).found(typed).map(\.name) }
        let sig = ";sig  Best regards, The reply team", reply = ";reply  Hi {ask:Name}, thanks for writing."
        eq(snippets("re"), [reply, sig], "the abbreviation before the text; no pattern, none that's empty or off")
        eq(snippets(";re"), [reply])
        eq(snippets("THANKS hi"), [reply], "every word, in any order")
        eq(snippets("eply"), [reply, sig], "a part of a word, from three letters")
        eq(snippets("ep"), [])
        eq(snippets("kept"), ["Kept without an abbreviation"])
        eq(snippets("work").count, PanelTexts.most, "its group finds it, three at most")
        eq(snippets("  "), [])

        // Clips, in the history's order.
        func clip(_ id: Int64, _ text: String, _ kind: ClipKind = .text, source: String = "Safari") -> Clip { Clip(id: id, kind: kind, text: text, source: source) }
        let long = String(repeating: "word ", count: 30)
        let history = [
            clip(1, "ssh deploy@build-07.example.net"), clip(2, "Zürich, 3 March"), clip(3, "/Users/me/Documents/Q4 report.pdf\n/Users/me/Documents/Q4 data.numbers", .files),
            clip(4, "", .image), clip(5, "Acme Ltd\t1,200", .image), clip(6, "First line\n  the invoice is on this one\nlast"), clip(7, "会议在微信里"),
            clip(8, long + "needle after it"), clip(9, "reinvoiced"), clip(10, "Invoice 2"), clip(11, "invoice 3"), clip(12, "invoice 4"),
        ]
        let texts = PanelTexts(clips: history)
        func clips(_ typed: String) -> [Int64] { texts.found(typed).compactMap { if case .clip(let clip) = $0 { clip.id } else { nil } } }
        func line(_ typed: String) -> String? { texts.found(typed).first?.name }
        eq(clips("deploy"), [1])
        eq(clips("zurich"), [2], "without its accent")
        eq(clips("report"), [3], "a file by its name")
        eq(clips("documents"), [], "not by its folder")
        eq(clips("safari"), [], "nor a clip by the app it's from")
        eq(clips("acme"), [5], "a table row's picture by its text")
        eq(clips("微信"), [7])
        eq(clips("invoice"), [6, 10, 11], "newest first, three at most, a word's start before its middle")
        eq(clips("reinv"), [9])
        eq(clips("voice"), [6, 9, 10], "a part of a word, from three letters")
        eq(clips("ce"), [])
        eq(line("invoice"), "the invoice is on this one", "shows the line that has it")
        eq(line("needle"), "…word word word word needle after it", "from near it in a long line")
        eq(line("acme"), "Acme Ltd · 1,200")
        eq(line("data"), "Q4 data.numbers")

        // Among the rest.
        func model(_ texts: PanelTexts = PanelTexts(), canSearchClips: Bool = false, use: PanelUse = PanelUse(), files: LauncherModel.Files? = nil) -> LauncherModel {
            let model = LauncherModel(entries: entries(), apps: AppList.samples, files: files, canSearchClips: canSearchClips, use: use)
            model.setTexts(texts)
            return model
        }
        func ids(_ model: LauncherModel) -> [String] { model.shown.map(\.id) }
        let both = PanelTexts(snippets: library, clips: [clip(1, "Reply by Friday"), clip(2, "github.com/cch340")])
        var m = model(both, canSearchClips: false)
        eq(m.shown.count, Launcher.recentCount, "none before anything is typed")
        m.query = "r"
        check(!ids(m).contains { $0.hasPrefix("=snippet") || $0.hasPrefix("=clip") }, "nor from one letter")
        m.query = "reply"
        eq(ids(m), ["=snippet:3", "=snippet:2", "=clip:1", "=search"], "snippets, clips, then the web")
        m.query = "te"
        let lastApp = m.shown.lastIndex { $0.entry != nil || $0.path != nil } ?? 0, firstText = m.shown.firstIndex(where: \.isText) ?? 0
        check(firstText > lastApp, "below the apps and features")
        m.query = "github.com"
        eq(ids(m), ["=open", "=clip:2"], "and below an address")
        m.query = "2+3"
        eq(ids(m), ["=answer", "=search"], "none for a sum")

        let page = PanelFile(path: "/Users/me/Documents/Reply.pdf")
        m = model(both, files: .init(find: { _ in [page] }, pause: .milliseconds(20)))
        m.query = "reply"
        wait { m.shown.count > 4 }
        eq(ids(m), ["=snippet:3", "=snippet:2", "=clip:1", page.path, "=search"], "files found later go below them")

        // Their texts may come after the first letters.
        m = LauncherModel(entries: entries())
        m.query = "reply"
        eq(ids(m), ["=search"])
        m.setTexts(both)
        eq(ids(m).first, "=snippet:3", "looked for again")
        m.setTexts(PanelTexts())
        _ = m.key(kVK_DownArrow, down: true)
        m.query = "repl"
        _ = m.key(kVK_Return, down: true)
        m.setTexts(both)
        check(!m.shown.contains(where: \.isText), "but nothing moves while Return is down")
        _ = m.key(kVK_Return, down: false)

        // While clips aren't listed, the history is a row away.
        m = model(canSearchClips: true)
        m.query = "reply"
        eq(m.shown.map(\.name), ["Search Google for “reply”", "Search clips for “reply”"], "after the web, so that Return still means that")
        m.query = "r"
        check(!ids(m).contains("=searchClips"), "from two letters")
        m.query = "2+3"
        check(!ids(m).contains("=searchClips"), "not for a sum")

        // Kept out of captures with clips in it, as the history is.
        eq([LauncherController.sharing(isRecording: false, clips: nil), LauncherController.sharing(isRecording: false, clips: .readOnly)], [.readOnly, .readOnly])
        eq([LauncherController.sharing(isRecording: false, clips: NSWindow.SharingType.none), LauncherController.sharing(isRecording: true, clips: .readOnly)], [NSWindow.SharingType.none, .none])
    }

    // MARK: - ⌘Space

    private static func space() {
        // Who has it, from macOS's list.
        func entry(_ on: Bool?, _ keys: [Int]?) -> [String: Any] {
            var entry: [String: Any] = [:]
            if let on { entry["enabled"] = on }
            if let keys { entry["value"] = ["parameters": keys, "type": "standard"] as [String: Any] }
            return entry
        }
        let command = 1 << 20, control = 1 << 18, space = [32, kVK_Space, command]
        eq(SpaceGuide.holder(in: [:]), .spotlight, "never changed means on")
        eq(SpaceGuide.holder(in: ["64": entry(true, space)]), .spotlight)
        eq(SpaceGuide.holder(in: ["64": entry(true, nil)]), .spotlight, "on, without its keys")
        eq(SpaceGuide.holder(in: ["64": entry(false, space)]), nil, "switched off")
        eq(SpaceGuide.holder(in: ["64": entry(true, [32, kVK_Space, command | control])]), nil, "moved to other keys")
        eq(SpaceGuide.holder(in: ["64": entry(false, space), "60": entry(true, space)]), .other, "another of macOS's")
        eq(SpaceGuide.holder(in: ["64": entry(false, space), "60": entry(false, space), "61": entry(true, [32, kVK_Space, control]), "79": entry(true, nil), "80": entry(true, [65535, -1, -1])]), nil)

        // The steps.
        var holder: SpaceGuide.Holder? = .spotlight, shortcuts = Preferences.defaultShortcuts, press: (() -> Void)?
        func guide() -> SpaceGuide {
            SpaceGuide(.init(holder: { holder }, launcher: { nil }, shortcuts: { shortcuts },
                             use: { new in shortcuts = shortcuts.filter { $0.value != new }; shortcuts[.openDrawer] = new },
                             listen: { press = $0; return { press = nil } }))
        }
        var g = guide()
        g.use()
        check(!g.canUse && shortcuts == Preferences.defaultShortcuts, "nothing changes while Spotlight has it")
        holder = nil
        g.look()
        check(g.holder == nil && !g.canUse, "nor before it was pressed")
        press?()
        check(g.arrived && g.canUse, "it arrived")
        holder = .spotlight
        g.look()
        check(!g.canUse, "Spotlight took it back")
        holder = nil
        g.look()
        g.use()
        check(g.isOn && shortcuts[.openDrawer] == .commandSpace && press == nil, "in use, and not listened for twice")
        eq(shortcuts.count, Preferences.defaultShortcuts.count, "the others stay")
        g.goBack()
        eq(shortcuts, Preferences.defaultShortcuts, "and back")
        check(!g.isOn && g.wentBack && !g.arrived && press != nil, "to be tried again")
        g.stop()
        check(press == nil, "closed, it stops listening")

        let own = Shortcut(keyCode: kVK_Space, carbonModifiers: optionKey)
        shortcuts[.openDrawer] = own
        g = guide()
        press?()
        g.use()
        g.goBack()
        eq(shortcuts[.openDrawer], own, "back to the person's own shortcut")
        g.stop()
        shortcuts[.openDrawer] = .commandSpace
        g = guide()
        check(g.isOn && press == nil, "opened again later")
        eq(g.back, Preferences.defaultShortcuts[.openDrawer], "it goes back to Drawer's own")
        g.stop()
        shortcuts = [.area: .commandSpace]
        g = guide()
        check(g.command == .area && g.canUse && press == nil, "another command of Drawer's has it")
        g.use()
        eq(shortcuts, [.openDrawer: .commandSpace], "which gives it up")
    }

    // MARK: - The shared cases

    private struct Cases: Decodable {
        var sums: [[String?]], notSums: [String], conversions: [[String]], notConversions: [String]
        var addresses: [[String]], notAddresses: [String], matches: [[String?]]
    }

    private static func shared(_ file: String?) {
        let paths = [file, "../shared/panel-cases.json", "shared/panel-cases.json"].compactMap { $0 }
        guard let data = paths.lazy.compactMap({ FileManager.default.contents(atPath: $0) }).first,
              let cases = try? JSONDecoder().decode(Cases.self, from: data) else { return check(false, "shared/panel-cases.json can't be read: run this from the repo or macos/, or give --cases") }
        for c in cases.sums {
            let sum = Sum(c[0]!)
            eq(sum?.shown, c[1], "“\(c[0]!)”")
            if let sum { eq(sum.copied, sum.shown.filter { $0 != "," }) }
        }
        for typed in cases.notSums { eq(Sum(typed)?.shown, nil, "“\(typed)” is no sum") }
        for c in cases.conversions {
            let result = Conversion(c[0])
            eq([result?.shown, result?.unit], [c[1], c[2]], "“\(c[0])”")
        }
        for typed in cases.notConversions { eq(Conversion(typed)?.shown, nil, "“\(typed)” is no conversion") }
        for c in cases.addresses { eq(WebSearch.address(c[0])?.absoluteString, c[1], "“\(c[0])”") }
        for typed in cases.notAddresses { eq(WebSearch.address(typed)?.absoluteString, nil, "“\(typed)” is no address") }
        for c in cases.matches { eq(PanelRanking.Name([c[1]!]).match(PanelRanking.fold(c[0]!)).map { "\($0)" }, c[2], "“\(c[0]!)” and \(c[1]!)") }
    }

    private static func arrows() {
        // Seven tiles: four, then three.
        func go(_ at: Int, _ arrow: Launcher.Arrow) -> Int { Launcher.step(at, of: 7, columns: 4, arrow) }
        eq([go(0, .right), go(6, .right), go(0, .left)], [1, 6, 0])
        eq([go(1, .down), go(3, .down), go(5, .down)], [5, 6, 5])
        eq([go(5, .up), go(2, .up)], [1, 2])
        eq([Launcher.step(0, of: 3, columns: 1, .down), Launcher.step(2, of: 3, columns: 1, .down), Launcher.step(1, of: 3, columns: 1, .right)], [1, 2, 1])
        eq(Launcher.step(0, of: 0, columns: 1, .down), 0)
    }

    private static func keys() {
        let model = LauncherModel(entries: entries(), apps: AppList.samples)
        var answers: [String] = []
        model.onAnswer = {
            switch $0 {
            case .choose(let item): answers.append(item.id)
            case .reveal(let item): answers.append("reveal " + item.id)
            case .none: answers.append("closed")
            }
        }

        check(model.key(kVK_ANSI_D, down: true, repeats: true), "the opening shortcut, still held, isn't typed")
        check(!model.key(kVK_ANSI_D, down: true), "typing goes to the search box")
        check(!model.key(kVK_ANSI_D, down: true, repeats: true), "and may repeat")
        check(!model.key(kVK_LeftArrow, down: true), "so do left and right, in the list")

        _ = model.key(kVK_Return, down: false)
        eq(answers.count, 0, "a Return that went down elsewhere")
        _ = model.key(kVK_DownArrow, down: true)
        _ = model.key(kVK_Return, down: true)
        _ = model.key(kVK_Return, down: true, repeats: true)
        eq(answers.count, 0, "nothing starts while Return is held")
        _ = model.key(kVK_Return, down: false)
        eq(answers, ["clipboardHistory"], "it does when Return is let go")

        answers = []
        let safari = sample("Safari")
        model.query = "saf"
        _ = model.key(kVK_Return, down: true, flags: .command)
        _ = model.key(kVK_Return, down: false)
        model.query = "area"
        _ = model.key(kVK_Return, down: true, flags: .command)
        _ = model.key(kVK_Return, down: false, flags: .command)
        eq(answers, ["reveal " + safari.path, "area"], "⌘Return shows an app in Finder, and is Return for the rest")
        model.query = ""

        answers = []
        var seen: [DrawerTool?] = []
        for _ in 0...DrawerTool.allCases.count { _ = model.key(kVK_Tab, down: true); seen.append(model.tool) }
        eq(seen, DrawerTool.allCases.map { $0 } + [nil], "Tab goes round the tools")
        _ = model.key(kVK_Tab, down: true, flags: .shift)
        eq(model.tool, .screenmark, "and back")
        _ = model.key(kVK_RightArrow, down: true)
        eq(model.at, 1, "right, among tiles")
        model.query = "rec"
        check(model.tool == nil && model.at == 0, "typing searches everything")
        _ = model.key(kVK_Escape, down: true)
        check(model.query.isEmpty && answers.isEmpty, "Esc goes back")
        _ = model.key(kVK_Escape, down: true)
        eq(answers, ["closed"], "then closes")
    }
}
