import Foundation

/// Bringing snippets in, and sending them out as CSV:
/// - macOS's own text replacements (System Settings › Keyboard), read from its settings, or the
///   `.plist` you get by dragging them out of that window
/// - `snippets.json` from Drawer on Windows (or another Mac)
/// - CSV: abbreviation, text and (optionally) group. The Windows app reads and writes the same.
enum SnippetImport {
    struct Found: Equatable {
        /// Snippets by group; an empty name goes to a group named after the source.
        var groups: [SnippetGroup] = []

        mutating func add(_ abbreviation: String, _ text: String, group: String = "") {
            let index = groups.firstIndex { $0.name == group } ?? {
                groups.append(SnippetGroup(id: 0, name: group))
                return groups.count - 1
            }()
            var s = Snippet(id: 0)
            s.abbreviation = abbreviation
            s.text = text
            groups[index].snippets.append(s)
        }
    }

    struct Failure: LocalizedError {
        var errorDescription: String?
        init(_ message: String) { errorDescription = message }
    }

    /// macOS's text replacements that are on, as its settings hold them.
    static func macOSReplacements() -> Found {
        macOS(UserDefaults.standard.persistentDomain(forName: UserDefaults.globalDomain)?["NSUserDictionaryReplacementItems"])
    }

    static func macOS(_ items: Any?) -> Found {
        var found = Found()
        for item in items as? [[String: Any]] ?? [] {
            let on = (item["on"] as? NSNumber)?.boolValue ?? true
            guard on, let replace = item["replace"] as? String, let with = item["with"] as? String else { continue }
            found.add(replace, SnippetRenderer.escaped(with))
        }
        return found
    }

    /// What makes a snippet the same as another: its abbreviation in any case, or its exact text
    /// when it has none. nil when it has neither.
    static func identity(_ s: Snippet) -> [String]? {
        let abbreviation = s.abbreviation.trimmingCharacters(in: .whitespacesAndNewlines)
        if !abbreviation.isEmpty { return [abbreviation.lowercased()] }
        return s.text.allSatisfy(\.isWhitespace) ? nil : ["", s.text]
    }

    /// Another Drawer's snippets.
    static func found(in library: SnippetLibrary) -> Found {
        var found = Found(groups: library.groups)
        // Windows names apps by file (`Slack.exe`); here they go by name.
        for g in found.groups.indices {
            found.groups[g].onlyIn = found.groups[g].onlyIn.map { $0.lowercased().hasSuffix(".exe") ? String($0.dropLast(4)) : $0 }
        }
        return found
    }

    static func read(_ url: URL) throws -> (Found, source: String) {
        let data = try Data(contentsOf: url)
        switch url.pathExtension.lowercased() {
        case "json":
            guard let library = try? JSONDecoder().decode(SnippetLibrary.self, from: data) else {
                throw Failure("This isn't a Typemark snippets file")
            }
            return (found(in: library), "Typemark")
        case "plist":
            guard let items = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [[String: Any]] else {
                throw Failure("This isn't a file of macOS text replacements")
            }
            var found = Found()
            for item in items {
                if let shortcut = item["shortcut"] as? String, let phrase = item["phrase"] as? String {
                    found.add(shortcut, SnippetRenderer.escaped(phrase))
                }
            }
            return (found, "macOS")
        case "csv", "txt":
            guard let text = String(data: data, encoding: .utf8) else { throw Failure("The file isn't UTF-8 text") }
            return (try csv(text), "Imported")
        default:
            throw Failure("Choose a Typemark .json, a macOS .plist or a .csv file")
        }
    }

    // MARK: - CSV

    /// Rows of a CSV file (quotes and doubled quotes understood). Read by scalar: to Swift, a
    /// CR and LF together are one character.
    private static func rows(_ text: String) -> [[String]] {
        var rows: [[String]] = [], row: [String] = [], cell = String.UnicodeScalarView(), quoted = false
        let s = Array(text.unicodeScalars.drop { $0 == "\u{FEFF}" })
        func take() -> String { defer { cell = .init() }; return String(cell) }
        var i = 0
        while i < s.count {
            switch (s[i], quoted) {
            case ("\"", true) where i + 1 < s.count && s[i + 1] == "\"": cell.append("\""); i += 1
            case ("\"", true): quoted = false
            case ("\"", false) where cell.isEmpty: quoted = true
            case (",", false): row.append(take())
            case ("\r", false): break
            case ("\n", false): row.append(take()); rows.append(row); row = []
            default: cell.append(s[i])
            }
            i += 1
        }
        if !cell.isEmpty || !row.isEmpty { row.append(take()); rows.append(row) }
        return rows.filter { $0.contains { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty } }
    }

    static func csv(_ text: String) throws -> Found {
        var rows = rows(text)
        if let first = rows.first?.first?.trimmingCharacters(in: .whitespaces).lowercased(),
           ["abbreviation", "keyword", "trigger", "shortcut", "abbr"].contains(first) { rows.removeFirst() }
        guard rows.allSatisfy({ $0.count >= 2 }) else {
            throw Failure("Each row needs an abbreviation and its text, separated by a comma")
        }
        var found = Found()
        for row in rows { found.add(row[0], row[1], group: row.count > 2 ? row[2].trimmingCharacters(in: .whitespaces) : "") }
        return found
    }

    static func toCSV(_ library: SnippetLibrary) -> String {
        func cell(_ s: String) -> String {
            s.unicodeScalars.contains { ",\"\n\r".unicodeScalars.contains($0) } ? "\"" + s.replacingOccurrences(of: "\"", with: "\"\"") + "\"" : s
        }
        return "abbreviation,text,group\r\n" + library.all.map { g, s in
            "\(cell(s.abbreviation)),\(cell(s.text)),\(cell(g.name))\r\n"
        }.joined()
    }
}

extension SnippetLibrary {
    /// Adds what was found, each group into the group of the same name (made if needed, named
    /// after `source` when it has none). An abbreviation that's already used, in any case, is
    /// left out; so is a snippet without one whose text is already here.
    mutating func add(_ found: SnippetImport.Found, source: String) -> (added: Int, skipped: Int) {
        var taken = Set(all.compactMap { SnippetImport.identity($0.snippet) })
        var added = 0, skipped = 0
        for g in found.groups {
            let name = g.name.isEmpty ? source : g.name
            var target = groups.first { $0.name == name }?.id
            for s in g.snippets {
                let abbreviation = s.abbreviation.trimmingCharacters(in: .whitespacesAndNewlines)
                guard let identity = SnippetImport.identity(s), taken.insert(identity).inserted else { skipped += 1; continue }
                if target == nil {
                    target = addGroup(name)
                    updateGroup(target!) { $0.enabled = g.enabled; $0.onlyIn = g.onlyIn }
                }
                let id = addSnippet(to: target)
                updateSnippet(id) { $0 = s; $0.id = id; $0.abbreviation = abbreviation }
                added += 1
            }
        }
        return (added, skipped)
    }
}
