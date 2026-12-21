import CoreGraphics
import Foundation

/// Split Rows: cutting a screenshot of a table (Excel, a web page) into one image per row, for
/// Clipmark to keep as a collection. A port of the Windows app's `cropmark/src/split.rs`, with
/// the same numbers.
///
/// Where the cuts go, in order of trust:
/// 1. Gridlines: thin lines across most of the width (Excel, bordered web tables).
/// 2. Banding: the background color changing from row to row (striped tables).
/// 3. Gaps: blank strips between lines of text (tables with neither).
///
/// The cuts are only a first guess: the editor shows them and lets the person move, add and
/// remove them. Each row's text (read by OCR) becomes the clip's searchable text; its columns
/// are split by the table's vertical gridlines when it has them, else by wide gaps between
/// words, and joined with tabs so the text pastes into spreadsheet cells.
enum RowSplitter {
    /// A gridline must cross at least this share of the width.
    static let lineSpan: Float = 0.6
    /// The smallest row kept, in pixels; thinner slices are merged into their neighbor.
    static let minRow = 8
    /// Two pixels differ when their luminance does by at least this much (0–255).
    static let lineContrast: Int32 = 12

    /// An image's luminance, row by row.
    struct Luma {
        let width: Int
        let height: Int
        let values: [Int32]

        init(width: Int, height: Int, values: [Int32]) {
            self.width = width
            self.height = height
            self.values = values
        }

        init?(_ image: CGImage) {
            guard let buffer = PixelBuffer(image) else { return nil }
            self.init(width: buffer.width, height: buffer.height, values: buffer.luma())
        }

        /// Columns become rows.
        var transposed: Luma {
            var out = [Int32](repeating: 0, count: values.count)
            for y in 0..<height {
                for x in 0..<width { out[x * height + y] = values[y * width + x] }
            }
            return Luma(width: height, height: width, values: out)
        }
    }

    /// The y of each horizontal gridline (the middle of its thickness).
    static func horizontalLines(_ l: Luma) -> [Int] {
        linesIn(l.values, len: l.width, count: l.height)
    }

    /// The x of each vertical gridline.
    static func verticalLines(_ l: Luma) -> [Int] {
        horizontalLines(l.transposed)
    }

    /// Lines across `l` (`count` lines, each `len` long): a run of 1–3 lines whose pixels stand
    /// out from both 2–3 lines before and after, across `lineSpan` of their length.
    private static func linesIn(_ l: [Int32], len: Int, count: Int) -> [Int] {
        func standsOut(_ d1: Int32, _ d2: Int32) -> Bool {
            abs(d1) >= lineContrast && abs(d2) >= lineContrast && d1.signum() == d2.signum()
        }
        func isLine(_ y: Int) -> Bool {
            if y < 2 || y + 2 >= count { return false }
            let up = y >= 3 ? y - 3 : y - 2, down = min(y + 3, count - 1)
            let row = y * len, above = (y - 2) * len, below = min(y + 2, count - 1) * len
            let farAbove = up * len, farBelow = down * len
            var hits = 0
            l.withUnsafeBufferPointer { p in
                for x in 0..<len {
                    let v = p[row + x]
                    if standsOut(v - p[above + x], v - p[below + x]) || standsOut(v - p[farAbove + x], v - p[farBelow + x]) {
                        hits += 1
                    }
                }
            }
            return Float(hits) >= lineSpan * Float(len)
        }
        var out: [Int] = []
        var y = 0
        while y < count {
            if isLine(y) {
                let start = y
                while y < count, isLine(y) { y += 1 }
                // A thick band is a filled row, not a line.
                if y - start <= 3 { out.append((start + y - 1) / 2) }
            } else {
                y += 1
            }
        }
        return out
    }

    /// The background luminance of each row: its most common value (text doesn't move it).
    private static func rowBackgrounds(_ l: Luma) -> [Int32] {
        (0..<l.height).map { y in
            var hist = [Int](repeating: 0, count: 64)
            for x in 0..<l.width { hist[Int(l.values[y * l.width + x] / 4)] += 1 }
            // The last of equally common values, as Rust's `max_by_key` picks.
            var best = 0
            for i in hist.indices where hist[i] >= hist[best] { best = i }
            return Int32(best * 4 + 2)
        }
    }

    /// Where the background changes and stays changed for at least `minRow` rows (striped rows).
    private static func bandEdges(_ l: Luma) -> [Int] {
        let bg = rowBackgrounds(l)
        var edges: [Int] = []
        var current = bg.first ?? 0
        var y = 1
        while y < bg.count {
            if abs(bg[y] - current) >= 6 {
                let stays = bg[y..<min(y + minRow, bg.count)].allSatisfy { abs($0 - bg[y]) < 6 }
                if stays {
                    edges.append(y)
                    current = bg[y]
                    y += minRow
                    continue
                }
            }
            y += 1
        }
        return edges
    }

