import Carbon.HIToolbox
import CryptoKit
import Foundation

/// `Drawer --debug-transfer-checks`: Export and Import without UI, over in-memory histories and
/// sample snippets. Settings go to the harness's own defaults, and are put back.
@MainActor
enum TransferChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok { failures += 1; print("FAIL \(what) (line \(line))") }
    }

    private static func fails(_ with: TransferFile.Failure, _ what: String, line: Int = #line, _ body: () throws -> Void) {
        do { try body(); check(false, what + ": no error", line: line) } catch {
            check(error as? TransferFile.Failure == with, "\(what): \(error)", line: line)
        }
    }

    static func run() -> Bool {
        let before = Transfer.settings()
        do {
            try theFile()
            try clips()
            try snippets()
            try settings()
        } catch {
            check(false, "threw \(error)")
        }
        _ = try? Transfer.apply(TransferFile(exported: 0, settings: before), .settings, typemark: nil, clipmark: nil)
        check(Transfer.settings() == before, "the harness's settings are back")
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    private static func clipmark() throws -> ClipmarkController {
        ClipmarkController(store: try ClipStore(inMemoryWith: SymmetricKey(size: .bits256)), live: false)
    }

    private static func theFile() throws {
        let file = TransferFile(exported: 5, settings: Transfer.settings(), snippets: .starter(),
                                clips: [SavedClip(kind: "text", text: "my secret", created: 1, used: 2)])
        let plain = try file.encoded(password: nil)
        check(!TransferFile.isSealed(plain), "no password: plain JSON")
        check(try TransferFile.decode(plain).snippets == .starter(), "plain round trip")

        let sealed = try file.encoded(password: "café 密码")
        check(TransferFile.isSealed(sealed), "sealed")
        check(sealed.range(of: Data("secret".utf8)) == nil && sealed.range(of: Data("drawer-export".utf8)) == nil, "nothing readable in it")
        check(try TransferFile.decode(sealed, password: "café 密码").clips == file.clips, "sealed round trip")
        check(try TransferFile.decode(sealed, password: "cafe\u{301} 密码").clips == file.clips, "é typed either way")
        fails(.wrongPassword, "wrong password") { _ = try TransferFile.decode(sealed, password: "nope") }
        fails(.needsPassword, "no password") { _ = try TransferFile.decode(sealed) }
        var changed = sealed
        changed[sealed.count - 20] ^= 1
        fails(.wrongPassword, "a changed file") { _ = try TransferFile.decode(changed, password: "café 密码") }
        var endless = sealed
        endless.replaceSubrange(8..<12, with: [255, 255, 255, 255])
        fails(.notDrawer, "too many rounds") { _ = try TransferFile.decode(endless, password: "x") }
        fails(.notDrawer, "cut short") { _ = try TransferFile.decode(sealed.prefix(30), password: "x") }
        fails(.notDrawer, "other JSON") { _ = try TransferFile.decode(Data(#"{"groups":[]}"#.utf8)) }
        fails(.newer, "a newer file") { _ = try TransferFile.decode(Data(#"{"format":"drawer-export","version":2}"#.utf8)) }
        check(TransferParts.kept.needsPassword && TransferParts.history.needsPassword, "clips need a password")
        check(!TransferParts([.settings, .snippets]).needsPassword, "settings and snippets don't")
    }

    private static func clips() throws {
        let from = try clipmark(), to = try clipmark()
        let png = Data([1, 2, 3])
        let pin = try from.store.add(NewClip.text("pinned", source: "Notes").withFormatting(html: Data("<b>pinned</b>".utf8), rtf: nil), now: 1000).id
        from.store.setPinned(pin, true)
        try from.store.add(.text("shared"), now: 2000)
        try from.store.add(NewClip(kind: .image, text: "", imagePNG: png, thumbPNG: Data([9]), width: 4, height: 5), now: 3000)
        try from.store.add(.files([URL(fileURLWithPath: "/tmp/a.txt")]), now: 4000)
        _ = try from.store.addCollection(name: "Rows", rows: [.text("same"), .text("same"), .text("last")])
        try to.store.add(.text("shared"), now: 9000)
        try to.store.add(.text("mine"), now: 9500)

        let kept = Transfer.gather(.kept, typemark: nil, store: from.store)
        check(kept.clips?.map(\.text) == ["pinned"] && kept.collections?.count == 1 && kept.parts == .kept, "only pins and collections")
        let rest = Transfer.gather(.history, typemark: nil, store: from.store)
        check(rest.clips?.count == 2 && rest.collections == nil && rest.parts == .history, "only the rest, without files")

        let data = try Transfer.gather([.kept, .history], typemark: nil, store: from.store).encoded(password: "long enough")
        let file = try TransferFile.decode(data, password: "long enough")
        let expected = Transfer.preview(file, typemark: nil, store: to.store)
        check(expected.newPinned == 1 && expected.newHistory == 1 && expected.historyHere == 1 && expected.newCollections == 1, "the preview: \(expected)")
        check(to.store.list(limit: 100).count == 2, "a preview changes nothing")
        let titles = Transfer.leftOut(file, .history, expected).map(\.title)
        check(titles == ["1 clip", "Copied files"], "left out: \(titles)")
        let first = try Transfer.apply(file, [.kept, .history], typemark: nil, clipmark: to)
        check(first.clips?.added == 5 && first.clips?.already == 1, "added: \(first.message)")
        let list = to.store.list(limit: 100)
        check(list.filter { $0.collection == nil }.map(\.text) == ["pinned", "mine", "shared", ""], "the history in order: \(list.map(\.text))")
        check(list.filter { $0.collection != nil }.map(\.text) == ["same", "same", "last"], "every row, in order")
        if let clip = list.first {
            check(clip.pinned && clip.source == "Notes" && clip.created == 1000 && clip.used == 1000, "pin, app and times")
            check(to.store.formatting(clip.id).html == Data("<b>pinned</b>".utf8), "formatting")
        }
        if let image = list.first(where: { $0.kind == .image }) {
            check(to.store.imagePNG(image.id) == png && image.width == 4 && image.height == 5, "the image")
        } else { check(false, "no image") }
        let after = Transfer.preview(file, typemark: nil, store: to.store)
        check(after.newPinned + after.newHistory + after.newCollections == 0 && after.collectionsHere == 1, "the preview once it's all here")
        let again = try Transfer.apply(file, [.kept, .history], typemark: nil, clipmark: to)
        check(again.clips?.added == 0 && to.store.list(limit: 100).count == list.count, "importing twice adds nothing")

        let odd = TransferFile(exported: 0, clips: [SavedClip(kind: "image", text: "", created: 1, used: 1), SavedClip(kind: "video", text: "x", created: 1, used: 1),
                                                    SavedClip(kind: "text", text: "future", created: .max, used: .max)])
        check(try Transfer.apply(odd, .history, typemark: nil, clipmark: to).clips?.added == 1, "clips that can't be used are left out")
        check(to.store.list(limit: 100).allSatisfy { $0.used <= nowMs() && $0.created <= nowMs() }, "no times in the future")
        check(Transfer.clipsToKeep(100, have: 300) == 500 && Transfer.clipsToKeep(250, have: 3) == 250 && Transfer.clipsToKeep(9999, have: 0) == 5000,
              "a smaller limit deletes nothing")
    }

    private static func snippets() throws {
        var other = SnippetLibrary()
        let group = other.addGroup("Work")
        other.updateGroup(group) { $0.onlyIn = ["Slack.exe"] }
        for (a, t) in [(";date", "theirs"), (";new", "new")] {
            let id = other.addSnippet(to: group)
            other.updateSnippet(id) { $0.abbreviation = a; $0.text = t }
        }
        let file = TransferFile(exported: 0, snippets: other)
        let fresh = TypemarkController(library: .starter(), live: false)
        let a = try Transfer.apply(file, .snippets, typemark: fresh, clipmark: nil)
        check(a.snippets?.added == 2 && fresh.model.library.groups.map(\.name) == ["Work"], "the untouched examples make way")
        check(fresh.model.library.groups.first?.onlyIn == ["Slack"], "Windows' app names")

        var mine = SnippetLibrary.starter()
        _ = mine.addGroup("Mine")
        let used = TypemarkController(library: mine, live: false)
        let expected = Transfer.preview(file, typemark: used, store: nil)
        check(expected.newSnippets == 1 && expected.takenAbbreviations == [";date"], "the preview says which stay")
        check(Transfer.leftOut(file, .snippets, expected).first?.why == "Yours stay: ;date", "and names them")
        let b = try Transfer.apply(file, .snippets, typemark: used, clipmark: nil)
        check(b.snippets?.added == 1 && b.snippets?.skipped == 1, "a used abbreviation is left out")
        check(used.model.library.snippet(abbreviation: ";date")?.text == "{date}", "the one here stays")
    }

    private static func settings() throws {
        let prefs = Preferences.shared
        prefs.playSound = true
        var s = Transfer.settings()
        s.playSound = false
        s.accent = "teal"
        s.panelClips = !prefs.panelClips
        s.panelSnippets = !prefs.panelSnippets
        s.appearance = "from the future"
        s.mac?.saveFolder = "/no/such/folder"
        s.mac?.ignoredApps = ["Secret App"]
        let there = Transfer.preview(TransferFile(exported: 0, settings: s), typemark: nil, store: nil)
        check(there.missingFolder == "/no/such/folder", "the preview finds the folder missing")
        let folder = prefs.saveFolderPath, appearance = prefs.appearance
        let result = try Transfer.apply(TransferFile(exported: 0, settings: s), .settings, typemark: nil, clipmark: nil)
        check(result.settings && !prefs.playSound && prefs.accent == .teal, "settings are applied")
        check(prefs.panelClips == s.panelClips && prefs.panelSnippets == s.panelSnippets, "what Drawer's panel lists")
        check(prefs.appearance == appearance && prefs.saveFolderPath == folder, "unknown values and missing folders are left out")
        check(ClipmarkSettings.shared.ignoredApps == ["Secret App"], "app lists")
        s.mac = nil
        let fromWindows = TransferFile(platform: "windows", exported: 0, settings: s)
        check(Transfer.leftOut(fromWindows, .settings, .init()).first?.title == "Shortcuts, app lists and save folder", "says Windows' shortcuts stay out")
        var recording = TransferFile(exported: 0)
        recording.settings = .init(mac: .init(screenmark: .init(microphone: true)))
        check(Transfer.leftOut(recording, .settings, .init()).contains { $0.title.contains("microphone") }, "a file can't switch the microphone on")
        check(Transfer.leftOut(fromWindows, [], .init()).isEmpty, "nothing picked, nothing to say")
        let shortcuts = prefs.shortcuts
        _ = try Transfer.apply(TransferFile(platform: "windows", exported: 0, settings: s), .settings, typemark: nil, clipmark: nil)
        check(prefs.shortcuts == shortcuts, "another system's file leaves the shortcuts")

        let one = Shortcut(keyCode: kVK_ANSI_1, carbonModifiers: cmdKey), two = Shortcut(keyCode: kVK_ANSI_2, carbonModifiers: cmdKey)
        let bad = Shortcut(keyCode: -4, carbonModifiers: cmdKey)
        let merged = Transfer.merged(["area": one, "text": bad], commands: ["area", "text", "fullScreen"],
                                     into: [.area: two, .fullScreen: two, .lastArea: one, .searchSnippets: two])
        check(merged == [.area: one, .searchSnippets: two], "shortcuts: \(merged.mapValues(\.display))")
    }
}
