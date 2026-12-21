import AppKit

/// Formatted snippets: Markdown turned into HTML (browsers and web-based apps take it), RTF
/// (Mail, Notes, Pages, Word) and plain text (everything else).
///
/// What's understood: `# `/`## `/`### ` headings, `- ` or `* ` lists, `1. ` numbered lists,
/// `**bold**`, `*italic*` or `_italic_`, `` `code` ``, `~~struck~~` and `[text](https://…)`
/// links. Lines and blank lines are kept as they are written.
struct FormattedSnippet {
    struct Style: OptionSet {
        let rawValue: Int
        static let bold = Style(rawValue: 1), italic = Style(rawValue: 2), struck = Style(rawValue: 4), code = Style(rawValue: 8)
    }

    /// Text in one style, with the address it links to.
    struct Run: Equatable {
        var text: String
        var style: Style = []
        var link: String?
    }

    enum Kind: Equatable { case text, heading(Int), bullet, numbered(Int) }

    struct Line: Equatable {
        var kind: Kind
        var runs: [Run]
    }

    /// Stands for where `{cursor}` was while the text is read.
    static let cursorMark: Character = "\u{E000}"

    private(set) var lines: [Line] = []
    /// Characters after the cursor's place, as a rich text editor counts them (no list markers,
    /// no link addresses).
    private(set) var cursorBack = 0

    init(_ rendered: SnippetRenderer.Rendered, letterCase: SnippetCase = .asIs) {
        var text = rendered.text
        if rendered.cursorBack > 0 { text.insert(Self.cursorMark, at: text.index(text.endIndex, offsetBy: -rendered.cursorBack)) }
        var number = 0
        for line in text.split(omittingEmptySubsequences: false, whereSeparator: \.isNewline) {
            let (kind, rest) = Self.classify(line)
            if case .numbered = kind { number += 1 } else { number = 0 }
            lines.append(Line(kind: number > 0 ? .numbered(number) : kind, runs: Self.runs(String(rest))))
        }
        takeCursorMark()
        apply(letterCase)
    }

    /// Finds the cursor's mark, counts what's after it, and takes it out.
    private mutating func takeCursorMark() {
        var seen = false
        for l in lines.indices {
            if l > 0, seen { cursorBack += 1 }
            for r in lines[l].runs.indices {
                let text = lines[l].runs[r].text
                if !seen, let at = text.firstIndex(of: Self.cursorMark) {
                    seen = true
                    cursorBack += text.distance(from: at, to: text.endIndex) - 1
                    lines[l].runs[r].text.remove(at: at)
                } else if seen {
                    cursorBack += text.count
                }
            }
        }
    }

    /// The typed abbreviation's capitals, on the text only (never on an address).
    private mutating func apply(_ letterCase: SnippetCase) {
        guard letterCase != .asIs else { return }
        for l in lines.indices {
            for r in lines[l].runs.indices {
                let text = lines[l].runs[r].text
                lines[l].runs[r].text = letterCase.apply(text)
                if letterCase == .capitalize, text.contains(where: \.isLetter) { return }
            }
        }
    }

    private static func classify(_ line: Substring) -> (Kind, Substring) {
        let t = line.drop { $0 == " " || $0 == "\t" }
        let hashes = t.prefix { $0 == "#" }.count
        if (1...3).contains(hashes), t.dropFirst(hashes).first == " " { return (.heading(hashes), t.dropFirst(hashes + 1)) }
        if t.hasPrefix("- ") || t.hasPrefix("* ") { return (.bullet, t.dropFirst(2)) }
        let digits = t.prefix { $0.isASCII && $0.isNumber }.count
        if digits > 0, t.dropFirst(digits).hasPrefix(". ") { return (.numbered(1), t.dropFirst(digits + 2)) }
        return (.text, line)
    }

