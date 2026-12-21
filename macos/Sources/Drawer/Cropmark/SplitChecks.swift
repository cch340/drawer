import AppKit

/// `Drawer --debug-split-checks`: Split Rows checked without UI (the Windows app's tests in
/// `cropmark/src/split.rs` and `editor/split_ui.rs`, ported, with the same numbers). The last
/// check reads a drawn table with the real OCR. Prints each failure and a RESULT line.
@MainActor
enum SplitChecks {
    private static var failures = 0
    private static var count = 0

    private static func check(_ ok: Bool, _ what: String, line: Int = #line) {
        count += 1
        if !ok {
            failures += 1
            print("FAIL \(what) (SplitChecks.swift:\(line))")
        }
    }

    private static func eq<T: Equatable>(_ a: T, _ b: T, _ what: String = "", line: Int = #line) {
        check(a == b, "\(what.isEmpty ? "" : what + ": ")got \(a), expected \(b)", line: line)
    }

    static func run() -> Bool {
        finding()
        text()
        jobs()
        realTable()
        hashTable()
        print("RESULT: \(failures == 0 ? "all \(count) checks pass" : "\(failures) of \(count) checks fail")")
        return failures == 0
    }

    // MARK: - Test pictures

    typealias RGB = (UInt8, UInt8, UInt8)
    static let white: RGB = (255, 255, 255), grid: RGB = (200, 200, 200), ink: RGB = (20, 20, 20)

    /// A plain RGBA bitmap, top-left origin, for drawing test tables pixel by pixel.
    struct Bitmap {
        let width: Int, height: Int
        var px: [UInt8]

        init(_ width: Int, _ height: Int, _ fill: RGB) {
            self.width = width
            self.height = height
            px = [UInt8](repeating: 255, count: width * height * 4)
            for i in 0..<(width * height) { (px[i * 4], px[i * 4 + 1], px[i * 4 + 2]) = fill }
        }

        mutating func put(_ x: Int, _ y: Int, _ c: RGB) {
            let i = (y * width + x) * 4
            (px[i], px[i + 1], px[i + 2]) = c
        }

        func image() -> CGImage {
            let provider = CGDataProvider(data: Data(px) as CFData)!
            return CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
                           space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
                           provider: provider, decode: nil, shouldInterpolate: false, intent: .defaultIntent)!
        }

