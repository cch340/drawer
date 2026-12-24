import CoreGraphics
import Foundation

/// Reading saved table rows again: a collection's rows keep the text the OCR gave when they were
/// split, so a better reading only reaches them this way. The saved text is corrected word by
/// word rather than replaced: it knows the table's columns, leaves out a header repeated on every
/// picture, and has nothing from what was drawn on the picture since. A port of the Windows app's
/// `cropmark/src/reread.rs`.
enum RowReread {
    struct Row: Sendable {
        let id: Int64
        let png: Data
        let text: String
    }

    struct Change: Equatable, Sendable {
        let id: Int64
        let old: String
        let new: String
    }

    typealias Read = @Sendable (CGImage) -> [(word: RowSplitter.Word, top: CGFloat, bottom: CGFloat)]

    /// The rows whose text changed, read with `read` (the OCR) a few at a time. Blocking; call it
    /// off the main thread.
    static func run(_ rows: [Row], read: Read) -> [Change] {
        guard !rows.isEmpty else { return [] }
        // Each reading is two passes of Vision's: leave the Mac room for other work.
        let threads = min(max(ProcessInfo.processInfo.activeProcessorCount / 3, 1), 4, rows.count)
        let found = Found()
        DispatchQueue.concurrentPerform(iterations: threads) { thread in
            for i in stride(from: thread, to: rows.count, by: threads) {
                let row = rows[i]
                autoreleasepool {
                    guard let picture = ClipboardIO.picture(png: row.png)?.image else { return }
                    let new = corrected(row.text, read(picture).map(\.word), gap: max(CGFloat(picture.width) * 0.02, 16))
                    if new != row.text { found.add(i, Change(id: row.id, old: row.text, new: new)) }
                }
            }
        }
        return found.all
    }

    private final class Found: @unchecked Sendable {
        private let lock = NSLock()
        private var changes: [Int: Change] = [:]
        func add(_ i: Int, _ change: Change) { lock.withLock { changes[i] = change } }
        var all: [Change] { lock.withLock { changes.sorted { $0.key < $1.key }.map(\.value) } }
    }

    /// `old`, a row's saved text, with its misread words replaced by the ones in `words` (the same
    /// row, read again) that are most like them. A row saved without text gets all of `words`.
    static func corrected(_ old: String, _ words: [RowSplitter.Word], gap: CGFloat) -> String {
        if old.allSatisfy(\.isWhitespace) { return RowSplitter.rowText(words, columns: [], gap: gap) }
        var cells = old.split(separator: "\t", omittingEmptySubsequences: false).map { cell in
            cell.split(separator: " ", omittingEmptySubsequences: false).map { TextRecognizer.digitsInNumbers(String($0)) }
        }
        var left: [String?] = words.enumerated()
            .sorted { ($0.element.left, $0.offset) < ($1.element.left, $1.offset) }
            .map { $0.element.text.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }

        // Words read the same both times are right; what's left over are the differences.
        var open: [(cell: Int, word: Int)] = []
        for (c, cell) in cells.enumerated() {
            for (w, word) in cell.enumerated() {
                if let same = left.firstIndex(where: { $0 == word }) {
                    left[same] = nil as String?
                } else if !word.isEmpty, !isWholeHex(word) {
                    open.append((c, w))
                }
            }
        }
        // The most alike first; between equals, the ones nearest in the row's order.
        var pairs: [(score: Double, apart: Int, open: Int, new: Int)] = []
        for (o, at) in open.enumerated() {
            for (n, word) in left.enumerated() {
                guard let word else { continue }
                let score = likeness(cells[at.cell][at.word], word)
                if score >= 0.6 { pairs.append((score, abs(o - n), o, n)) }
            }
        }
        pairs.sort { ($1.score, $0.apart, $0.open, $0.new) < ($0.score, $1.apart, $1.open, $1.new) }
        var done = Set<Int>()
        var joined: [String] = []
        for pair in pairs where !done.contains(pair.open) {
            guard let word = left[pair.new] else { continue }
            left[pair.new] = nil as String?
            done.insert(pair.open)
            let at = open[pair.open]
            if isWholeHex(word), !cells[at.cell][at.word].contains(tail(word)) { joined.append(tail(word)) }
            cells[at.cell][at.word] = word
        }
        // A hash that had been split at its dots is whole again: its loose end goes.
        for (o, at) in open.enumerated() where !done.contains(o) {
            let end = String(cells[at.cell][at.word].drop(while: isDot))
            if let j = joined.firstIndex(where: { sameLetters($0, end) >= 0.6 }) {
                joined.remove(at: j)
                cells[at.cell][at.word] = ""
            }
        }
        return cells.map { $0.filter { !$0.isEmpty }.joined(separator: " ") }.joined(separator: "\t")
    }

    private static func isDot(_ c: Character) -> Bool { c == "." || c == "…" }

    /// The part of a shortened hash after its dots.
    private static func tail(_ word: String) -> String {
        word.lastIndex(where: isDot).map { String(word[word.index(after: $0)...]) } ?? word
    }

    /// A hash or address read whole, shortened ("0x7b30...cd62e8") or not: never replaced.
    static func isWholeHex(_ word: String) -> Bool {
        guard word.hasPrefix("0x") else { return false }
        let rest = word.dropFirst(2)
        func hex(_ s: Substring) -> Bool { s.count >= 4 && s.allSatisfy { $0.isASCII && $0.isHexDigit } }
        guard let dot = rest.firstIndex(where: isDot) else { return hex(rest) && rest.count >= 40 }
        return hex(rest[..<dot]) && hex(rest[dot...].drop(while: isDot))
    }

    /// How alike a saved word and one read again are, 0 to 1.
    private static func likeness(_ old: String, _ new: String) -> Double {
        // Only a whole hash is better than a misread one.
        if ["0x", "Ox", "ox"].contains(where: old.hasPrefix), !isWholeHex(new) { return 0 }
        // The start of a hash that was split at its dots: compare the starts.
        var start = Substring(old)
        while let last = start.last, isDot(last) { start.removeLast() }
        if start.count >= 6, start.count < old.count, isWholeHex(new) {
            return sameLetters(String(start), String(new.prefix { !isDot($0) }))
        }
        // A number stays a number.
        func isNumber(_ s: String) -> Bool {
            s.contains { $0.isASCII && $0.isNumber } && s.allSatisfy { ($0.isASCII && $0.isNumber) || ".,:/-+%".contains($0) }
        }
        if isNumber(old), !isNumber(new) { return 0 }
        return sameLetters(old, new)
    }

    /// 1 minus the share of letters to change to turn one word into the other (edit distance).
    private static func sameLetters(_ old: String, _ new: String) -> Double {
        let a = Array(old), b = Array(new)
        var row = Array(0...b.count) // one row of the table at a time
        for (i, x) in a.enumerated() {
            var diagonal = row[0]
            row[0] = i + 1
            for (j, y) in b.enumerated() {
                let cost = min(diagonal + (x == y ? 0 : 1), row[j] + 1, row[j + 1] + 1)
                diagonal = row[j + 1]
                row[j + 1] = cost
            }
        }
        return 1 - Double(row[b.count]) / Double(max(a.count, b.count, 1))
    }
}
