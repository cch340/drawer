import Foundation

/// What Drawer's panel lists for what's typed, and in which order. Pure; how well a name matches is
/// in `shared/panel-cases.json`, for Windows too.
enum PanelRanking {
    /// How well a name matches, best first.
    enum Match: Int, Comparable {
        /// The whole name; its start; the start of a word in it for every word typed; the first
        /// letters of its words (`vsc`, Visual Studio Code); its other words; a part of a word.
        case whole, start, words, initials, also, part

        static func < (a: Match, b: Match) -> Bool { a.rawValue < b.rawValue }
    }

    /// Something that can be found: its names, and other words that find it.
    struct Name {
        private let names: [(whole: String, words: [String], initials: [String])]
        private let also: [String]

        init(_ names: [String], also: String = "") {
            var seen: Set<String> = []
            self.names = names.filter { seen.insert($0).inserted }.map { name in
                let words = name.split { !$0.isLetter && !$0.isNumber }
                // TextEdit is also "edit", and 1Password "password".
                let pieces = words.map(Self.pieces)
                return (fold(name), (words + pieces.joined()).map { fold(String($0)) },
                        [words, Array(pieces.joined())].map { fold(String($0.compactMap(\.first))) })
            }
            self.also = also.split(whereSeparator: \.isWhitespace).map { fold(String($0)) }
        }

        /// The parts of a word written like TextEdit.
        private static func pieces(_ word: Substring) -> [Substring] {
            var parts: [Substring] = [], start = word.startIndex
            for (at, next) in zip(word.indices, word.indices.dropFirst()) where word[next].isUppercase && !word[at].isUppercase {
                parts.append(word[start..<next])
                start = next
            }
            return parts + [word[start...]]
        }

        /// nil when it doesn't match. `typed` as `fold` gives it.
        func match(_ typed: String) -> Match? { names.compactMap { match(typed, $0) }.min() }

        private func match(_ typed: String, _ name: (whole: String, words: [String], initials: [String])) -> Match? {
            let parts = typed.split(whereSeparator: \.isWhitespace)
            guard !parts.isEmpty else { return nil }
            let together = parts.joined(separator: " ")
            if name.whole == together { return .whole }
            if name.whole.hasPrefix(together) { return .start }
            func starts(_ part: Substring, _ words: [String]) -> Bool { words.contains { $0.hasPrefix(part) } }
            if parts.allSatisfy({ starts($0, name.words) }) { return .words }
            if parts.count == 1, together.count > 1, name.initials.contains(where: { $0.hasPrefix(together) }) { return .initials }
            if parts.allSatisfy({ starts($0, name.words) || starts($0, also) }) { return .also }
            let inside = parts.allSatisfy { part in
                starts(part, name.words) || starts(part, also) || part.count > 2 && (name.whole.contains(part) || also.contains { $0.contains(part) })
            }
            return inside ? .part : nil
        }
    }

    /// Capitals, accents and wide letters make no difference.
    static func fold(_ text: String) -> String {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
    }

    /// How many features and apps are listed at most.
    static let most = 8

    /// The items `typed` finds, best first: how well it matches, then how much each is used
    /// (`use`, 0 for never). Those never used take turns, a feature then an app, so that one kind
    /// doesn't push the other out.
    static func best(_ typed: String, _ things: [(item: PanelItem, name: Name)], use: (PanelItem) -> Double) -> [PanelItem] {
        struct Found { let item: PanelItem, match: Match, use: Double, turn: Int, isApp: Bool }
        let typed = fold(typed)
        var turns: [String: Int] = [:]
        let found = things.compactMap { thing -> Found? in
            guard let match = thing.name.match(typed) else { return nil }
            var isApp = false
            if case .app = thing.item { isApp = true }
            let use = use(thing.item)
            guard use == 0 else { return Found(item: thing.item, match: match, use: use, turn: 0, isApp: isApp) }
            let turn = turns["\(match)\(isApp)", default: 0]
            turns["\(match)\(isApp)"] = turn + 1
            return Found(item: thing.item, match: match, use: 0, turn: turn, isApp: isApp)
        }
        return found.sorted { a, b in
            if a.match != b.match { return a.match < b.match }
            if a.use != b.use { return a.use > b.use }
            if a.turn != b.turn { return a.turn < b.turn }
            return !a.isApp && b.isApp
        }.prefix(most).map(\.item)
    }

    /// How many files are listed at most, and how many of those are ones opened before, which are there at
    /// once. The index then has room for better ones.
    static let mostFiles = 6, mostOpened = 3

    /// The files opened before that `typed` finds, best first. `files`: newest first.
    static func opened(_ typed: String, _ files: [(file: PanelFile, name: Name)], use: (String) -> Double) -> [PanelFile] {
        let typed = fold(typed)
        return files.enumerated()
            .compactMap { i, one in one.name.match(typed).map { (match: $0, use: use(one.file.path), at: i, file: one.file) } }
            .sorted { ($0.match, -$0.use, $0.at) < ($1.match, -$1.use, $1.at) }
            .prefix(mostOpened).map(\.file)
    }

    /// `rows` with the `found` files that aren't there yet below those that are, as many as fit. What's
    /// there stays in its order: the person may be reading it. The first files go below the snippets and
    /// clips and before the web search, but after an address: Return on that mustn't turn into a file that
    /// happens to have its name.
    static func adding(_ found: [PanelFile], to rows: [PanelItem]) -> [PanelItem] {
        func isFile(_ item: PanelItem) -> Bool { if case .file = item { true } else { false } }
        let new = found.map(PanelItem.file).filter { !rows.contains($0) }.prefix(max(0, mostFiles - rows.count(where: isFile)))
        let last = rows.lastIndex {
            switch $0 {
            case .file, .clip, .snippet, .open: true
            default: false
            }
        }
        let at = last.map { $0 + 1 } ?? rows.firstIndex { $0.id == "=search" } ?? rows.endIndex
        return Array(rows[..<at]) + new + Array(rows[at...])
    }

    /// Everything the panel lists for `typed`, but for the files still being looked for. `canSearchClips`:
    /// the history is there to be searched, and its clips aren't in `texts`.
    static func rows(_ typed: String, _ things: [(item: PanelItem, name: Name)], texts: PanelTexts = PanelTexts(), files: [(file: PanelFile, name: Name)] = [],
                     canAllow: Bool = false, canSearchClips: Bool = false, web: WebSearch, use: (PanelItem) -> Double) -> [PanelItem] {
        let text = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        var rows: [PanelItem] = []
        if let sum = Sum(text) {
            rows.append(.answer(typed: text, shown: sum.shown, copied: sum.copied))
        } else if let result = Conversion(text) {
            rows.append(.answer(typed: text, shown: "\(result.shown) \(result.unit)", copied: result.copied))
        }
        let isAnswer = !rows.isEmpty
        rows += best(text, things, use: use)
        let address = WebSearch.address(text)
        if let address { rows.append(.open(address, typed: text)) }
        let isText = text.count > 1 && !isAnswer
        if isText { rows += texts.found(text) + opened(text, files) { use(.file(PanelFile(path: $0))) }.map(PanelItem.file) }
        if address == nil { rows.append(.search(text, web)) }
        // Last, so that Return never means these by itself.
        if canSearchClips, isText { rows.append(.searchClips(text)) }
        if canAllow, !isAnswer, FileSearch.isEnough(text) { rows.append(.allowFiles) }
        return rows
    }
}