        var luma: RowSplitter.Luma { RowSplitter.Luma(image())! }
    }

    /// "Text": short dark marks along a row's middle, like a line of words (about a quarter of
    /// the width inked, in word-like runs).
    static func words(_ b: inout Bitmap, _ top: Int, _ bottom: Int) {
        let y = (top + bottom) / 2
        for x in 12..<max(b.width - 12, 12) where x % 24 < 6 || (x % 24 > 8 && x % 24 < 11) {
            for dy in 0..<4 { b.put(x, y - 2 + dy, ink) }
        }
    }

    /// A white table of `n` rows `h` tall with 1 px gridlines between them (and, if `cols`,
    /// vertical lines too).
    static func gridTable(_ n: Int, _ h: Int, _ cols: [Int]) -> Bitmap {
        var b = Bitmap(400, n * h + 1, white)
        for r in 0...n { for x in 0..<400 { b.put(x, r * h, grid) } }
        for c in cols { for y in 0..<b.height { b.put(c, y, grid) } }
        for r in 0..<n { words(&b, r * h, (r + 1) * h) }
        return b
    }

    // MARK: - Where the cuts go

    private static func finding() {
        let table = gridTable(5, 30, [])
        let cuts = RowSplitter.findCuts(table.luma)
        eq(cuts, [30, 60, 90, 120], "gridlines make the cuts; the outer lines are edges")
        eq(RowSplitter.rows(cuts, height: table.height).count, 5)

        eq(RowSplitter.verticalLines(gridTable(3, 30, [100, 250]).luma), [100, 250], "vertical gridlines")

        var striped = Bitmap(300, 120, white)
        for y in Array(30..<60) + Array(90..<120) { for x in 0..<300 { striped.put(x, y, (235, 240, 248)) } }
        for r in 0..<4 { words(&striped, r * 30, (r + 1) * 30) }
        eq(RowSplitter.findCuts(striped.luma), [30, 60, 90], "striped rows cut at the color change")

        var plain = Bitmap(300, 100, white)
        for r in 0..<4 { words(&plain, r * 25, (r + 1) * 25) }
        let gaps = RowSplitter.findCuts(plain.luma)
        check(gaps.count == 3 && zip(gaps, [25, 50, 75]).allSatisfy { abs($0 - $1) <= 2 }, "plain text rows cut in the gaps: \(gaps)")

        var band = Bitmap(200, 80, white)
        for y in 30..<50 { for x in 0..<200 { band.put(x, y, ink) } }
        eq(RowSplitter.horizontalLines(band.luma), [], "a thick band is not a line")

        // #EAEAEA rows on a #FBFBFB card, as on many web pages and in macOS's own Settings.
        var faint = Bitmap(300, 120, (251, 251, 251))
        for r in 1..<4 { for x in 0..<300 { faint.put(x, r * 30, (234, 234, 234)) } }
        for r in 0..<4 { words(&faint, r * 30, (r + 1) * 30) }
        eq(RowSplitter.findCuts(faint.luma), [30, 60, 90], "faint web dividers count, text doesn't")

        eq(RowSplitter.tidy([2, 40, 43, 80, 99], height: 100), [40, 80], "tidy drops edges and slivers")
        eq(RowSplitter.rows([40, 80], height: 100).map { [$0.top, $0.bottom] }, [[0, 40], [40, 80], [80, 100]])

        let image = gridTable(3, 30, []).image()
        let withHeader = RowSplitter.rowImage(image, (60, 90), header: (0, 30))
        eq(withHeader.map { [$0.width, $0.height] }, [400, 60], "a repeated header goes on top")
        let top = withHeader.flatMap(PixelBuffer.init).map { $0.color(x: 5, y: 0) }
        eq(top, PixelBuffer.RGB(r: 200, g: 200, b: 200), "the header's top line is at the top")
        eq(RowSplitter.rowImage(image, (60, 90), header: nil).map { [$0.width, $0.height] }, [400, 30])
    }

    // MARK: - A row's text

    private static func w(_ left: CGFloat, _ right: CGFloat, _ text: String) -> RowSplitter.Word {
        RowSplitter.Word(left: left, right: right, text: text)
    }

    private static func text() {
        eq(RowSplitter.rowText([w(10, 60, "18"), w(65, 90, "Dec"), w(110, 160, "Acme"), w(260, 300, "1,200")], columns: [100, 250], gap: 12),
           "18 Dec\tAcme\t1,200", "columns from gridlines become tabs")
        eq(RowSplitter.rowText([w(10, 60, "A"), w(260, 300, "C")], columns: [100, 250], gap: 12), "A\t\tC", "an empty middle cell keeps its tab")
        eq(RowSplitter.rowText([w(110, 160, "B")], columns: [5, 100, 250], gap: 12), "\tB", "an outer border isn't a column")
        eq(RowSplitter.rowText([w(10, 40, "Acme"), w(45, 80, "Ltd"), w(160, 200, "1,200")], columns: [], gap: 30),
           "Acme Ltd\t1,200", "without gridlines wide gaps split columns")
        eq(RowSplitter.rowText([], columns: [], gap: 30), "")
        eq(RowSplitter.rowText([w(45, 80, "Ltd"), w(10, 40, "Acme")], columns: [], gap: 30), "Acme Ltd", "words are put in order")
        eq(TextRecognizer.latinLookalikes("Асте"), "Acme", "Cyrillic look-alikes read as Latin")
        eq(TextRecognizer.latinLookalikes("Москва"), "Москва", "real Cyrillic stays")
        eq(TextRecognizer.latinLookalikes("Acme"), "Acme")
    }

    // MARK: - Making the rows

    /// 300 × 121, gridlines every 30 px: four rows.
    private static func table() -> CGImage {
        var b = Bitmap(300, 121, white)
        for r in 0...4 { for x in 0..<300 { b.put(x, r * 30, (190, 190, 190)) } }
        return b.image()
    }

    /// A stand-in for OCR: an "x" in the middle of every 30 px row.
    nonisolated private static func xInEveryRow(_ image: CGImage) -> [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)] {
        stride(from: 0, to: image.height - 1, by: 30).map { (RowSplitter.Word(left: 10, right: 40, text: "x"), CGFloat($0 + 10), CGFloat($0 + 20)) }
    }

    private static func jobs() {
        let image = table()
        let collection = ClipStore.Collection(id: 7, name: "Orders", created: 0, rows: 50)
        let model = SplitModel(image: image, plain: image, name: "Invoices", collections: [collection])
        eq(model.cuts, [30, 60, 90])
        eq(model.rowCount, 4)
        model.header = .repeat
        eq(model.rowCount, 3, "a repeated header isn't a row of its own")
        let batch = model.job().run(read: xInEveryRow)
        eq(batch.name, "Invoices")
        eq(batch.rows.count, 3)
        eq(batch.rows.first?.image.height, 60, "header (30 px) + row (30 px)")
        eq(batch.rows.map(\.text), ["x", "x", "x"], "each row gets its own words")

        model.header = .skip
        eq(model.rowCount, 3, "a left-out header")
        let skipped = model.job().run(read: { _ in [] })
        eq(skipped.rows.count, 3)
        eq(skipped.rows.first?.image.height, 30, "just the row")
        eq(skipped.into, nil)

        model.into = 7
        eq(model.job().into, 7, "rows go into a chosen collection")
        let saved = SplitRowsBridge.collections
        SplitRowsBridge.collections = { [] } // deleted in the meantime
        model.refreshCollections()
        eq(model.job().into, nil, "a new collection instead, once it's gone")
        SplitRowsBridge.collections = saved

        let loose = SplitModel(image: image, plain: image, name: "Invoices", collections: [collection], toCollection: false)
        loose.into = 7
        let looseBatch = loose.job().run(read: xInEveryRow)
        check(batch.collection, "rows are a collection by default")
        check(!looseBatch.collection, "rows for the history")
        eq(looseBatch.into, nil, "an earlier choice of collection doesn't apply")
        eq(looseBatch.rows.count, 4)

        eq(Tool.starting.count, 10, "every tool but Crop and Ruler")
        eq(Tool.starting(named: "box"), .box)
        eq(Tool.starting.map { Tool.starting(named: $0.storedName) }, Tool.starting, "each is read back by name")
        eq(Tool.starting(named: "crop"), nil, "an editor doesn't start on Crop")
        eq(Tool.starting(named: nil), nil)

        model.name = "  "
        eq(model.job().name, "Rows", "an empty name becomes Rows")

        model.addCut(4)
        eq(model.cuts, [30, 60, 90], "no cut next to the edge")
        model.addCut(45)
        eq(model.cuts, [30, 45, 60, 90], "a cut added in its place")

        var parts = DateComponents()
        (parts.year, parts.month, parts.day, parts.hour, parts.minute) = (2026, 12, 20, 14, 5)
        eq(SplitModel.defaultName(Calendar.current.date(from: parts)!), "Rows, 20 Dec 14:05")
    }

    // MARK: - A real table, read by the real OCR

    /// Three rows of text in two columns, with gridlines: 720 × 211 px, rows 70 px tall, a
    /// column line at x = 360. (The harness's `--debug-split` opens it when no image is given.)
    static func sampleTable(cells: [(String, String)] = [("Acme", "1200"), ("Bolt", "3400"), ("Core", "5600")]) -> CGImage {
        let rowH = 70, w = 720, h = rowH * cells.count + 1
        let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: 1, y: -1) // top-left origin
        ctx.setFillColor(CGColor(gray: 1, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.setFillColor(CGColor(srgbRed: 200 / 255, green: 200 / 255, blue: 200 / 255, alpha: 1))
        for r in 0...cells.count { ctx.fill(CGRect(x: 0, y: r * rowH, width: w, height: 1)) }
        ctx.fill(CGRect(x: 360, y: 0, width: 1, height: h))
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
        let font: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 34), .foregroundColor: NSColor.black]
        for (r, (a, b)) in cells.enumerated() {
            let y = CGFloat(r * rowH) + 14
            NSAttributedString(string: a, attributes: font).draw(at: NSPoint(x: 30, y: y))
            NSAttributedString(string: b, attributes: font).draw(at: NSPoint(x: 400, y: y))
        }
        NSGraphicsContext.restoreGraphicsState()
        return ctx.makeImage()!
    }

    /// A long table like a block explorer's: `rows` rows 90 px tall, each a truncated hash
    /// ("0x8df8e4...b963a6"), a date, a block number and an amount, in 26 px type, 2000 px wide.
    /// Returns the image and each row's hash ending.
    static func hashTable(rows: Int = 80) -> (image: CGImage, endings: [String]) {
        var generator = SystemRandomNumberGenerator()
        let hex = Array("0123456789abcdef")
        func hexes(_ n: Int) -> String { String((0..<n).map { _ in hex[Int.random(in: 0..<16, using: &generator)] }) }
        let rowH = 90, w = 2000, h = rowH * rows + 1
        let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                            space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: 1, y: -1)
        ctx.setFillColor(CGColor(srgbRed: 0.08, green: 0.08, blue: 0.09, alpha: 1))
        ctx.fill(CGRect(x: 0, y: 0, width: w, height: h))
        ctx.setFillColor(CGColor(srgbRed: 0.2, green: 0.2, blue: 0.22, alpha: 1))
        for r in 0...rows { ctx.fill(CGRect(x: 0, y: r * rowH, width: w, height: 1)) }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(cgContext: ctx, flipped: true)
        let font: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 26, weight: .medium), .foregroundColor: NSColor.white]
        let dim: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 26), .foregroundColor: NSColor.gray]
        var endings: [String] = []
        for r in 0..<rows {
            let ending = hexes(6)
            endings.append(ending)
            let y = CGFloat(r * rowH) + 28
            NSAttributedString(string: "0x\(hexes(6))...\(ending)", attributes: font).draw(at: NSPoint(x: 20, y: y))
            NSAttributedString(string: "2026/12/15 18:\(10 + r % 50):53", attributes: dim).draw(at: NSPoint(x: 420, y: y))
            NSAttributedString(string: "\(33794845 - r * 7)", attributes: font).draw(at: NSPoint(x: 800, y: y))
            NSAttributedString(string: "0.000\(70128 + r)", attributes: dim).draw(at: NSPoint(x: 1700, y: y))
        }
        NSGraphicsContext.restoreGraphicsState()
        return (ctx.makeImage()!, endings)
    }

    /// Every hash in a long table is read, so a search for its ending finds the row.
    private static func hashTable() {
        let (image, endings) = hashTable()
        let model = SplitModel(image: image, plain: image, name: "Hashes", collections: [])
        eq(model.rowCount, endings.count, "the long table's rows")
        let started = Date()
        let banded = model.job().run(read: TextRecognizer.words(in:))
        let seconds = Date().timeIntervalSince(started)
        let found = zip(banded.rows, endings).filter { $0.0.text.lowercased().contains($0.1) }.count
        // The old way, one pass over the whole image, for comparison (not a check).
        let whole = TextRecognizer.words(in: image)
        let wholeFound = RowSplitter.rows(model.cuts, height: image.height).enumerated().filter { i, strip in
            i < endings.count && whole.contains { ($0.top + $0.bottom) / 2 >= CGFloat(strip.top) && ($0.top + $0.bottom) / 2 < CGFloat(strip.bottom) && $0.word.text.lowercased().contains(endings[i]) }
        }.count
        print(String(format: "INFO long table: %d of %d hash endings read in bands (%.1f s); one pass over the whole image read %d", found, endings.count, seconds, wholeFound))
        check(found >= endings.count - 1, "hash endings read in a long table: \(found) of \(endings.count)")
    }

    private static func realTable() {
        let image = sampleTable()
        let model = SplitModel(image: image, plain: image, name: "Prices", collections: [])
        eq(model.cuts, [70, 140], "the real table's rows")
        eq(model.columns, [360], "the real table's column line")
        let batch = model.job().run(read: TextRecognizer.words(in:))
        eq(batch.rows.map(\.text), ["Acme\t1200", "Bolt\t3400", "Core\t5600"], "rows read into tab-separated columns")
    }
}
