import Foundation

/// The app being typed in, for groups limited to some apps and for the excluded ones.
struct TypingApp: Equatable, Sendable {
    var name = ""
    var bundleID = ""
    var pid: pid_t = 0

    /// Whether `apps` (lowercase names or bundle IDs) has it.
    func isIn(_ apps: [String]) -> Bool {
        (!name.isEmpty && apps.contains(name.lowercased())) || (!bundleID.isEmpty && apps.contains(bundleID.lowercased()))
    }
}

/// How the typed abbreviation's capitals carry over to the text.
enum SnippetCase: Equatable, Sendable {
    case asIs
    /// `;Addr`: the text starts with a capital.
    case capitalize
    /// `;ADDR`: the text in capitals.
    case upper

    func apply(_ text: String) -> String {
        switch self {
        case .asIs: return text
        case .upper: return text.uppercased()
        case .capitalize:
            guard let i = text.firstIndex(where: \.isLetter) else { return text }
            return text[..<i] + text[i].uppercased() + text[text.index(after: i)...]
        }
    }
}

struct SnippetMatch: Equatable, Sendable {
    var snippet: Int
    /// Characters of the abbreviation typed (to delete).
    var chars: Int
    /// The space, Return or punctuation that ended it (`afterSeparator`); typed again after the text.
    var separator: Character?
    var letterCase: SnippetCase = .asIs
    /// What a pattern's groups caught (0 is all of it); empty for a plain abbreviation.
    var captures: [String] = []

    /// The values `SnippetRenderer.render` takes for what a pattern caught (`{match:1}`).
    var captureValues: [String: String] {
        Dictionary(uniqueKeysWithValues: captures.enumerated().map { (SnippetRenderer.matchKey($0), $1) })
    }
}

/// Finds an abbreviation at the end of what was just typed. Pure: the keyboard watcher feeds it
/// characters, and it says which snippet, if any, to expand. A port of `typemark/src/matcher.rs`.
enum SnippetMatcher {
    /// One snippet that can expand.
    struct Entry: Sendable {
        var snippet: Int
        var abbreviation: String
        /// Lowercase and exact forms, split once (this runs on every key).
        var characters: [Character]
        var hasCapitals: Bool
        var expand: ExpandWhen
        /// Lowercase app names or bundle IDs it's limited to; empty: everywhere.
        var onlyIn: [String]
        var pattern: NSRegularExpression?

        init(snippet: Int, abbreviation: String, expand: ExpandWhen, onlyIn: [String] = [], pattern: NSRegularExpression? = nil) {
            self.snippet = snippet
            self.abbreviation = abbreviation
            characters = Array(abbreviation)
            hasCapitals = abbreviation.contains(where: \.isUppercase)
            self.expand = expand
            self.onlyIn = onlyIn
            self.pattern = pattern
        }
    }

    /// Longest time one pattern may take on one key. A badly written one (`(a+)+b`) could
    /// otherwise hold up the keyboard.
    private static let patternTime: TimeInterval = 0.02

    /// The snippets that can expand: in groups that are on, with an abbreviation that works.
    /// When two have the same one, the first wins.
    static func entries(_ library: SnippetLibrary, expand: ExpandWhen) -> [Entry] {
        var seen: Set<String> = []
        return library.all.compactMap { group, s in
            guard group.enabled, !s.abbreviation.isEmpty else { return nil }
            var pattern: NSRegularExpression?
            if s.pattern {
                pattern = compile(s.abbreviation)
                if pattern == nil { return nil }
            } else if s.abbreviation.contains(where: \.isWhitespace) || !seen.insert(s.abbreviation.lowercased()).inserted {
                return nil
            }
            return Entry(snippet: s.id, abbreviation: s.abbreviation, expand: s.expand ?? expand,
                         onlyIn: group.onlyIn.map { $0.lowercased() }, pattern: pattern)
        }
    }

    /// `source` anchored at the end; nil if it isn't valid or would match nothing typed.
    static func compile(_ source: String) -> NSRegularExpression? {
        guard (try? NSRegularExpression(pattern: source)) != nil, // valid on its own, not only once wrapped
              let regex = try? NSRegularExpression(pattern: "(?:\(source))\\z"),
              regex.firstMatch(in: "", range: NSRange(location: 0, length: 0)) == nil else { return nil }
        return regex
    }

    /// What ends a word: white space and punctuation.
    static func isSeparator(_ ch: Character) -> Bool {
        if ch.isWhitespace { return true }
        guard let ascii = ch.asciiValue else { return false }
        return (33...47).contains(ascii) || (58...64).contains(ascii) || (91...96).contains(ascii) || (123...126).contains(ascii)
    }

