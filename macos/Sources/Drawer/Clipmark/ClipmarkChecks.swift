import AppKit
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
