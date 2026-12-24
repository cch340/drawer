import AppKit
import Carbon.HIToolbox
import CryptoKit

/// `Drawer --debug-clipmark-checks`: Clipmark's logic checked without UI, the clipboard or the
/// real history (the Windows app's unit tests for model, search, store and capture, ported).
/// Prints each failure and a RESULT line; exits 1 if any failed.
@MainActor
enum ClipmarkChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, file: String = #fileID, line: Int = #line) {
        count += 1
        if !ok {
            failures += 1
            print("FAIL \(what) (\(file):\(line))")
        }
    }

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String = "", file: String = #fileID, line: Int = #line) {
        check(a == b, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", file: file, line: line)
    }

    static func run() -> Bool {
        model()
        search()
        store()
        editing()
        popup()
        capture()
        photo()
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    private static func clip(_ id: Int64, _ kind: ClipKind, _ text: String, source: String = "", pinned: Bool = false) -> Clip {
        Clip(id: id, kind: kind, text: text, source: source, pinned: pinned)
    }

    private static func model() {
        eq(TextKind.of("https://example.com/a?b=1"), .link)
        eq(TextKind.of("  www.example.com "), .link)
        eq(TextKind.of("someone@example.com"), .email)
        eq(TextKind.of("#E0218A"), .color(0xE0, 0x21, 0x8A))
        eq(TextKind.of("#fff"), .color(255, 255, 255))
        eq(TextKind.of("/Users/me/file.txt"), .path)
        eq(TextKind.of("~/Documents"), .path)
        eq(TextKind.of("hello world"), .plain)
        eq(TextKind.of("a@b"), .plain, "no dot in the domain")
        eq(TextKind.of("#12345g"), .plain)
        eq(TextKind.of("line one\nhttps://x.y"), .plain, "only single lines")
        eq(TextKind.of("/"), .plain)

        eq(clip(1, .text, "\n\n   first line  \nsecond").title(40), "first line")
        eq(clip(1, .text, "abcdefghij").title(5), "abcd…")
        eq(clip(1, .text, "  \n ").title(10), "(blank)")
        eq(clip(1, .text, "Name\tAge\t\tCity").title(40), "Name · Age · City", "a row's columns")
        eq(clip(1, .files, "/a/one.txt\n/b/two.txt\n/c").title(40), "one.txt and 2 more")
        var image = clip(1, .image, "")
        (image.width, image.height) = (640, 480)
        eq(image.title(40), "Image, 640 × 480")

        let paths = [URL(fileURLWithPath: "/a b/x.txt"), URL(fileURLWithPath: "/y")]
        let files = NewClip.files(paths)
        eq(clip(1, .files, files.text).files.map(\.path), paths.map(\.path), "files round trip through text")

        let m: Int64 = 60_000
        eq(clipAge(now: 10 * m, then: 10 * m - 5000), "just now")
        eq(clipAge(now: 100 * m, then: 95 * m), "5 min")
        eq(clipAge(now: 10 * 60 * m, then: 60 * m), "9 h")
        eq(clipAge(now: 36 * 60 * m, then: 0), "yesterday")
        eq(clipAge(now: 5 * 24 * 60 * m, then: 0), "5 days")
        eq(clipAge(now: 70 * 24 * 60 * m, then: 0), "10 weeks")
    }

    private static func texts(_ clips: [Clip], _ q: String) -> [String] {
        searchClips(clips, ClipQuery(parsing: q)).map { clips[$0].text }
    }

    private static func search() {
        eq(ClipQuery(parsing: "  Is:Pinned type:Links app:Safari hello WORLD "),
           ClipQuery(words: ["hello", "world"], pinnedOnly: true, kind: "link", app: "safari"))
        check(ClipQuery(parsing: "   ").isEmpty, "an empty query")
        eq(ClipQuery(parsing: "type:").words, ["type:"], "an empty filter is a word")

        let clips = [clip(1, .text, "great commit message"), clip(2, .text, "git commit -m"), clip(3, .text, "nothing here")]
        eq(texts(clips, "git"), ["git commit -m"])
        eq(texts(clips, "gtcm"), ["git commit -m", "great commit message"], "letters in order, tighter first")
        eq(texts(clips, "commit"), ["git commit -m", "great commit message"], "both at a word start: the earlier one first")
        eq(texts([clip(1, .text, "x one"), clip(2, .text, "y one")], "one"), ["x one", "y one"], "equal scores keep the order")
        eq(texts(clips, "xyz"), [])

        eq(compactSpan(Array("git"), Array("great commit message")), nil, "g…i…t too far apart")
        eq(compactSpan(Array("gtcm"), Array("git commit -m")), 7)
        eq(compactSpan(Array("ab"), Array("a........ab")), 2, "the tightest stretch wins")
        eq(wordScore(Array("the"), Array("t" + String(repeating: " ", count: 5000) + "he")), nil)

        let ab = [clip(1, .text, "alpha beta"), clip(2, .text, "alpha")]
        eq(texts(ab, "alpha beta"), ["alpha beta"])
        eq(texts(ab, "beta alpha"), ["alpha beta"], "in any order")
        eq(texts([clip(1, .text, "superset"), clip(2, .text, "the set"), clip(3, .text, "set up")], "set"),
           ["set up", "the set", "superset"], "word starts rank above middles")

        let apps = [clip(1, .text, "some text", source: "Safari"), clip(2, .text, "other", source: "TextEdit")]
        eq(texts(apps, "safari"), ["some text"], "the app name matches too")
        eq(texts(apps, "app:text"), ["other"])

        let mixed = [clip(1, .text, "https://example.com"), clip(2, .text, "#ff0000", pinned: true), clip(3, .image, ""),
                     clip(4, .files, "/x.txt"), clip(5, .text, "plain words")]
        eq(searchClips(mixed, ClipQuery(parsing: "is:pinned")), [1])
        eq(searchClips(mixed, ClipQuery(parsing: "type:link")), [0])
        eq(searchClips(mixed, ClipQuery(parsing: "type:color")), [1])
        eq(searchClips(mixed, ClipQuery(parsing: "type:image")), [2])
        eq(searchClips(mixed, ClipQuery(parsing: "type:files")), [3])
        eq(searchClips(mixed, ClipQuery(parsing: "type:text")), [0, 1, 4])
        eq(searchClips(mixed, ClipQuery(parsing: "")), [0, 1, 2, 3, 4], "no query: everything, in order")
        // Fuzzy search off (the default setting): only words as typed.
        let hashes = [clip(0, .text, "A9-731 shipped 16 Dec, 3 parcels, 6 kg"), clip(1, .text, "0x8df8e4...b963a6"), clip(2, .text, "git commit -m fix")]
        eq(searchClips(hashes, ClipQuery(parsing: "963a6", fuzzy: false)), [1], "fuzzy off: only the exact match")
        eq(searchClips(hashes, ClipQuery(parsing: "963a6", fuzzy: true)).first, 1, "fuzzy on: the exact match first")
        eq(searchClips(hashes, ClipQuery(parsing: "gcm", fuzzy: false)), [], "fuzzy off: letters in order don't match")
        eq(searchClips(hashes, ClipQuery(parsing: "gcm", fuzzy: true)), [2], "fuzzy on: letters in order match")

        let world = [clip(1, .text, "你好，世界"), clip(2, .text, "Ünïcode Straße")]
        eq(texts(world, "世界"), ["你好，世界"])
        eq(texts(world, "straße"), ["Ünïcode Straße"])
        eq(texts(world, "üc"), ["Ünïcode Straße"])
    }

    private static func store() {
        let key = SymmetricKey(size: .bits256)
        guard let s = try? ClipStore(inMemoryWith: key) else { return check(false, "open an in-memory history") }
        let a = try? s.add(.text("hello", source: "Safari"))
        let again = try? s.add(.text("hello", source: "Notes"))
        eq(again, .again(a?.id ?? -1), "the same text again moves it to the top")
        eq(s.get(a?.id ?? -1)?.source, "Notes", "with the newer app")
        _ = try? s.add(NewClip.text("bold", source: "Pages").withFormatting(html: Data("<b>bold</b>".utf8), rtf: nil))
        let png = ClipboardIO.pngData(solid(40, 20, gray: 0.5))!
        let image = try? s.add(ClipboardIO.imageClip(data: png, isPNG: true, source: "Preview")!)
        _ = try? s.add(.files([URL(fileURLWithPath: "/tmp/x.txt")], source: "Finder"))
        let list = s.list(limit: 100)
        eq(list.map(\.kind), [.files, .image, .text, .text], "most recent first")
        eq(list.first { $0.text == "bold" }?.formatted, true, "formatting is noted")
        eq(s.formatting(list.first { $0.text == "bold" }!.id).html, Data("<b>bold</b>".utf8))
        eq(s.imagePNG(image?.id ?? -1), png, "the image comes back")
        eq(list.first { $0.kind == .image }.map { "\($0.width)x\($0.height)" }, "40x20")

        s.setPinned(a!.id, true)
        eq(s.list(limit: 100).first?.id, a!.id, "pinned first")
        // Everything a moment ago, so the paste is surely the most recent (clips added in the
        // same millisecond would tie).
        for c in s.list(limit: 100) { s.setUsedForTesting(c.id, nowMs() - 1000) }
        s.touch(image!.id)
        eq(s.list(limit: 100).map(\.id).prefix(2), [a!.id, image!.id], "a paste moves it up, under the pins")
        eq(s.get(image!.id)?.uses, 1)

        for i in 0..<10 { _ = try? s.add(.text("clip \(i)")) }
        eq(s.prune(keep: 5), 8, "prune keeps the 5 most recent unpinned")
        check(s.get(a!.id) != nil, "pinned clips survive pruning")

        // Collections stay apart from the history.
        let rows = (0..<3).map { NewClip(kind: .image, text: "row \($0)\tcol", imagePNG: png, thumbPNG: png, width: 40, height: 20) }
        let rows2 = [rows[0]] // a row alike to one already there is still kept
        guard let col = try? s.addCollection(name: "Sheet1", rows: rows) else { return check(false, "add a collection") }
        eq(try? s.appendToCollection(col, rows: rows2), 4, "rows append to the end")
        eq(s.collections().map(\.name), ["Sheet1"])
        eq(s.collections().first?.rows, 4)
        let inCol = s.list(limit: 100).filter { $0.collection == col }
        eq(inCol.map(\.position), [0, 1, 2, 3])
        check(s.moveInCollection(inCol[0].id, by: 1), "move a row down")
        eq(s.list(limit: 100).filter { $0.collection == col }.map(\.text).prefix(2), ["row 1\tcol", "row 0\tcol"])
        check(!s.moveInCollection(inCol[0].id, by: 5), "nowhere to move to")
        s.clearUnpinned()
        eq(s.list(limit: 100).filter { $0.collection == col }.count, 4, "Clear leaves collections alone")
        eq(s.list(limit: 100).filter { $0.collection == nil }.map(\.id), [a!.id], "and keeps pins")
        s.deleteCollection(col)
        eq(s.collections().count, 0)

        // Rows sent without a collection: ordinary clips, row 1 on top.
        let loose = (0..<4).map { i in
            var clip = ClipboardIO.imageClip(solid(400, 10 + i, gray: 0.5), source: "Cropmark")!
            clip.text = "line \(i)"
            return clip
        }
        func history() -> [Clip] { s.list(limit: 100).filter { !$0.pinned } }
        _ = try? s.addRows([loose[2]]) // sent before: it moves into its place in the table
        _ = try? s.addRows(loose)
        eq(history().map(\.text), ["line 0", "line 1", "line 2", "line 3"], "rows list in table order")
        check(history().allSatisfy { $0.collection == nil }, "in the history, not a collection")
        let board = NSPasteboard(name: NSPasteboard.Name("local.cropmark.clipmark.rowchecks"))
        if let first = history().first {
            try? ClipboardIO.write(first, store: s, plain: false, rowsAs: .image, to: board)
            let pasted = board.data(forType: .png).flatMap { NSBitmapImageRep(data: $0) }
            eq(pasted.map { "\($0.pixelsWide)x\($0.pixelsHigh)" }, "400x22", "a row from the history is padded to 19 : 1 too")
        }
        board.releaseGlobally()
        eq(s.prune(keep: 2), 2, "history rows are pruned like other clips")

        // On disk: nothing copied is readable in the file, and another key can't open it.
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("clipmark-checks-\(getpid())")
        try? FileManager.default.removeItem(at: dir)
        let url = dir.appendingPathComponent("history.db")
        do {
            let disk = try ClipStore(url: url, key: key)
            try disk.add(.text("SECRET-WORD-12345", source: "TopSecretApp"))
            _ = disk
        } catch {
            check(false, "a history on disk: \(error)")
        }
        let bytes = (try? Data(contentsOf: url)) ?? Data()
        let wal = (try? Data(contentsOf: URL(fileURLWithPath: url.path + "-wal"))) ?? Data()
        check(bytes.count > 0, "the file was written")
        for data in [bytes, wal] {
            check(data.range(of: Data("SECRET-WORD".utf8)) == nil, "the text isn't in the file")
            check(data.range(of: Data("TopSecretApp".utf8)) == nil, "the app isn't in the file")
        }
        if let reopened = try? ClipStore(url: url, key: key) {
            eq(reopened.list(limit: 10).first?.text, "SECRET-WORD-12345", "the same key reads it back")
        }
        if let other = try? ClipStore(url: url, key: SymmetricKey(size: .bits256)) {
            eq(other.list(limit: 10).count, 0, "another key starts a new history")
            let aside = (try? FileManager.default.contentsOfDirectory(atPath: dir.path))?.filter { $0.hasPrefix("history-unreadable-") } ?? []
            eq(aside.count, 1, "the unreadable one is set aside, not deleted")
        } else {
            check(false, "open with another key")
        }
        try? FileManager.default.removeItem(at: dir)
    }

    /// Changing a clip's text or picture in the store.
    private static func editing() {
        guard let s = try? ClipStore(inMemoryWith: SymmetricKey(size: .bits256)) else { return check(false, "open a history to edit") }
        func fails(_ what: String, _ body: () throws -> Void) {
            do { try body(); check(false, what) } catch { check(true, what) }
        }
        guard let first = try? s.add(NewClip.text("draft", source: "Notes").withFormatting(html: Data("<b>draft</b>".utf8), rtf: nil)).id,
              let twin = try? s.add(.text("final", source: "Mail")).id,
              let other = try? s.add(.text("unrelated")).id else { return check(false, "clips to edit") }
        if let rows = try? s.addCollection(name: "Read again", rows: [.text("Acrne"), .text("Bolt")]) {
            let ids = s.list(limit: 0).filter { $0.collection == rows }.map(\.id)
            eq(try? s.correctRows([(ids[0], "Acrne", "Acme"), (ids[1], "edited since", "Bo1t"), (first, "draft", "no row"), (9999, "", "x")]), 1,
               "only a row that still has the text it was read from is corrected")
            eq(ids.map { s.get($0)?.text }, ["Acme", "Bolt"])
            eq(s.get(first)?.text, "draft", "the history's clips aren't touched")
            s.deleteCollection(rows)
        }
        s.setPinned(twin, true)
        try? s.updateText(first, "draft 2")
        eq(s.get(first)?.text, "draft 2", "the text is replaced")
        eq(s.get(first)?.source, "Notes", "the app stays")
        eq(s.get(first)?.formatted, false, "the formatting goes")
        eq(try? s.add(.text("draft 2")), .again(first), "copying the new text finds the edited clip")
        if case .new(let old)? = try? s.add(.text("draft")) { s.delete(old) } else { check(false, "the old text is a new clip") }

        try? s.updateText(first, "final")
        eq(s.get(twin), nil, "a clip that already had this text is merged into it")
        eq(s.get(first)?.pinned, true, "and its pin carries over")
        eq(s.get(other)?.text, "unrelated", "other clips stay")
        eq(s.list(limit: 100).count, 2)
        try? s.updateText(first, "final")
        eq(s.get(first)?.text, "final", "saving the same text keeps the clip")
        fails("an empty text isn't saved") { try s.updateText(first, " \n") }
        fails("a deleted clip can't be edited") { try s.updateText(999, "x") }
        eq(s.get(first)?.text, "final", "a failed edit changes nothing")

        // Pictures, in the history and in a collection.
        var a = ClipboardIO.imageClip(solid(300, 40, gray: 0.5), source: "Cropmark")!
        a.text = "Acme\t1,200"
        let b = ClipboardIO.imageClip(solid(500, 60, gray: 0.8), source: "")!
        guard let col = try? s.addCollection(name: "Sheet", rows: [a, a]) else { return check(false, "a collection to edit") }
        func rows() -> [Clip] { s.list(limit: 100).filter { $0.collection == col } }
        guard let loose = try? s.add(b).id, let row = rows().first?.id else { return check(false, "pictures to edit") }
        try? s.updateImage(row, b)
        eq(s.imagePNG(row), b.imagePNG, "the picture is replaced")
        eq(s.thumbPNG(row), b.thumbPNG, "and its thumbnail")
        eq(s.get(row).map { "\($0.width)x\($0.height)" }, "500x60")
        eq(s.get(row)?.text, "Acme\t1,200", "a row keeps its text")
        eq(s.get(row)?.source, "Cropmark")
        eq(rows().map(\.id).first, row, "and its place")
        eq(rows().count, 2)
        check(s.get(loose) != nil, "a row never merges with the same picture in the history")
        try? s.updateImage(rows()[1].id, b)
        eq(rows().count, 2, "nor with another row")
        eq(try? s.appendToCollection(col, rows: [a]), 3, "the collection still takes rows")

        guard let copy = try? s.add(a).id else { return check(false, "another picture") }
        try? s.updateImage(copy, b)
        eq(s.get(loose), nil, "the same picture twice in the history becomes one clip")
        fails("text isn't a picture") { try s.updateImage(first, b) }

        // Retina screenshots say 144 dpi, which an edit keeps.
        let retina = ImageExport.pngData(solid(40, 20, gray: 0.5), scale: 2)!
        eq(ClipboardIO.picture(png: retina)?.scale, 2)
        eq(ClipboardIO.picture(png: b.imagePNG!)?.scale, 1)
        eq(ClipboardIO.preview(png: b.imagePNG!, side: 100).map { "\($0.width)x\($0.height)" }, "100x12", "previews are scaled down")
    }

    /// The popup's logic, without its window.
    private static func popup() {
        let day: Int64 = 86_400_000
        let today = Int64(Calendar.current.startOfDay(for: Date()).timeIntervalSince1970 * 1000)
        let m = ClipmarkPopupModel()
        var actions: [PopupAction] = []
        m.onAction = { actions.append($0) }
        func ids() -> [Int64] { m.matches.map { m.clips[$0].id } }

        var clips = [clip(1, .text, "alpha"), clip(2, .text, "beta"), clip(3, .text, "gamma")]
        m.load(clips: clips, collections: [])
        m.move(2)
        eq(m.selectedClip?.id, 3)
        clips.insert(clip(4, .text, "delta"), at: 0)
        m.load(clips: clips, collections: [])
        eq(m.selectedClip?.id, 3, "a new clip doesn't move the selection")
        m.query = "a"
        eq(m.selected, 0, "typing starts at the best match")
        m.move(-5)
        eq(m.selected, 0)
        m.move(50)
        eq(m.selected, m.matches.count - 1, "the selection stays in range")
        m.query = "zzz"
        m.move(1)
        eq(m.selectedClip, nil, "no matches: nothing selected")

        // Opening: the list is read, then reset.
        clips = [clip(1, .text, "pinned one", pinned: true), clip(2, .text, "pinned two", pinned: true), clip(3, .text, "latest"), clip(4, .text, "older")]
        m.load(clips: clips, collections: [])
        m.reset()
        eq(m.selectedClip?.id, 3, "it opens on the newest unpinned clip")
        m.query = "pinned"
        eq(m.selected, 0, "a search starts at the best match, pinned or not")
        m.query = ""
        m.filter = .pinned
        eq(m.selectedClip?.id, 1, "every clip pinned: the first one")

        // Groups.
        clips = [clip(1, .text, "p", pinned: true), clip(2, .text, "now"), clip(3, .text, "last night"), clip(4, .text, "old")]
        (clips[1].used, clips[2].used, clips[3].used) = (today + 5, today - 10, today - 3 * day)
        eq(clips.map { ClipmarkPopupModel.group($0, todayStart: today) }, ["Pinned", "Today", "Yesterday", "Earlier"])
        m.load(clips: clips, collections: [])
        m.reset()
        eq(m.lines.count, 8, "a heading for each group")
        m.query = "o"
        check(!m.lines.contains { if case .header = $0 { true } else { false } }, "a search isn't grouped")

        // Collections stay out of the history.
        clips = [clip(1, .text, "invoice 1042"), clip(2, .text, "other"), clip(5, .files, "/x.txt"), clip(3, .text, "ref 21043")]
        for (i, text) in ["invoice 1042\tAcme", "invoice 1043\tBolt"].enumerated() {
            var row = clip(Int64(10 + i), .image, text)
            (row.collection, row.position) = (9, Int64(i))
            clips.append(row)
        }
        let collections = [ClipStore.Collection(id: 9, name: "Invoices", created: 0, rows: 2)]
        m.load(clips: clips, collections: collections)
        m.reset()
        eq(ids(), [1, 2, 5, 3], "the history doesn't list collection rows")
        m.query = "invoice"
        eq(ids(), [1, 10, 11], "a search in All finds rows in collections; on an equal match the history comes first")
        m.query = "1043"
        eq(ids(), [11, 3], "a row that matches better comes before a history clip")
        eq(m.lines, [.row(0), .row(1)], "with no heading")
        eq(m.selectedClip?.id, 11, "it starts at the best match")
        m.query = "bolt"
        eq(ids(), [11], "a row is found when the history has no match")
        var sent = 0
        let onAction = m.onAction
        m.onAction = { _ in sent += 1 }
        check(m.key(kVK_ANSI_P, [.command]) && sent == 0, "a row found in All can't be pinned")
        check(m.key(kVK_Return, [.command]) && sent == 1, "but it can start pasting in order")
        m.onAction = onAction
        m.query = "invoice"
        m.filter = .text
        eq(ids(), [1], "the other filters search the history only")
        m.filter = .all
        m.query = "type:image"
        eq(ids(), [], "a filter typed without words lists the history only")
        m.query = "invoice"
        m.filter = .collection(9)
        eq(ids(), [10, 11], "a collection's chip searches its rows")
        m.query = "bolt"
        eq(ids(), [11])
        m.query = ""
        eq(m.firstRow(of: 9), 10)
        check(m.wide, "rows have wide thumbnails")
        eq(m.lines.count, 2, "no groups in a collection")
        m.stepFilter(1)
        eq(m.filter, .all, "Tab goes around, through the collections")
        m.stepFilter(-1)
        eq(m.filter, .collection(9))
        m.load(clips: Array(clips.prefix(3)), collections: [])
        eq(m.filter, .all, "back to All when the collection is deleted")

        // Pasting.
        eq(ClipmarkController.pasteStep(allowed: true, asked: false), .typeCommandV)
        eq(ClipmarkController.pasteStep(allowed: true, asked: true), .typeCommandV, "pastes once it's allowed")
        eq(ClipmarkController.pasteStep(allowed: false, asked: false), .askForPermission, "not allowed: explains it")
        eq(ClipmarkController.pasteStep(allowed: false, asked: true), .leaveOnClipboard, "but only once while Drawer runs")
        eq(Permission.needed(cropmark: true, clipmark: false), [.screenRecording, .accessibility])
        eq(Permission.needed(cropmark: false, clipmark: true), [.accessibility], "Clipmark alone doesn't record the screen")
        eq(Permission.needed(cropmark: false, clipmark: false), [])

        // Editing.
        m.load(clips: clips, collections: collections)
        m.reset()
        var ended = 0
        m.onEditingEnded = { ended += 1 }
        check(m.key(kVK_ANSI_E, [.command]), "⌘E")
        eq(m.editing, .init(id: 1, text: "invoice 1042"), "edits the selected text")
        m.edit("invoice 1042 (paid)")
        check(!m.key(kVK_DownArrow, []) && !m.key(kVK_Return, []) && !m.key(kVK_ANSI_P, [.command]), "the popup's keys are off")
        eq(actions.count, 0)
        m.load(clips: clips, collections: collections)
        eq(m.editing?.text, "invoice 1042 (paid)", "a clip copied meanwhile doesn't stop the edit")
        check(m.key(kVK_ANSI_S, [.command]), "⌘S")
        if case .editText(let id, let text)? = actions.last { eq("\(id) \(text)", "1 invoice 1042 (paid)", "saves the text") } else { check(false, "⌘S saves") }
        eq(m.editing, nil)
        eq(ended, 1, "the search box can have the focus back")
        actions = []
        m.startEdit()
        m.edit("  ")
        check(m.key(kVK_Return, [.command]), "⌘↩")
        check(actions.isEmpty && m.editing != nil, "an empty text isn't saved")
        check(m.key(kVK_Escape, []), "Esc")
        check(actions.isEmpty && m.editing == nil, "Esc cancels the edit, not the popup")
        m.startEdit()
        m.selected = 1
        eq(m.editing, nil, "choosing another clip drops the edit")
        m.selected = 2
        m.startEdit()
        check(actions.isEmpty && m.editing == nil, "files can't be edited")
        m.filter = .collection(9)
        m.startEdit()
        if case .editImage(10)? = actions.last { check(m.editing == nil, "") } else { check(false, "an image opens in Cropmark") }

        // What the panes say.
        var c = clip(1, .text, "https://example.com")
        eq(whatItIs(c), "Link · 19 characters")
        (c.formatted, c.text) = (true, "a")
        eq(whatItIs(c), "Text · formatted · 1 character")
        var picture = clip(2, .image, "")
        (picture.width, picture.height) = (1280, 720)
        eq(whatItIs(picture), "Image · 1280 × 720 px")
        eq(whatItIs(clip(3, .files, "/a\n/b")), "2 files")
        eq(shortAge(now: 10 * 60_000, then: 0), "10m")
        eq(shortAge(now: 30_000, then: 0), "now")
        eq(shortAge(now: 3 * day, then: 0), "3d")
    }

    private static func capture() {
        let settings = ClipmarkSettings.shared
        func decide(_ snap: ClipboardIO.Snapshot, _ app: String = "", _ bundle: String = "") -> ClipboardIO.Decision {
            ClipboardIO.decide(snap, appName: app, bundleID: bundle, settings: settings)
        }
        var snap = ClipboardIO.Snapshot()
        snap.text = "secret"
        var priv = snap
        priv.isPrivate = true
        eq(decide(priv), .skip("marked private by the app"))
        var own = snap
        own.isOwn = true
        eq(decide(own), .skip("Clipmark's own paste"))
        eq(decide(snap, "1Password"), .skip("copied from an ignored app"))
        eq(decide(snap, "Something", "com.bitwarden.desktop"), .keep(.text("secret", source: "Something")), "a bundle ID not in the list")
        eq(decide(snap, "keepassxc"), .skip("copied from an ignored app"), "names match without case")

        let png = ClipboardIO.pngData(solid(4, 4, gray: 0.2))!
        var all = ClipboardIO.Snapshot()
        all.files = [URL(fileURLWithPath: "/a.txt")]
        all.text = "/a.txt"
        all.image = png
        all.imageIsPNG = true
        if case .keep(let c) = decide(all, "Finder") { eq(c.kind, .files, "files first") } else { check(false, "files kept") }
        all.files = []
        all.text = "cells"
        if case .keep(let c) = decide(all, "Numbers") { eq(c.kind, .text, "then text") } else { check(false, "text kept") }
        all.text = "   \n"
        if case .keep(let c) = decide(all) { eq("\(c.kind) \(c.width)x\(c.height)", "image 4x4", "then the image") } else { check(false, "image kept") }
        var bad = ClipboardIO.Snapshot()
        bad.image = Data([1, 2, 3])
        eq(decide(bad), .skip("an image Clipmark can't read"))
        eq(decide(ClipboardIO.Snapshot()), .skip("nothing Clipmark keeps (text, images or files)"))

        let big = ClipboardIO.imageClip(solid(1440, 480, gray: 0.5), source: "")!
        let thumb = big.thumbPNG.flatMap { NSBitmapImageRep(data: $0) }
        eq(thumb.map { "\($0.pixelsWide)x\($0.pixelsHigh)" }, "360x120", "thumbnails fit the box")
        let small = ClipboardIO.imageClip(solid(10, 10, gray: 0.5), source: "")!
        eq(small.thumbPNG, small.imagePNG, "small images are their own thumbnail")

        // Writing a clip back marks it as Clipmark's own, so the watcher skips it.
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("local.cropmark.clipmark.checks"))
        if let s = try? ClipStore(inMemoryWith: SymmetricKey(size: .bits256)),
           let id = try? s.add(NewClip.text("pasted", source: "X").withFormatting(html: Data("<i>pasted</i>".utf8), rtf: nil)).id,
           let c = s.get(id) {
            try? ClipboardIO.write(c, store: s, plain: false, rowsAs: .image, to: pasteboard)
            let back = ClipboardIO.read(pasteboard)
            check(back.isOwn, "own pastes are marked")
            eq(pasteboard.string(forType: .string), "pasted")
            eq(pasteboard.data(forType: .html), Data("<i>pasted</i>".utf8), "formatting goes back on")
            try? ClipboardIO.write(c, store: s, plain: true, rowsAs: .image, to: pasteboard)
            eq(pasteboard.data(forType: .html), nil, "plain leaves it off")
        } else {
            check(false, "write a clip back")
        }
        pasteboard.releaseGlobally()
    }

    private static func photo() {
        let row = ClipboardIO.pngData(solid(1000, 20, gray: 1))!
        let shaped = ClipboardIO.photoShaped(png: row).flatMap { NSBitmapImageRep(data: $0) }
        eq(shaped.map { "\($0.pixelsWide)x\($0.pixelsHigh)" }, "1000x53", "a thin row is padded to 19 : 1")
        check(ClipboardIO.photoShaped(png: ClipboardIO.pngData(solid(300, 100, gray: 1))!) == nil, "a photo-shaped image stays")
    }

    private static func solid(_ w: Int, _ h: Int, gray: CGFloat) -> CGImage {
        let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.setFillColor(CGColor(gray: gray, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.setFillColor(CGColor(gray: 1 - gray, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: max(w / 3, 1), height: max(h / 3, 1)))
        return ctx.makeImage()!
    }
}
