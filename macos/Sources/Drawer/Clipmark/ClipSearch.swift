import Foundation

/// Finding clips: what the user types in the history's search box.
/// A port of the Windows app's `clipmark/src/search.rs`.
///
/// Words are matched against a clip's text and its app (all must match): a word that appears
/// as-is ranks highest, especially at the start of a word. With `fuzzy` (Settings › Clipmark ›
/// Fuzzy search, off by default) a word also matches its letters in order (`gtcm` finds "git
/// commit"). Filters narrow the list first:
/// - `is:pinned`
/// - `type:text|image|file|link|email|color|path`
/// - `app:<name>`, matching the start of the app's name (`app:saf` → Safari)
struct ClipQuery: Equatable {
    var words: [String] = []
    var pinnedOnly = false
    /// A `type:` value (lowercase).
    var kind: String?
    /// An `app:` value (lowercase).
    var app: String?
    /// Also match a word's letters in order, not only the word as-is.
    var fuzzy = true

    init(words: [String] = [], pinnedOnly: Bool = false, kind: String? = nil, app: String? = nil) {
        self.words = words
        self.pinnedOnly = pinnedOnly
        self.kind = kind
        self.app = app
    }

    init(parsing text: String, fuzzy: Bool = true) {
        self.fuzzy = fuzzy
        for token in text.split(whereSeparator: \.isWhitespace) {
            let lower = token.lowercased()
            if lower == "is:pinned" {
                pinnedOnly = true
            } else if lower.hasPrefix("type:"), lower.count > 5 {
                var v = String(lower.dropFirst(5))
                while v.hasSuffix("s") { v.removeLast() } // "files", "links" work too
                kind = v
            } else if lower.hasPrefix("app:"), lower.count > 4 {
                app = String(lower.dropFirst(4))
            } else {
                words.append(lower)
            }
        }
    }

    var isEmpty: Bool { words.isEmpty && !pinnedOnly && kind == nil && app == nil }

    private func passesFilters(_ clip: Clip) -> Bool {
        if pinnedOnly && !clip.pinned { return false }
        if let kind {
            let ok = switch kind {
            case "image": clip.kind == .image
            case "file": clip.kind == .files
            case "text": clip.kind == .text
            default: clip.kind == .text && clip.textKind.filterName == kind
            }
            if !ok { return false }
        }
        if let app, !clip.source.lowercased().hasPrefix(app) { return false }
        return true
    }

    /// How well `clip` matches (higher is better), or nil if it doesn't.
    func score(_ clip: Clip) -> Int? {
        guard passesFilters(clip) else { return nil }
        let text = Array(String(clip.text.prefix(20_000)).lowercased())
        let source = Array(clip.source.lowercased())
        var total = 0
        for word in words {
            let w = Array(word)
            let inText = wordScore(w, text, fuzzy: fuzzy)
            let inSource = wordScore(w, source, fuzzy: fuzzy).map { $0 / 2 }
            guard let best = [inText, inSource].compactMap({ $0 }).max() else { return nil }
            total += best
        }
        return total
    }
}

/// `word` in `hay`: as-is (more at the start of a word, most at the very start), or failing
/// that, with `fuzzy`, its letters in order within a short stretch (see `compactSpan`),
/// tighter first.
func wordScore(_ word: [Character], _ hay: [Character], fuzzy: Bool = true) -> Int? {
    if word.isEmpty { return 0 }
    if let at = firstIndex(of: word, in: hay) {
        let startsWord = at == 0 || !(hay[at - 1].isLetter || hay[at - 1].isNumber)
        return 1000 + (at == 0 ? 300 : startsWord ? 200 : 0) - min(at, 200)
    }
    guard fuzzy, let span = compactSpan(word, hay) else { return nil }
    return 500 - (span - word.count) * 10
}

private func firstIndex(of word: [Character], in hay: [Character]) -> Int? {
    guard word.count <= hay.count else { return nil }
    for start in 0...(hay.count - word.count) where hay[start] == word[0] {
        var ok = true
        for k in 1..<word.count where hay[start + k] != word[k] { ok = false; break }
        if ok { return start }
    }
    return nil
}

/// The shortest stretch of `hay` holding `word`'s letters in order, if it's at most three times
/// the word's length plus two. Without that limit a short word would match nearly any long
/// clip, its letters scattered over pages.
func compactSpan(_ word: [Character], _ hay: [Character]) -> Int? {
    let limit = word.count * 3 + 2
    var best: Int?
    for start in hay.indices where hay[start] == word[0] {
        var at = start
        var matched = true
        for wc in word.dropFirst() {
            let end = min(hay.count, start + limit)
            guard at + 1 < end, let i = (at + 1..<end).first(where: { hay[$0] == wc }) else {
                matched = false
                break
            }
            at = i
        }
        if matched {
            let span = at - start + 1
            best = min(best ?? span, span)
            if span == word.count { break }
        }
    }
    return best
}

/// The indices of `clips` that match, best first. With no words, the list keeps its order
/// (pinned first, then most recent) and only filters apply.
func searchClips(_ clips: [Clip], _ query: ClipQuery) -> [Int] {
    var hits: [(Int, Int)] = clips.enumerated().compactMap { i, c in query.score(c).map { (i, $0) } }
    if !query.words.isEmpty {
        // Stable: equal scores keep the list's order.
        hits = hits.enumerated().sorted { a, b in
            a.element.1 != b.element.1 ? a.element.1 > b.element.1 : a.offset < b.offset
        }.map(\.element)
    }
    return hits.map(\.0)
}