    /// The middle of each blank strip between bands of text.
    private static func textGaps(_ l: Luma) -> [Int] {
        let bg = rowBackgrounds(l)
        let w = Float(max(l.width, 1))
        let inked: [Bool] = (0..<l.height).map { y in
            var n = 0
            for x in 0..<l.width where abs(l.values[y * l.width + x] - bg[y]) > 40 { n += 1 }
            return Float(n) / w > 0.002
        }
        var cuts: [Int] = []
        var y = 0
        var seenText = false
        while y < inked.count {
            if inked[y] {
                seenText = true
                y += 1
                continue
            }
            let start = y
            while y < inked.count, !inked[y] { y += 1 }
            // A gap between two bands of text (not the margin at the top or bottom).
            if seenText, y < inked.count, y - start >= 3 { cuts.append((start + y) / 2) }
        }
        return cuts
    }

    /// Drops cuts too close to the edges or to each other, keeping rows at least `minRow` tall.
    static func tidy(_ cuts: [Int], height: Int) -> [Int] {
        var out: [Int] = []
        for c in Set(cuts).sorted() {
            if c < minRow || c + minRow > height { continue }
            if let last = out.last, c - last < minRow { continue }
            out.append(c)
        }
        return out
    }

    /// Where to cut into rows (y positions, top to bottom, not including 0 or the height).
    static func findCuts(_ l: Luma) -> [Int] {
        let h = l.height
        let lines = tidy(horizontalLines(l), height: h)
        if lines.count >= 2 { return lines }
        let bands = tidy(bandEdges(l), height: h)
        if bands.count >= 2 { return bands }
        return tidy(textGaps(l), height: h)
    }

    /// The rows between `cuts`: (top, bottom) pairs covering the whole height.
    static func rows(_ cuts: [Int], height: Int) -> [(top: Int, bottom: Int)] {
        var edges = [0]
        edges.append(contentsOf: cuts.filter { $0 > 0 && $0 < height })
        edges.append(height)
        return zip(edges, edges.dropFirst()).filter { $0.1 > $0.0 }.map { (top: $0.0, bottom: $0.1) }
    }

    /// One row's image: the strip from `top` to `bottom`, with `header` (another strip) above it
    /// when the header is repeated.
    static func rowImage(_ image: CGImage, _ row: (top: Int, bottom: Int), header: (top: Int, bottom: Int)?) -> CGImage? {
        func strip(_ r: (top: Int, bottom: Int)) -> CGImage? {
            image.cropping(to: CGRect(x: 0, y: r.top, width: image.width, height: r.bottom - r.top))
        }
        guard let body = strip(row) else { return nil }
        guard let header, let head = strip(header) else { return body }
        let w = image.width, h = head.height + body.height
        guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                                  space: image.colorSpace ?? CGColorSpace(name: CGColorSpace.sRGB)!,
                                  bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
        else { return body }
        // Bottom-left origin: the row first, the header above it.
        ctx.draw(body, in: CGRect(x: 0, y: 0, width: w, height: body.height))
        ctx.draw(head, in: CGRect(x: 0, y: body.height, width: w, height: head.height))
        return ctx.makeImage()
    }

    /// A word the OCR found, with where it is across the row (pixels).
    struct Word: Equatable, Sendable {
        var left: CGFloat
        var right: CGFloat
        var text: String
    }

    /// A row's words as tab-separated columns. With `columns` (the x of each vertical gridline)
    /// words fall into the column they're in; without, a gap wider than `gap` starts a new column.
    static func rowText(_ words: [Word], columns: [Int], gap: CGFloat) -> String {
        // Swift's sort isn't stable; the index keeps words at the same x in their order.
        let words = words.enumerated()
            .filter { !$0.element.text.trimmingCharacters(in: .whitespaces).isEmpty }
            .sorted { $0.element.left != $1.element.left ? $0.element.left < $1.element.left : $0.offset < $1.offset }
            .map(\.element)
        guard let first = words.first else { return "" }
        var cells: [[String]] = []
        if !columns.isEmpty {
            // A word's column: how many lines are left of its middle.
            func column(_ w: Word) -> Int { columns.filter { CGFloat($0) < (w.left + w.right) / 2 }.count }
            let last = words.map(column).max() ?? 0
            cells = Array(repeating: [], count: last + 1)
            for w in words { cells[column(w)].append(w.text) }
            // A line left of every word is the table's outer border: nothing is left of it.
            if CGFloat(columns[0]) < first.left { cells.removeFirst() }
        } else {
            var right = -CGFloat.greatestFiniteMagnitude
            for w in words {
                if cells.isEmpty || w.left - right > gap { cells.append([]) }
                cells[cells.count - 1].append(w.text)
                right = max(right, w.right)
            }
        }
        var text = cells.map { $0.joined(separator: " ") }.joined(separator: "\t")
        while text.hasSuffix("\t") { text.removeLast() }
        return text
    }
}

