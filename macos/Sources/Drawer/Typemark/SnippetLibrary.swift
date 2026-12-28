import Foundation

/// When an abbreviation turns into its text.
enum ExpandWhen: String, Codable, CaseIterable, Identifiable, Sendable {
    /// After a space, Return, Tab or punctuation: an abbreviation that's also a word, or the
    /// start of one, is safe.
    case afterSeparator
    /// As soon as its last character is typed.
    case immediately

    var id: String { rawValue }

    var title: String {
        switch self {
        case .afterSeparator: "After a space, Return or punctuation"
        case .immediately: "Right away, as the abbreviation is typed"
        }
    }
}

struct Snippet: Codable, Equatable, Identifiable, Sendable {
    var id: Int
    /// What's typed (`;addr`). Lowercase letters match any case, and the text follows it:
    /// `;Addr` capitalizes, `;ADDR` types it in capitals. Empty: the snippet is only kept, to copy in the Snippets
    /// window or find with the search.
    var abbreviation = ""
    /// What it becomes, with variables (`{date}`, `{cursor}`… see `SnippetRenderer`).
    var text = ""
    /// When it expands; nil follows Settings.
    var expand: ExpandWhen?
    /// The abbreviation is a regular expression for what was just typed; `{match:1}` types what
    /// its first group caught.
    var pattern = false
    /// The text is Markdown, pasted as formatted text where the app takes it.
    var formatted = false

    init(id: Int) { self.id = id }

    enum CodingKeys: String, CodingKey { case id, abbreviation, text, expand, pattern, formatted }

    // Missing values get defaults, and defaults aren't written: the file is the same as the
    // Windows app's `snippets.json`.
    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decodeIfPresent(Int.self, forKey: .id) ?? 0
        abbreviation = try c.decodeIfPresent(String.self, forKey: .abbreviation) ?? ""
        text = try c.decodeIfPresent(String.self, forKey: .text) ?? ""
        expand = try c.decodeIfPresent(ExpandWhen.self, forKey: .expand)
        pattern = try c.decodeIfPresent(Bool.self, forKey: .pattern) ?? false
        formatted = try c.decodeIfPresent(Bool.self, forKey: .formatted) ?? false
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(id, forKey: .id)
        try c.encode(abbreviation, forKey: .abbreviation)
        try c.encode(text, forKey: .text)
        try c.encodeIfPresent(expand, forKey: .expand)
        if pattern { try c.encode(true, forKey: .pattern) }
        if formatted { try c.encode(true, forKey: .formatted) }
    }
}

struct SnippetGroup: Codable, Equatable, Identifiable, Sendable {
    var id: Int
    var name = ""
    /// Off: none of its snippets expand.
    var enabled = true
    /// Its snippets expand only in these apps (names or bundle IDs); empty: everywhere.
    var onlyIn: [String] = []
    var snippets: [Snippet] = []

    init(id: Int, name: String) { self.id = id; self.name = name }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decodeIfPresent(Int.self, forKey: .id) ?? 0
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? ""
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        onlyIn = try c.decodeIfPresent([String].self, forKey: .onlyIn) ?? []
        snippets = try c.decodeIfPresent([Snippet].self, forKey: .snippets) ?? []
    }
}

/// The snippets, kept as plain JSON so they're easy to back up, read and sync. The format is the
/// Windows app's, so a file can be moved between them. A port of `typemark/src/library.rs`.
struct SnippetLibrary: Codable, Equatable, Sendable {
    var groups: [SnippetGroup] = []

    /// Why a snippet won't expand, to show next to it.
    enum Problem: Equatable {
        case hasSpaces, duplicate, badPattern, patternMatchesNothing

        var message: String {
            switch self {
            case .hasSpaces: "An abbreviation can't have spaces"
            case .duplicate: "Another snippet has this abbreviation; only one of them expands"
            case .badPattern: "This isn't a pattern Typemark can read (a regular expression)"
            case .patternMatchesNothing: "This pattern would match even when nothing is typed"
            }
        }
    }

    /// A first library: a few examples of what macOS's own text replacement can't do.
    static func starter() -> SnippetLibrary {
        var library = SnippetLibrary()
        let group = library.addGroup("Examples")
        for (abbreviation, text) in [
            (";date", "{date}"),
            (";time", "{time}"),
            (";shrug", "¯\\_(ツ)_/¯"),
            (";thanks", "Thank you for your message. {cursor}\n\nBest regards,"),
            (";reply", "Hi {ask:Name},\n\nThanks for your order {ask:Order no}. It's {ask:Status=on its way|ready to collect|delayed}.\n\nBest regards,"),
        ] {
            let id = library.addSnippet(to: group)
            library.updateSnippet(id) { $0.abbreviation = abbreviation; $0.text = text }
        }
        return library
    }

    private var nextID: Int {
        (groups.map(\.id) + groups.flatMap { $0.snippets.map(\.id) }).max().map { $0 + 1 } ?? 1
    }

    /// Every snippet, with its group.
    var all: [(group: SnippetGroup, snippet: Snippet)] {
        groups.flatMap { g in g.snippets.map { (g, $0) } }
    }

