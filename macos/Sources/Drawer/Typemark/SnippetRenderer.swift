import Foundation

/// Turning a snippet's text into what's typed: its variables filled in. A port of
/// `typemark/src/render.rs`, with the same variables, so snippets work on both.
///
/// - `{date}`, `{time}`: now, in macOS's short formats (System Settings › General › Language &
///   Region). `{date:dd MMM yyyy}`, `{time:HH:mm}` give a format of their own: `d dd ddd dddd`,
///   `M MM MMM MMMM`, `yy yyyy`, `h hh H HH`, `mm`, `ss`, `tt` (AM/PM); text in single quotes
///   is kept as it is.
/// - `{clipboard}`: the text on the clipboard.
/// - `{cursor}`: where the text cursor is left afterwards.
/// - `{ask:Name}`: a blank a form asks for. `{ask:Name=Sir}` starts with a value;
///   `{ask:Status=Open|Closed}` is a choice. A name used again is the same blank, in any case.
/// - `{snippet:;sig}`: another snippet's text, put in before anything else, at most 5 deep.
/// - `{if:Name}…{else}…{end}`: the first part when the blank isn't empty. `{if:Name=Sir}` and
///   `{if:Name!=Sir}` compare it (any case). Blocks can be inside each other.
/// - `{match:1}`: what the first group of a pattern abbreviation caught (`{match:0}`: all of it).
/// - `{{` and `}}` type a brace; anything else in braces is typed as it is.
enum SnippetRenderer {
    /// A blank to fill in (`{ask:…}`).
    struct Field: Equatable, Identifiable {
        var name: String
        /// The value it starts with: what follows `=`, or the first choice.
        var initial: String
        /// The values to choose from; empty for a text box.
        var choices: [String]

        /// The key for its value in `render`'s `values`.
        var id: String { name.lowercased() }