/// What to do with the table's first row (usually the column titles).
enum SplitHeader: String, CaseIterable, Identifiable, Sendable {
    /// It's a row like the others.
    case row
    /// Put it on top of every row's picture, and don't send it alone.
    case `repeat`
    /// Leave it out: the next page of a table you already have the titles for.
    case skip

    var id: String { rawValue }

    var title: String {
        switch self {
        case .row: "Keep as a row"
        case .repeat: "Repeat on each row"
        case .skip: "Leave out"
        }
    }

    var hint: String {
        switch self {
        case .row: "The first row is sent like the others"
        case .repeat: "The column titles go on top of every row's picture"
        case .skip: "Don't send the first row (the titles again, on the next page of a table)"
        }
    }
}

/// Rows ready for Clipmark: a name for the collection, and each row's picture and text.
struct RowBatch: @unchecked Sendable {
    var name: String
    var rows: [(image: CGImage, text: String)]
    /// Add to the end of this existing collection instead of making a new one.
    var into: Int64?
    /// Keep the rows as a collection; off, they go into the history as ordinary clips.
    var collection = true
}

/// The words each band read, filled in from several threads at once.
private final class WordsFound: @unchecked Sendable {
    private var bands: [[(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)]]
    private let lock = NSLock()

    init(count: Int) { bands = Array(repeating: [], count: count) }

    func set(_ i: Int, _ words: [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)]) {
        lock.withLock { bands[i] = words }
    }

    var all: [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)] { lock.withLock { bands.flatMap { $0 } } }
}

/// What it takes to make the rows, off the main thread (everything but the editor's state).
struct SplitJob: @unchecked Sendable {
    let image: CGImage
    let plain: CGImage
    let cuts: [Int]
    let columns: [Int]
    let header: SplitHeader
    let name: String
    let into: Int64?
    let collection: Bool

    static func rowCount(cuts: [Int], height: Int, header: SplitHeader) -> Int {
        let n = RowSplitter.rows(cuts, height: height).count
        return header == .row ? n : max(n - 1, 0)
    }

    var rowCount: Int { Self.rowCount(cuts: cuts, height: image.height, header: header) }

    /// The tallest band of rows read in one OCR pass, in pixels. Vision reads a big image at a
    /// reduced size, so one pass over a long table blurs small text (hashes, IDs) into
    /// misreadings; bands of rows keep it at full resolution. A taller row is a band of its own.
    static let bandHeight = 600

    /// Consecutive rows grouped into bands of at most `bandHeight` pixels.
    static func bands(_ strips: [(top: Int, bottom: Int)]) -> [(top: Int, bottom: Int)] {
        var out: [(top: Int, bottom: Int)] = []
        for strip in strips {
            if let last = out.last, strip.bottom - last.top <= bandHeight {
                out[out.count - 1].bottom = strip.bottom
            } else {
                out.append(strip)
            }
        }
        return out
    }

    /// Cuts the rows and gives each the text `read` finds in it. `read` reads the words of one
    /// band of rows (`TextRecognizer.words`, or a stand-in for the checks), each with its
    /// vertical extent in pixels from the band's top; bands are read in parallel. A word belongs
    /// to the row its middle is in.
    func run(read: @Sendable (CGImage) -> [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)]) -> RowBatch {
        let strips = RowSplitter.rows(cuts, height: image.height)
        let first = header == .row ? nil : strips.first
        let repeated = header == .repeat ? first : nil
        let gap = max(CGFloat(image.width) * 0.02, 16)
        let bands = Self.bands(Array(strips.dropFirst(first == nil ? 0 : 1)))
        let found = WordsFound(count: bands.count)
        let plain = plain
        DispatchQueue.concurrentPerform(iterations: bands.count) { i in
            let band = bands[i]
            guard let crop = plain.cropping(to: CGRect(x: 0, y: band.top, width: plain.width, height: band.bottom - band.top)) else { return }
            let offset = CGFloat(band.top)
            found.set(i, read(crop).map { ($0.word, $0.top + offset, $0.bottom + offset) })
        }
        let words = found.all
        let rows: [(image: CGImage, text: String)] = strips.dropFirst(first == nil ? 0 : 1).compactMap { strip in
            guard let picture = RowSplitter.rowImage(image, strip, header: repeated) else { return nil }
            let mine = words.filter {
                let mid = ($0.top + $0.bottom) / 2
                return mid >= CGFloat(strip.top) && mid < CGFloat(strip.bottom)
            }.map(\.word)
            return (picture, RowSplitter.rowText(mine, columns: columns, gap: gap))
        }
        return RowBatch(name: name, rows: rows, into: into, collection: collection)
    }
}
