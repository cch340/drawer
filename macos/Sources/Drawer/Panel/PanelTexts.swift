import Foundation

/// A snippet Drawer's panel can put in.
struct PanelSnippet: Equatable, Sendable {
    let id: Int
    /// May be empty: the snippet is only kept to be found.
    let abbreviation: String
    /// Its text on one line, variables as they're written.
    let text: String
}

/// A clip Drawer's panel can paste.
struct PanelClip: Equatable, Sendable {
    let id: Int64
    let symbol: String
    /// The line of it that has what was typed.
    let line: String
}

/// The person's snippets and clips, ready for Drawer's panel to search: each only while its switch in
/// Settings is on. Made off the main thread each time the panel opens. Pure.
struct PanelTexts: Sendable {
    /// How many snippets, and how many clips, are listed at most. Both have a window with all of them.
    static let most = 3

    private let snippets: [(snippet: PanelSnippet, name: PanelRanking.Name, text: Searchable)]
    private let clips: [(clip: Clip, text: String, searchable: Searchable)]

    /// `clips`: in the history's order, the pinned ones first and then the newest.
    init(snippets: SnippetLibrary = SnippetLibrary(), clips: [Clip] = []) {
        self.snippets = snippets.choosable.map { group, s in
            (PanelSnippet(id: s.id, abbreviation: s.abbreviation, text: s.text.split(whereSeparator: \.isNewline).joined(separator: " ")),
             .init([s.abbreviation]), Searchable("\(s.abbreviation) \(s.text) \(group.name)"))
        }
        self.clips = clips.compactMap { clip in
            // Files by name: their paths have the same folders in them. And not by the app a clip came
            // from, as the history does: "safari" would list whatever was copied there last.
            let text = clip.kind == .files ? clip.files.map(\.lastPathComponent).joined(separator: "\n") : String(clip.text.prefix(20_000))
            return text.isEmpty ? nil : (clip, text, Searchable(text))
        }
    }

    /// The snippets and then the clips that `typed` finds, best first.
    func found(_ typed: String) -> [PanelItem] {
        let typed = PanelRanking.fold(typed)
        let words = typed.split(whereSeparator: \.isWhitespace).map(String.init)
        guard let first = words.first else { return [] }
        let bytes = words.map { Array($0.utf8) }

        // By its abbreviation, then by its text or its group's name.
        let named = snippets.map { $0.name.match(typed) }
        let inText = zip(snippets, named).map { $1 == nil ? $0.text.match(bytes) : nil }
        // Not called `snippets`: the compiler on GitHub's Macs would take the one in the closure for this one.
        let foundSnippets = [named, inText].flatMap { matches in
            zip(matches, snippets).enumerated().compactMap { i, one in one.0.map { (match: $0, at: i, snippet: one.1.snippet) } }
                .sorted { ($0.match, $0.at) < ($1.match, $1.at) }
        }.prefix(Self.most).map { PanelItem.snippet($0.snippet) }

        var starting: [Int] = [], inside: [Int] = []
        for (i, one) in clips.enumerated() {
            guard let match = one.searchable.match(bytes) else { continue }
            if match == .words { starting.append(i) } else if inside.count < Self.most { inside.append(i) }
            if starting.count == Self.most { break }
        }
        return foundSnippets + (starting + inside).prefix(Self.most).map { i in
            let clip = clips[i].clip
            return .clip(PanelClip(id: clip.id, symbol: symbol(for: clip), line: Self.line(of: clips[i].text, with: first)))
        }
    }

    /// The line of `text` that has `word`, where it starts one if it does, and from shortly before it when
    /// it's far along.
    static func line(of text: String, with word: String) -> String {
        var found: Range<String.Index>?, from = text.startIndex
        while let next = text.range(of: word, options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], range: from..<text.endIndex) {
            let starts = next.lowerBound == text.startIndex || !{ $0.isLetter || $0.isNumber }(text[text.index(before: next.lowerBound)])
            if found == nil || starts { found = next }
            if starts { break }
            from = next.upperBound
        }
        guard let found else { return oneLine(text, 160) }
        let line = text.lineRange(for: found)
        guard text.distance(from: line.lowerBound, to: found.lowerBound) > 50 else { return oneLine(String(text[line]), 160) }
        let near = text.index(found.lowerBound, offsetBy: -24)
        let start = text[near..<found.lowerBound].firstIndex(where: \.isWhitespace) ?? near
        return "…" + oneLine(String(text[start..<line.upperBound]), 160)
    }

    /// Text that's searched with every letter typed: capitals and accents are out of the way already.
    struct Searchable: Sendable {
        private let bytes: [UInt8]

        init(_ text: String) { bytes = Array(PanelRanking.fold(text).utf8) }

        /// `.words` when each of `words` starts a word in it, `.part` when one is only inside a word, which
        /// takes three letters, as for names.
        func match(_ words: [[UInt8]]) -> PanelRanking.Match? {
            var match = PanelRanking.Match.words
            for word in words {
                switch place(of: word) {
                case .start: continue
                case .inside where word.count > 2: match = .part
                default: return nil
                }
            }
            return match
        }

        private enum Place { case start, inside, nowhere }

        private func place(of word: [UInt8]) -> Place {
            guard let first = word.first else { return .nowhere }
            func isLetter(_ byte: UInt8) -> Bool { (0x30...0x39).contains(byte) || (0x61...0x7A).contains(byte) }
            return bytes.withUnsafeBytes { hay in
                guard let base = hay.baseAddress else { return .nowhere }
                var place = Place.nowhere, from = 0
                while let hit = memmem(base + from, hay.count - from, word, word.count) {
                    let at = UnsafeRawPointer(hit) - base
                    // Chinese and Japanese have no spaces between words, so any place in them will do.
                    if at == 0 || first >= 0x80 || !isLetter(hay[at - 1]) { return .start }
                    place = .inside
                    from = at + 1
                }
                return place
            }
        }
    }
}