        init?(_ arg: String) {
            let parts = arg.split(separator: "=", maxSplits: 1, omittingEmptySubsequences: false)
            name = parts[0].trimmingCharacters(in: .whitespaces)
            guard !name.isEmpty else { return nil }
            let rest = parts.count > 1 ? String(parts[1]) : ""
            choices = rest.contains("|")
                ? rest.split(separator: "|").map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty } : []
            initial = choices.first ?? rest
        }
    }

    struct Rendered: Equatable {
        var text: String
        /// Characters after `{cursor}`: how far to move back once it's typed.
        var cursorBack: Int
    }

    private enum Token {
        /// Text as it's typed, and as it's written in the snippet (`{{`).
        case text(String, raw: String)
        /// `{name:arg}`, the name lowercase.
        case variable(name: String, arg: String?, raw: String)
    }

    private static func tokens(_ template: String) -> [Token] {
        var out: [Token] = []
        var rest = Substring(template)
        while let i = rest.firstIndex(where: { $0 == "{" || $0 == "}" }) {
            if i > rest.startIndex { out.append(.text(String(rest[..<i]), raw: String(rest[..<i]))) }
            let tail = rest[i...]
            if tail.hasPrefix("{{") || tail.hasPrefix("}}") {
                out.append(.text(String(tail.prefix(1)), raw: String(tail.prefix(2))))
                rest = tail.dropFirst(2)
            } else if tail.first == "}" {
                out.append(.text("}", raw: "}"))
                rest = tail.dropFirst()
            } else if let end = tail.firstIndex(of: "}") {
                let parts = tail[tail.index(after: i)..<end].split(separator: ":", maxSplits: 1, omittingEmptySubsequences: false)
                out.append(.variable(name: parts[0].trimmingCharacters(in: .whitespaces).lowercased(),
                                     arg: parts.count > 1 ? String(parts[1]) : nil, raw: String(tail[...end])))
                rest = tail[tail.index(after: end)...]
            } else {
                out.append(.text(String(tail), raw: String(tail)))
                return out
            }
        }
        if !rest.isEmpty { out.append(.text(String(rest), raw: String(rest))) }
        return out
    }

    /// Text that types exactly as it is: its braces doubled.
    static func escaped(_ text: String) -> String {
        text.replacingOccurrences(of: "{", with: "{{").replacingOccurrences(of: "}", with: "}}")
    }

    /// `template` with each `{snippet:abbreviation}` replaced by that snippet's text, as
    /// written, so the result is a snippet text too.
    static func inlineSnippets(_ template: String, depth: Int = 0, lookup: (String) -> String?) -> String {
        tokens(template).map { token in
            switch token {
            case .variable("snippet", let arg?, let raw):
                guard depth < 5, let text = lookup(arg.trimmingCharacters(in: .whitespaces)) else { return raw }
                return inlineSnippets(text, depth: depth + 1, lookup: lookup)
            case .text(_, let raw), .variable(_, _, let raw):
                return raw
            }
        }.joined()
    }

    /// The blanks in `template`, in the order they first appear, each name once.
    static func fields(_ template: String) -> [Field] {
        var found: [Field] = []
        for case .variable("ask", let arg?, _) in tokens(template) {
            if let field = Field(arg), !found.contains(where: { $0.id == field.id }) { found.append(field) }
        }
        return found
    }

    /// The key in `render`'s `values` for what group `n` of a pattern caught.
    static func matchKey(_ n: Int) -> String { "match:\(n)" }

    /// `template` with its variables filled in. `clipboard` is asked only when it's used. Blanks
    /// take their value from `values` (keyed by `Field.id`), or the one they start with.
    static func render(_ template: String, now: Date = Date(), clipboard: () -> String?, values: [String: String] = [:]) -> Rendered {
        let initial = Dictionary(uniqueKeysWithValues: fields(template).map { ($0.id, $0.initial) })
        func value(_ name: some StringProtocol) -> String {
            let key = name.trimmingCharacters(in: .whitespaces).lowercased()
            return values[key] ?? initial[key] ?? ""
        }
        func same(_ a: String, _ b: String) -> Bool {
            a.trimmingCharacters(in: .whitespaces).lowercased() == b.trimmingCharacters(in: .whitespaces).lowercased()
        }
        /// `Name`, `Name=value` or `Name!=value`.
        func holds(_ cond: String) -> Bool {
            if let r = cond.range(of: "!=") { return !same(value(cond[..<r.lowerBound]), String(cond[r.upperBound...])) }
            if let r = cond.range(of: "=") { return same(value(cond[..<r.lowerBound]), String(cond[r.upperBound...])) }
            return !value(cond).trimmingCharacters(in: .whitespaces).isEmpty
        }
        var before = "" // up to {cursor}, or everything
        var after: String?
        func add(_ text: String) { if after != nil { after! += text } else { before += text } }
        // Each {if} open: whether what's around it is used, whether it holds, whether {else} came.
        var blocks: [(outer: Bool, yes: Bool, seenElse: Bool)] = []
        var on = true
        for token in tokens(template) {
            guard case .variable(let name, let arg, let raw) = token else {
                if on, case .text(let text, _) = token { add(text) }
                continue
            }
            switch (name, arg) {
            case ("if", let cond?):
                let yes = holds(cond)
                blocks.append((on, yes, false))
                on = on && yes
                continue
            case ("else", nil) where !blocks.isEmpty:
                let block = blocks[blocks.count - 1]
                if !block.seenElse {
                    blocks[blocks.count - 1].seenElse = true
                    on = block.outer && !block.yes
                }
                continue
            case ("end", nil) where !blocks.isEmpty:
                on = blocks.removeLast().outer
                continue
            default: break
            }
            guard on else { continue }
            switch (name, arg) {
            case ("date", nil): add(DateFormatter.localizedString(from: now, dateStyle: .short, timeStyle: .none))
            case ("time", nil): add(DateFormatter.localizedString(from: now, dateStyle: .none, timeStyle: .short))
            case ("date", let format?), ("time", let format?): add(formatTime(format, now))
            case ("clipboard", nil): add(clipboard() ?? "")
            case ("cursor", nil): if after == nil { after = "" }
            case ("ask", let arg?):
                if let field = Field(arg) { add(value(field.name)) } else { add(raw) }
            case ("match", let n?):
                if let n = Int(n.trimmingCharacters(in: .whitespaces)), n >= 0 { add(values[matchKey(n)] ?? "") } else { add(raw) }
            default: add(raw)
            }
        }
        return Rendered(text: before + (after ?? ""), cursorBack: (after ?? "").count)
    }

    private static let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
    private static let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]

    /// `date` in a format with the Windows app's letters (`d/M/yyyy`, `h:mm tt`).
    static func formatTime(_ format: String, _ date: Date, timeZone: TimeZone = .current) -> String {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = timeZone
        let t = calendar.dateComponents([.year, .month, .day, .weekday, .hour, .minute, .second], from: date)
        let (year, month, day, hour) = (t.year ?? 0, t.month ?? 1, t.day ?? 1, t.hour ?? 0)
        let dayName = days[((t.weekday ?? 1) - 1) % 7], monthName = months[(month - 1) % 12]
        func number(_ n: Int, _ wide: Bool) -> String { wide ? String(format: "%02d", n) : "\(n)" }
        let chars = Array(format)
        var out = "", i = 0
        while i < chars.count {
            let c = chars[i]
            if c == "'" {
                let end = chars[(i + 1)...].firstIndex(of: "'") ?? chars.count
                out += String(chars[(i + 1)..<end])
                i = end + 1
                continue
            }
            let run = chars[i...].prefix { $0 == c }.count
            switch c {
            case "d": out += run <= 2 ? number(day, run == 2) : run == 3 ? String(dayName.prefix(3)) : dayName
            case "M": out += run <= 2 ? number(month, run == 2) : run == 3 ? String(monthName.prefix(3)) : monthName
            case "y": out += run <= 2 ? number(year % 100, run == 2) : String(format: "%04d", year)
            case "h": out += number(hour % 12 == 0 ? 12 : hour % 12, run >= 2)
            case "H": out += number(hour, run >= 2)
            case "m": out += number(t.minute ?? 0, run >= 2)
            case "s": out += number(t.second ?? 0, run >= 2)
            case "t": out += String((hour < 12 ? "AM" : "PM").prefix(run == 1 ? 1 : 2))
            default: out += String(repeating: c, count: run)
            }
            i += run
        }
        return out
    }
}