    /// The snippet whose abbreviation `typed` (ending with the key just typed) completes, in
    /// `app`; nil for `app` means whatever app its group is limited to (the Try It box). The
    /// longest abbreviation wins.
    static func find(_ entries: [Entry], typed: [Character], app: TypingApp?) -> SnippetMatch? {
        guard let last = typed.last else { return nil }
        let separated = isSeparator(last)
        var best: SnippetMatch?
        for e in entries {
            if !e.onlyIn.isEmpty, let app, !app.isIn(e.onlyIn) { continue }
            let after = e.expand == .afterSeparator
            if after && !separated { continue }
            let text = after ? typed.dropLast() : typed[...]
            let found: SnippetMatch?
            if let pattern = e.pattern {
                found = match(pattern, at: text, snippet: e.snippet)
            } else {
                found = endsWith(text, e).map { SnippetMatch(snippet: e.snippet, chars: e.characters.count, letterCase: $0) }
            }
            guard var found, found.chars > (best?.chars ?? 0) else { continue }
            if after {
                // A whole word: nothing but a separator (or nothing known) before it.
                if let before = text.dropLast(found.chars).last, !isSeparator(before) { continue }
                found.separator = last
            }
            best = found
        }
        return best
    }

    private static func match(_ pattern: NSRegularExpression, at text: ArraySlice<Character>, snippet: Int) -> SnippetMatch? {
        let string = String(text)
        let ns = string as NSString
        let deadline = Date().addingTimeInterval(patternTime)
        var result: NSTextCheckingResult?
        pattern.enumerateMatches(in: string, options: [.reportProgress], range: NSRange(location: 0, length: ns.length)) { found, _, stop in
            if let found { result = found; stop.pointee = true } else if Date() > deadline { stop.pointee = true }
        }
        guard let result, result.range.length > 0 else { return nil }
        let captures = (0..<result.numberOfRanges).map { i in
            result.range(at: i).location == NSNotFound ? "" : ns.substring(with: result.range(at: i))
        }
        return SnippetMatch(snippet: snippet, chars: captures[0].count, captures: captures)
    }

    /// Whether `text` ends with the abbreviation, and how its capitals were typed. An
    /// abbreviation with capitals must be typed exactly; a lowercase one matches any case.
    private static func endsWith(_ text: ArraySlice<Character>, _ e: Entry) -> SnippetCase? {
        guard text.count >= e.characters.count else { return nil }
        let typed = text.suffix(e.characters.count)
        if e.hasCapitals { return typed.elementsEqual(e.characters) ? .asIs : nil }
        guard zip(typed, e.characters).allSatisfy({ $0 == $1 || $0.lowercased() == String($1) }) else { return nil }
        let letters = typed.filter(\.isLetter)
        if letters.count >= 2, letters.allSatisfy(\.isUppercase) { return .upper }
        return letters.first?.isUppercase == true ? .capitalize : .asIs
    }
}

/// What the keyboard watcher knows, and what it does with each key: it keeps the last characters
/// typed, and says when they end with an abbreviation. Pure, so it can be checked without a
/// keyboard. A port of `typemark/src/engine.rs`.
struct TypingState {
    enum Key: Equatable {
        /// A key that makes text.
        case characters(String)
        case backspace
        /// Anything after which what was typed before no longer counts: an arrow, a click, a shortcut.
        case reset
    }

    struct Rules: Sendable {
        var entries: [SnippetMatcher.Entry] = []
        /// Lowercase names or bundle IDs of apps where nothing expands.
        var excluded: [String] = []
        var app = TypingApp()
        /// Nothing expands for now: one of Typemark's own windows has the keys, or an input
        /// method (Pinyin, Kotoeri) does, whose keys aren't the text they make.
        var suspended = false
    }

    /// Enough for any abbreviation and the character before it.
    static let maxCharacters = 64
    private(set) var typed: [Character] = []
    private var pid: pid_t = 0

    /// Handles one key; a match means hold the key back and expand.
    mutating func key(_ key: Key, rules: Rules) -> SnippetMatch? {
        if pid != rules.app.pid { typed = []; pid = rules.app.pid }
        guard !rules.suspended, !rules.app.isIn(rules.excluded) else { typed = []; return nil }
        switch key {
        case .reset:
            typed = []
            return nil
        case .backspace:
            _ = typed.popLast()
            return nil
        case .characters(let text):
            typed.append(contentsOf: text)
            if typed.count > Self.maxCharacters { typed.removeFirst(typed.count - Self.maxCharacters) }
            guard let found = SnippetMatcher.find(rules.entries, typed: typed, app: rules.app) else { return nil }
            typed = []
            return found
        }
    }
}