    /// Those a search offers: a pattern has nothing to work on there, so it's left out.
    var choosable: [(group: SnippetGroup, snippet: Snippet)] {
        all.filter { $0.group.enabled && !$0.snippet.pattern && !$0.snippet.text.isEmpty }
    }

    /// Adds an empty group; returns its id.
    mutating func addGroup(_ name: String) -> Int {
        let id = nextID
        groups.append(SnippetGroup(id: id, name: name))
        return id
    }

    /// The group with this name, made if there's none.
    mutating func group(named name: String) -> Int {
        groups.first { $0.name == name }?.id ?? addGroup(name)
    }

    /// Adds an empty snippet to `group` (the first one if it's gone, a new one if there's none);
    /// returns its id.
    mutating func addSnippet(to group: Int?) -> Int {
        if groups.isEmpty { _ = addGroup("Snippets") }
        let id = nextID
        let index = groups.firstIndex { $0.id == group } ?? 0
        groups[index].snippets.append(Snippet(id: id))
        return id
    }

    func group(_ id: Int) -> SnippetGroup? { groups.first { $0.id == id } }

    func snippet(_ id: Int) -> Snippet? {
        for g in groups { if let s = g.snippets.first(where: { $0.id == id }) { return s } }
        return nil
    }

    func groupOf(_ snippet: Int) -> Int? {
        groups.first { $0.snippets.contains { $0.id == snippet } }?.id
    }

    mutating func updateSnippet(_ id: Int, _ change: (inout Snippet) -> Void) {
        for g in groups.indices {
            if let s = groups[g].snippets.firstIndex(where: { $0.id == id }) { change(&groups[g].snippets[s]); return }
        }
    }

    mutating func updateGroup(_ id: Int, _ change: (inout SnippetGroup) -> Void) {
        if let g = groups.firstIndex(where: { $0.id == id }) { change(&groups[g]) }
    }

    mutating func deleteSnippet(_ id: Int) {
        for g in groups.indices { groups[g].snippets.removeAll { $0.id == id } }
    }

    /// Deletes a group and its snippets.
    mutating func deleteGroup(_ id: Int) { groups.removeAll { $0.id == id } }

    /// Moves a snippet to the end of another group.
    mutating func moveSnippet(_ id: Int, to group: Int) {
        guard groupOf(id) != group, self.group(group) != nil, let snippet = snippet(id) else { return }
        deleteSnippet(id)
        updateGroup(group) { $0.snippets.append(snippet) }
    }

    /// Why `id` won't expand, if it won't. One without an abbreviation isn't meant to.
    func problem(_ id: Int) -> Problem? {
        guard let s = snippet(id) else { return nil }
        if s.abbreviation.isEmpty { return nil }
        if s.pattern {
            guard let regex = try? NSRegularExpression(pattern: s.abbreviation) else { return .badPattern }
            return regex.firstMatch(in: "", range: NSRange(location: 0, length: 0)) == nil ? nil : .patternMatchesNothing
        }
        if s.abbreviation.contains(where: \.isWhitespace) { return .hasSpaces }
        let key = s.abbreviation.lowercased()
        let taken = all.contains { $0.snippet.id != id && $0.group.enabled && !$0.snippet.pattern && $0.snippet.abbreviation.lowercased() == key }
        return taken ? .duplicate : nil
    }

    /// The snippet with this abbreviation: exactly as written, or else in any case.
    func snippet(abbreviation: String) -> Snippet? {
        let plain = all.map(\.snippet).filter { !$0.pattern && !$0.abbreviation.isEmpty }
        return plain.first { $0.abbreviation == abbreviation }
            ?? plain.first { $0.abbreviation.lowercased() == abbreviation.lowercased() }
    }

    /// A snippet's text with the snippets it puts in (`{snippet:…}`) written out.
    func fullText(_ snippet: Snippet) -> String {
        SnippetRenderer.inlineSnippets(snippet.text) { self.snippet(abbreviation: $0)?.text }
    }

    // MARK: - The file

    /// `~/Library/Application Support/Drawer/Typemark/snippets.json`
    static var defaultURL: URL {
        let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSTemporaryDirectory())
        return support.appendingPathComponent("Drawer/Typemark/snippets.json")
    }

    /// Missing file: the examples. A file that can't be understood is set aside as
    /// `snippets-unreadable-….json`, so nothing typed is lost, then an empty library. A file
    /// that's there but can't be read (permissions, a disk error) throws: starting over would
    /// overwrite it.
    static func load(_ url: URL) throws -> SnippetLibrary {
        guard FileManager.default.fileExists(atPath: url.path) else { return starter() }
        let data = try Data(contentsOf: url)
        if let library = try? JSONDecoder().decode(SnippetLibrary.self, from: data) { return library }
        let aside = url.deletingLastPathComponent().appendingPathComponent("snippets-unreadable-\(Int(Date().timeIntervalSince1970)).json")
        try FileManager.default.moveItem(at: url, to: aside)
        return SnippetLibrary()
    }

    func save(_ url: URL) throws {
        try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
        try encoder.encode(self).write(to: url, options: .atomic)
    }
}