    /// The inline Markdown of one line. A marker with no partner stays as the character it is.
    static func runs(_ text: String, style: Style = [], link: String? = nil) -> [Run] {
        let chars = Array(text)
        var out: [Run] = []
        var plain = ""
        func flush() {
            if !plain.isEmpty { out.append(Run(text: plain, style: style, link: link)) }
            plain = ""
        }
        /// Where `marker` comes again, after at least one character.
        func closing(_ marker: [Character], from: Int) -> Int? {
            var j = from + 1
            while j + marker.count <= chars.count {
                if chars[j - 1] != "\\", Array(chars[j..<(j + marker.count)]) == marker {
                    // `*` closing: not the first half of a `**`.
                    if marker == ["*"], j + 1 < chars.count, chars[j + 1] == "*" { j += 2; continue }
                    if marker != ["_"] || j + 1 == chars.count || !(chars[j + 1].isLetter || chars[j + 1].isNumber) { return j }
                }
                j += 1
            }
            return nil
        }
        var i = 0
        while i < chars.count {
            let c = chars[i], next = i + 1 < chars.count ? chars[i + 1] : nil
            if c == "\\", let next, "*_`~[]()\\#".contains(next) {
                plain.append(next)
                i += 2
                continue
            }
            if c == "`", let end = chars[(i + 1)...].firstIndex(of: "`"), end > i + 1 {
                flush()
                out.append(Run(text: String(chars[(i + 1)..<end]), style: style.union(.code), link: link))
                i = end + 1
                continue
            }
            if c == "[", link == nil, let close = chars[i...].firstIndex(of: "]"), close + 1 < chars.count, chars[close + 1] == "(",
               let end = chars[close...].firstIndex(of: ")") {
                let address = String(chars[(close + 2)..<end])
                if !address.isEmpty, !address.contains(where: \.isWhitespace) {
                    flush()
                    out += runs(String(chars[(i + 1)..<close]), style: style, link: address)
                    i = end + 1
                    continue
                }
            }
            let inWord = i > 0 && (chars[i - 1].isLetter || chars[i - 1].isNumber)
            let marker: ([Character], Style)? = switch (c, next) {
            case ("*", "*"): (["*", "*"], .bold)
            case ("~", "~"): (["~", "~"], .struck)
            case ("*", _): (["*"], .italic)
            case ("_", _) where !inWord: (["_"], .italic)
            default: nil
            }
            if let (mark, added) = marker, i + mark.count < chars.count, !chars[i + mark.count].isWhitespace,
               let end = closing(mark, from: i + mark.count) {
                flush()
                out += runs(String(chars[(i + mark.count)..<end]), style: style.union(added), link: link)
                i = end + mark.count
                continue
            }
            plain.append(c)
            i += 1
        }
        flush()
        return out
    }

    // MARK: - What goes on the clipboard

    /// Markers gone, links as "text (address)", bullets as "•".
    var plain: String {
        lines.map { line in
            let marker = switch line.kind {
            case .bullet: "• "
            case .numbered(let n): "\(n). "
            default: ""
            }
            var text = marker
            for (i, run) in line.runs.enumerated() {
                text += run.text
                if let link = run.link, line.runs.indices.contains(i + 1) ? line.runs[i + 1].link != link : true, link != run.text { text += " (\(link))" }
            }
            return text
        }.joined(separator: "\n")
    }

    private static func escape(_ text: String) -> String {
        text.replacingOccurrences(of: "&", with: "&amp;").replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;").replacingOccurrences(of: "\"", with: "&quot;")
    }

    /// A line is a `<div>`, as web editors write them, so a blank line stays one line.
    var html: String {
        var out = "<meta charset=\"utf-8\">", list: String?
        for line in lines {
            let wanted: String? = switch line.kind {
            case .bullet: "ul"
            case .numbered: "ol"
            default: nil
            }
            if list != wanted {
                if let list { out += "</\(list)>" }
                if let wanted { out += "<\(wanted)>" }
                list = wanted
            }
            let inside = line.runs.map { run in
                var text = Self.escape(run.text)
                if run.style.contains(.code) { text = "<code>\(text)</code>" }
                if run.style.contains(.struck) { text = "<s>\(text)</s>" }
                if run.style.contains(.italic) { text = "<i>\(text)</i>" }
                if run.style.contains(.bold) { text = "<b>\(text)</b>" }
                return run.link.map { "<a href=\"\(Self.escape($0))\">\(text)</a>" } ?? text
            }.joined()
            switch line.kind {
            case .heading(let n): out += "<h\(n)>\(inside)</h\(n)>"
            case .bullet, .numbered: out += "<li>\(inside)</li>"
            case .text: out += "<div>\(inside.isEmpty ? "<br>" : inside)</div>"
            }
        }
        return list.map { out + "</\($0)>" } ?? out
    }

    var rtf: Data? {
        let out = NSMutableAttributedString()
        for (i, line) in lines.enumerated() {
            var size: CGFloat = 13, base: Style = []
            var marker = i > 0 ? "\n" : ""
            switch line.kind {
            case .heading(let n): size = [20, 17, 15][n - 1]; base = .bold
            case .bullet: marker += "• "
            case .numbered(let n): marker += "\(n). "
            case .text: break
            }
            out.append(NSAttributedString(string: marker, attributes: [.font: Self.font(13, [])]))
            for run in line.runs {
                let style = run.style.union(base)
                var attributes: [NSAttributedString.Key: Any] = [.font: Self.font(size, style)]
                if style.contains(.struck) { attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
                if let link = run.link, let url = URL(string: link) { attributes[.link] = url }
                out.append(NSAttributedString(string: run.text, attributes: attributes))
            }
        }
        return out.rtf(from: NSRange(location: 0, length: out.length))
    }

    private static func font(_ size: CGFloat, _ style: Style) -> NSFont {
        var traits: NSFontDescriptor.SymbolicTraits = []
        if style.contains(.bold) { traits.insert(.bold) }
        if style.contains(.italic) { traits.insert(.italic) }
        // Named fonts: RTF can't hold the system font.
        let base = NSFont(name: style.contains(.code) ? "Menlo" : "Helvetica", size: size) ?? .systemFont(ofSize: size)
        return NSFont(descriptor: base.fontDescriptor.withSymbolicTraits(traits), size: size) ?? base
    }
}
