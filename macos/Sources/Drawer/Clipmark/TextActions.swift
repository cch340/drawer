import Foundation

/// Text actions: what each one makes of a piece of text. Nothing here knows about windows, the
/// clipboard or other apps. The panel is in `TextActionsPanel`; getting the selection and putting
/// the result back is in `TextActionsController`. A port of the Windows app's
/// `clipmark/src/actions.rs`, with its tests in `TextActionChecks`.
///
/// Text comes in with `\n` line ends (`normalized`): to Swift, a CR and LF together are one character.
///
/// The raw values are the Windows app's names for them, and `command`'s are in people's stored
/// shortcuts: don't rename them.
enum TextAction: String, CaseIterable, Sendable {
    /// Finds the text in the clipboard history. The only one that makes no text of its own.
    case search
    case upper, lower, title, joinLines, trimSpaces, uniqueLines, tidyJson, timestamp, cleanLinks, sum

    /// Longer text than this (in characters) isn't worked on.
    static let maxCharacters = 500_000
    /// The most of a selection that's searched for, in characters.
    static let maxSearch = 200

    /// What an action made of the text.
    struct Outcome: Equatable {
        var text: String
        /// Something to say about it under the result.
        var note: String?
        /// The result says something about the text rather than replacing it, so it's only copied.
        var copyOnly = false
        /// This text is what the action is for (JSON, a timestamp…), so it's listed first.
        var fits = false
    }

    /// An action and what it makes of the text; nil when it would change nothing.
    struct Entry: Equatable, Identifiable {
        let action: TextAction
        let outcome: Outcome?
        var id: TextAction { action }
    }

    /// Seconds local time is ahead of UTC, at a moment in UTC (seconds since 1970).
    typealias Offset = @Sendable (Int) -> Int

    static let localOffset: Offset = { TimeZone.current.secondsFromGMT(for: Date(timeIntervalSince1970: TimeInterval($0))) }

    var name: String {
        switch self {
        case .search: "Search My Clips"
        case .upper: "UPPERCASE"
        case .lower: "lowercase"
        case .title: "Title Case"
        case .joinLines: "Remove Line Breaks"
        case .trimSpaces: "Trim Extra Spaces"
        case .uniqueLines: "Remove Duplicate Lines"
        case .tidyJson: "Tidy JSON"
        case .timestamp: "Convert Timestamp"
        case .cleanLinks: "Remove Link Tracking"
        case .sum: "Add Up Numbers"
        }
    }

    /// The command its own shortcut runs.
    var command: CommandID {
        switch self {
        case .search: .actionSearch
        case .upper: .actionUpper
        case .lower: .actionLower
        case .title: .actionTitle
        case .joinLines: .actionJoinLines
        case .trimSpaces: .actionTrimSpaces
        case .uniqueLines: .actionUniqueLines
        case .tidyJson: .actionTidyJson
        case .timestamp: .actionTimestamp
        case .cleanLinks: .actionCleanLinks
        case .sum: .actionSum
        }
    }

    /// Other words that find it.
    var keywords: String {
        switch self {
        case .search: "find look up clipboard history"
        case .upper: "capitals caps case"
        case .lower: "small case"
        case .title: "capitalize"
        case .joinLines: "join newline unwrap pdf"
        case .trimSpaces: "whitespace blank clean"
        case .uniqueLines: "unique dedupe repeated"
        case .tidyJson: "format pretty indent"
        case .timestamp: "unix epoch date time"
        case .cleanLinks: "url utm strip clean"
        case .sum: "total sum plus calculate"
        }
    }

    /// Why there's nothing to do.
    var nothing: String {
        switch self {
        case .search: "There's no text to search for."
        case .upper, .lower, .title: "It's like that already."
        case .joinLines: "There are no line breaks in it."
        case .trimSpaces: "There are no extra spaces or blank lines in it."
        case .uniqueLines: "No line is in it twice."
        case .tidyJson: "It isn't JSON, or it's tidy already."
        case .timestamp: "It isn't a timestamp (1766534400) or a date (2025-12-24 08:00)."
        case .cleanLinks: "There's no link with tracking in it."
        case .sum: "There aren't two or more numbers in it."
        }
    }

    /// Whether every word of `query` is in its name or keywords.
    func matches(_ query: String) -> Bool {
        let words = "\(name) \(keywords)".lowercased()
        return query.lowercased().split(whereSeparator: \.isWhitespace).allSatisfy { words.contains($0) }
    }

    /// What it makes of `text`, or nil when it would change nothing.
    func apply(_ text: String, offset: Offset = TextAction.localOffset) -> Outcome? {
        let outcome: Outcome? = switch self {
        case .search: nil
        case .upper: Outcome(text: text.uppercased())
        case .lower: Outcome(text: text.lowercased())
        case .title: Outcome(text: Self.titleCase(text))
        case .joinLines: Self.joinedLines(text).map { Outcome(text: $0) }
        case .trimSpaces: Outcome(text: Self.trimmedSpaces(text))
        case .uniqueLines: Outcome(text: Self.uniqueLines(text))
        case .tidyJson: Self.tidiedJSON(text).map { Outcome(text: $0, fits: true) }
        case .timestamp: Self.converted(timestamp: text, offset: offset)
        case .cleanLinks: Outcome(text: Self.cleanedLinks(text), fits: true)
        case .sum: Self.sum(text)
        }
        if self == .search {
            // What to search for, even when that's all of the text.
            return Self.searchTerm(text).map { Outcome(text: $0, note: "Opens the clipboard history with the clips that have this.") }
        }
        guard let outcome, !outcome.text.unicodeScalars.elementsEqual(text.unicodeScalars) else { return nil }
        return outcome
    }

    /// Every action over `text`: first those it's made for, then those that change something,
    /// then the rest.
    static func entries(_ text: String, offset: Offset = TextAction.localOffset) -> [Entry] {
        let all = allCases.map { Entry(action: $0, outcome: $0.apply(text, offset: offset)) }
        return all.filter { $0.outcome?.fits == true } + all.filter { $0.outcome?.fits == false } + all.filter { $0.outcome == nil }
    }

    /// What to look for in the history: the first line with anything on it, without the comma or
    /// full stop it ends with (a clip may have it in another place), and not more than `maxSearch`.
    static func searchTerm(_ text: String) -> String? {
        guard let line = normalized(text).split(separator: "\n").lazy.map({ $0.trimmingCharacters(in: .whitespaces) }).first(where: { !$0.isEmpty })
        else { return nil }
        var bare = Substring(line)
        while let last = bare.last, ",.;:".contains(last) { bare.removeLast() }
        let term = bare.trimmingCharacters(in: .whitespaces)
        return String((term.isEmpty ? line : term).prefix(maxSearch))
    }

    /// `text` with `\n` line ends.
    static func normalized(_ text: String) -> String {
        text.replacingOccurrences(of: "\r\n", with: "\n").replacingOccurrences(of: "\r", with: "\n")
    }

    // MARK: - Case

    /// Each word's first letter in capitals and the rest small. A word all in capitals (NASA)
    /// stays, unless the whole text is in capitals.
    private static func titleCase(_ text: String) -> String {
        let shouting = !text.contains(where: \.isLowercase)
        var out = "", word = ""
        func finish() {
            defer { word = "" }
            if !shouting, word.count(where: \.isLetter) > 1, !word.contains(where: \.isLowercase) { out += word; return }
            var first = true
            for c in word {
                if first, c.isLetter || c.isNumber {
                    first = false
                    out += c.uppercased()
                } else {
                    out += c.lowercased()
                }
            }
        }
        for c in text {
            word.append(c)
            if c.isWhitespace || "-/—–".contains(c) { finish() }
        }
        finish()
        return out
    }

    // MARK: - Lines and spaces

    private static func lines(_ text: String) -> [Substring] {
        text.split(separator: "\n", omittingEmptySubsequences: false)
    }

    /// Lines joined with a space, as text copied from a PDF needs. A blank line still separates
    /// paragraphs. Chinese and Japanese lines join without a space, and so does a word broken
    /// after a hyphen. nil when it's one line.
    private static func joinedLines(_ text: String) -> String? {
        guard text.trimmingCharacters(in: .whitespacesAndNewlines).contains("\n") else { return nil }
        var out = "", blank = false
        for line in lines(text).map({ $0.trimmingCharacters(in: .whitespaces) }) {
            guard let next = line.first else { blank = true; continue }
            if let last = out.last {
                if blank {
                    out += "\n\n"
                } else {
                    let before = out.dropLast().last ?? " "
                    let broken = last == "-" && (before.isLetter || before.isNumber) && (next.isLetter || next.isNumber)
                    if !broken, !(isUnspaced(last) && isUnspaced(next)) { out += " " }
                }
            }
            blank = false
            out += line
        }
        return out
    }

    /// Whether `c` belongs to a script written without spaces between words (Chinese, Japanese),
    /// their punctuation included.
    private static func isUnspaced(_ c: Character) -> Bool {
        switch c.unicodeScalars.first?.value ?? 0 {
        case 0x3000...0x30FF, 0x3400...0x4DBF, 0x4E00...0x9FFF, 0xF900...0xFAFF, 0xFF00...0xFFEF, 0x20000...0x3FFFF: true
        default: false
        }
    }

    /// Runs of spaces become one, lines lose the spaces at their ends, and several blank lines
    /// become one. Tabs stay: they separate a table's columns.
    private static func trimmedSpaces(_ text: String) -> String {
        var kept: [String] = []
        for line in lines(text) {
            let out = line.split { $0 == " " || $0 == "\u{a0}" || $0 == "\u{3000}" }.joined(separator: " ")
            if out.isEmpty, kept.last?.isEmpty ?? true { continue }
            kept.append(out)
        }
        while kept.last?.isEmpty == true { kept.removeLast() }
        let out = kept.joined(separator: "\n")
        return text.hasSuffix("\n") && !out.isEmpty ? out + "\n" : out
    }

    /// Each line once, where it first is. Blank lines stay.
    private static func uniqueLines(_ text: String) -> String {
        var seen = Set<Substring>()
        return lines(text).filter { line in
            var end = line
            while end.last?.isWhitespace == true { end.removeLast() }
            return end.isEmpty || seen.insert(end).inserted
        }.joined(separator: "\n")
    }

    // MARK: - JSON

    /// JSON indented by two spaces. Only the space between things changes: the order, the numbers
    /// and the strings stay exactly as written. nil when it isn't an object or a list.
    private static func tidiedJSON(_ text: String) -> String? {
        let json = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard json.hasPrefix("{") || json.hasPrefix("["),
              (try? JSONSerialization.jsonObject(with: Data(json.utf8))) != nil else { return nil }
        // By byte: everything that matters outside a string is ASCII.
        let isSpace: (UInt8) -> Bool = { $0 == 0x20 || (0x09...0x0D).contains($0) }
        var out: [UInt8] = [], depth = 0, quoted = false, escaped = false, justOpened = false, afterComma = false
        out.reserveCapacity(json.utf8.count * 2)
        func newLine() {
            out.append(UInt8(ascii: "\n"))
            out.append(contentsOf: repeatElement(UInt8(ascii: " "), count: depth * 2))
        }
        for c in json.utf8 {
            if quoted {
                out.append(c)
                if escaped { escaped = false } else if c == UInt8(ascii: "\\") { escaped = true } else if c == UInt8(ascii: "\"") { quoted = false }
                continue
            }
            if isSpace(c) { continue }
            let closes = c == UInt8(ascii: "}") || c == UInt8(ascii: "]")
            // Foundation lets a comma before the end pass; most readers of JSON don't.
            if closes, afterComma { return nil }
            afterComma = c == UInt8(ascii: ",")
            if justOpened, !closes {
                depth += 1
                newLine()
            }
            switch c {
            case UInt8(ascii: "}"), UInt8(ascii: "]"):
                if !justOpened { // an empty one stays on its line
                    depth = max(depth - 1, 0)
                    newLine()
                }
                out.append(c)
            case UInt8(ascii: ","): out.append(c); newLine()
            case UInt8(ascii: ":"): out += [c, UInt8(ascii: " ")]
            default:
                quoted = c == UInt8(ascii: "\"")
                out.append(c)
            }
            justOpened = c == UInt8(ascii: "{") || c == UInt8(ascii: "[")
        }
        let tidy = String(decoding: out, as: UTF8.self)
        return tidy == json ? nil : tidy
    }

    // MARK: - Timestamps

    private static let day = 86_400

    /// Days from 1970-01-01 to a date (Howard Hinnant's `days_from_civil`).
    static func days(from y: Int, _ m: Int, _ d: Int) -> Int {
        let y = m <= 2 ? y - 1 : y
        let era = floorDiv(y, 400), yoe = y - era * 400
        let doy = (153 * (m > 2 ? m - 3 : m + 9) + 2) / 5 + d - 1
        return era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
    }

    /// The date that many days after 1970-01-01.
    static func date(fromDays days: Int) -> (y: Int, m: Int, d: Int) {
        let z = days + 719_468
        let era = floorDiv(z, 146_097), doe = z - era * 146_097
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100)
        let mp = (5 * doy + 2) / 153
        let d = doy - (153 * mp + 2) / 5 + 1, m = mp < 10 ? mp + 3 : mp - 9
        return (yoe + era * 400 + (m <= 2 ? 1 : 0), m, d)
    }

    private static func floorDiv(_ a: Int, _ b: Int) -> Int { a >= 0 ? a / b : -((-a + b - 1) / b) }

    /// `n` with zeros in front, to `width` digits.
    private static func padded(_ n: Int, _ width: Int) -> String {
        let s = String(n)
        return String(repeating: "0", count: max(width - s.count, 0)) + s
    }

    /// "2025-12-24 08:00:00", for seconds since 1970 where they're counted.
    static func dateTime(_ seconds: Int) -> String {
        let days = floorDiv(seconds, day), s = seconds - days * day
        let (y, m, d) = date(fromDays: days)
        return "\(padded(y, 4))-\(padded(m, 2))-\(padded(d, 2)) \(padded(s / 3600, 2)):\(padded(s / 60 % 60, 2)):\(padded(s % 60, 2))"
    }

    /// A Unix timestamp as local date and time, or a date as a Unix timestamp.
    private static func converted(timestamp text: String, offset: Offset) -> Outcome? {
        var text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        text = text.trimmingCharacters(in: CharacterSet(charactersIn: "\""))
        if !text.isEmpty, text.utf8.allSatisfy(isDigit) {
            // Seconds, milliseconds or microseconds, by how long it is.
            let perSecond: Int
            switch text.utf8.count {
            case 10: perSecond = 1
            case 13: perSecond = 1_000
            case 16: perSecond = 1_000_000
            default: return nil
            }
            guard let n = Int(text) else { return nil }
            let seconds = n / perSecond
            let fraction = perSecond == 1 ? "" : "." + padded(n % perSecond, text.utf8.count - 10)
            let ahead = offset(seconds), minutes = abs(ahead) / 60
            let zone = "\(ahead < 0 ? "-" : "+")\(padded(minutes / 60, 2)):\(padded(minutes % 60, 2))"
            return Outcome(text: "\(dateTime(seconds + ahead))\(fraction) \(zone)", note: "\(dateTime(seconds))\(fraction) in UTC", fits: true)
        }
        guard let (written, milliseconds, zone) = parseDate(text) else { return nil }
        // Local: twice, because the offset is asked for at a moment in UTC.
        let seconds = zone.map { written - $0 } ?? written - offset(written - offset(written))
        let unit = milliseconds == nil ? "In seconds" : "In milliseconds"
        return Outcome(text: String(milliseconds.map { seconds * 1000 + $0 } ?? seconds),
                       note: zone == nil ? "\(unit), taking it as local time." : "\(unit).", fits: true)
    }

    private static func isDigit(_ b: UInt8) -> Bool { (0x30...0x39).contains(b) }

    /// Reads "2025-12-24", "2025-12-24 08:00", "2025-12-24T08:00:00.123Z", "2025/12/24 08:00:00
    /// +08:00": seconds as written, milliseconds if there are any, and the zone's offset if given.
    private static func parseDate(_ text: String) -> (seconds: Int, milliseconds: Int?, zone: Int?)? {
        var rest = Array(text.utf8)[...]
        func number(_ digits: Int) -> Int? {
            let part = rest.prefix(digits)
            guard part.count == digits, part.allSatisfy(isDigit) else { return nil }
            rest = rest.dropFirst(digits)
            return part.reduce(0) { $0 * 10 + Int($1 - 0x30) }
        }
        func skip(_ any: String) -> Bool {
            guard let c = rest.first, any.utf8.contains(c) else { return false }
            rest = rest.dropFirst()
            return true
        }
        guard let year = number(4), let separator = rest.first, skip("-/"),
              let month = number(2), rest.first == separator, skip("-/"), let dayOfMonth = number(2),
              // A date that isn't one (31 February) comes back as another.
              year >= 1601, (1...12).contains(month), (1...31).contains(dayOfMonth),
              date(fromDays: days(from: year, month, dayOfMonth)) == (year, month, dayOfMonth) else { return nil }
        var seconds = days(from: year, month, dayOfMonth) * day
        if rest.isEmpty { return (seconds, nil, nil) }
        guard skip("Tt "), let hour = number(2), skip(":"), let minute = number(2) else { return nil }
        var second = 0
        if skip(":") {
            guard let s = number(2) else { return nil }
            second = s
        }
        guard hour <= 23, minute <= 59, second <= 59 else { return nil }
        seconds += hour * 3600 + minute * 60 + second
        var milliseconds: Int?
        if skip(".") {
            let digits = rest.prefix(while: isDigit)
            guard !digits.isEmpty else { return nil }
            milliseconds = (0..<3).reduce(0) { $0 * 10 + ($1 < digits.count ? Int(digits[digits.startIndex + $1] - 0x30) : 0) }
            rest = rest.dropFirst(digits.count)
        }
        while rest.first == 0x20 { rest = rest.dropFirst() }
        switch String(decoding: rest, as: UTF8.self) {
        case "": return (seconds, milliseconds, nil)
        case "Z", "z", "UTC", "GMT": return (seconds, milliseconds, 0)
        default:
            let sign = rest.first == UInt8(ascii: "-") ? -1 : 1
            guard skip("+-"), let hours = number(2) else { return nil }
            _ = skip(":")
            var minutes = 0
            if !rest.isEmpty {
                guard let m = number(2) else { return nil }
                minutes = m
            }
            guard rest.isEmpty, hours <= 14, minutes <= 59 else { return nil }
            return (seconds, milliseconds, sign * (hours * 3600 + minutes * 60))
        }
    }

    // MARK: - Links

    /// Tracking that means the same on every site.
    private static let tracking: Set<String> = [
        "fbclid", "gclid", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "twclid", "ttclid", "li_fat_id", "mc_cid", "mc_eid", "mkt_tok", "igshid", "igsh",
        "_hsenc", "_hsmi", "_ga", "_gl", "vero_id", "oly_enc_id", "oly_anon_id", "wickedid", "srsltid", "ref_src", "mibextid",
    ]

    /// Names that are tracking only on some sites; elsewhere they can mean something.
    private static let siteTracking: [(sites: [String], names: [String])] = [
        (["youtube.com", "youtu.be"], ["si", "feature", "pp"]),
        (["spotify.com"], ["si"]),
        (["x.com", "twitter.com"], ["s", "t"]),
        (["tiktok.com"], ["_r", "_t", "is_from_webapp", "sender_device"]),
        (["linkedin.com"], ["trk", "trackingid", "lipi", "rcm"]),
        (["facebook.com"], ["__tn__", "__cft__[0]"]),
        (["taobao.com", "tmall.com", "aliexpress.com", "alibaba.com", "1688.com"], ["spm", "scm"]),
        (["shopee.com.my", "shopee.sg", "shopee.co.id", "shopee.co.th", "shopee.ph", "shopee.vn", "shopee.tw"], ["sp_atk", "xptdk"]),
    ]

    private static func isTracking(_ name: String, host: String) -> Bool {
        let name = name.lowercased()
        if name.hasPrefix("utm_") || tracking.contains(name) { return true }
        if host.hasPrefix("amazon.") || host.contains(".amazon.") {
            return name == "ref" || name == "ref_" || name.hasPrefix("pd_rd_") || name.hasPrefix("pf_rd_")
        }
        return siteTracking.contains { $0.names.contains(name) && $0.sites.contains { host == $0 || host.hasSuffix(".\($0)") } }
    }

    /// `text` with the tracking taken out of its links, and everything else as it was.
    private static func cleanedLinks(_ text: String) -> String {
        var out = "", rest = text[...]
        while let start = rest.range(of: "http", options: [.caseInsensitive, .literal])?.lowerBound {
            let link = rest[start...]
            guard let scheme = ["https://", "http://"].first(where: { link.prefix($0.count).lowercased() == $0 }) else {
                let after = rest.index(start, offsetBy: 4)
                out += rest[..<after]
                rest = rest[after...]
                continue
            }
            let whole = withoutPunctuation(link.prefix { !endsLink($0) })
            out += rest[..<start]
            out += cleaned(link: whole, scheme: scheme.count)
            rest = rest[whole.endIndex...]
        }
        return out + rest
    }

    private static func endsLink(_ c: Character) -> Bool {
        c.isWhitespace || c.unicodeScalars.contains { $0.properties.generalCategory == .control }
            || "<>\"'`|\\^{}，。！？；：、（）【】《》「」“”‘’".contains(c)
    }

    /// A link without the punctuation of the sentence it's in.
    private static func withoutPunctuation(_ link: Substring) -> Substring {
        var link = link
        func unmatched(_ open: Character, _ close: Character) -> Bool { link.count { $0 == close } > link.count { $0 == open } }
        while let last = link.last {
            guard ".,;:!?".contains(last) || (last == ")" && unmatched("(", ")")) || (last == "]" && unmatched("[", "]")) else { break }
            link.removeLast()
        }
        return link
    }

    private static func cleaned(link: Substring, scheme: Int) -> String {
        let page = link.prefix { $0 != "#" }, fragment = link[page.endIndex...]
        guard let mark = page.firstIndex(of: "?") else { return String(link) }
        let base = page[..<mark], query = page[page.index(after: mark)...]
        let address = base.dropFirst(scheme).prefix { $0 != "/" }
        let host = (address.split(separator: "@", omittingEmptySubsequences: false).last ?? "").prefix { $0 != ":" }.lowercased()
        let kept = query.split(separator: "&", omittingEmptySubsequences: false).filter { !isTracking(String($0.prefix { $0 != "=" }), host: host) }
        return kept.isEmpty ? "\(base)\(fragment)" : "\(base)?\(kept.joined(separator: "&"))\(fragment)"
    }

    // MARK: - Adding up

    /// A number as written, with `decimals` digits after the point.
    private struct Number {
        var value: Decimal
        var decimals: Int
        var commas: Bool

        var written: String {
            var parts = "\(value < 0 ? -value : value)".split(separator: ".").map(String.init)
            let part = parts.count > 1 ? parts.removeLast() : ""
            var whole = parts.first ?? "0"
            if commas {
                let digits = Array(whole)
                whole = digits.enumerated().map { i, c in (i > 0 && (digits.count - i) % 3 == 0 ? "," : "") + String(c) }.joined()
            }
            let zeros = String(repeating: "0", count: max(decimals - part.count, 0))
            return (value < 0 ? "-" : "") + whole + (decimals > 0 ? "." + part + zeros : "")
        }
    }

    private static let symbols: Set<Character> = ["$", "€", "£", "¥", "￥", "₹", "₩", "฿"]
    private static let codes = ["US$", "S$", "A$", "HK$", "NT$", "RM", "MYR", "USD", "SGD", "EUR", "GBP", "CNY", "RMB", "JPY", "HKD", "TWD", "THB", "IDR", "AUD", "Rp"]

    /// A whole word that is a number: "1,200.50", "-3", "RM12.00", "(5.00)" (minus, as in
    /// accounts), "5%". Not a date, a time, an ID with letters or one with zeros in front.
    private static func number(_ word: Substring) -> Number? {
        var w = word
        while let c = w.first, "\"'“”".contains(c) { w.removeFirst() }
        while let c = w.last, "\"'“”".contains(c) { w.removeLast() }
        while let c = w.last, ",;:.".contains(c) { w.removeLast() }
        var minus = false
        if w.first == "(" {
            minus = w.last == ")"
            w.removeFirst()
        }
        if w.last == ")" { w.removeLast() }
        func sign() {
            if w.first == "-" || w.first == "−" { w.removeFirst(); minus = true } else if w.first == "+" { w.removeFirst() }
        }
        sign()
        if let code = codes.first(where: w.hasPrefix) { w.removeFirst(code.count) } else if let c = w.first, symbols.contains(c) { w.removeFirst() }
        sign()
        if let code = codes.first(where: w.hasSuffix) { w.removeLast(code.count) } else if let c = w.last, symbols.contains(c) || c == "%" { w.removeLast() }

        let whole = w.prefix { $0 != "." }, part = w[whole.endIndex...].dropFirst()
        let commas = whole.contains(",")
        if commas {
            let groups = whole.split(separator: ",", omittingEmptySubsequences: false)
            guard (1...3).contains(groups[0].count), groups.dropFirst().allSatisfy({ $0.count == 3 }) else { return nil }
        }
        let digits = whole.filter { $0 != "," }
        // A Decimal holds 38 digits exactly.
        guard (1...38).contains(digits.count + part.count), digits.utf8.allSatisfy(isDigit), part.utf8.allSatisfy(isDigit),
              digits.count <= 1 || !digits.hasPrefix("0"),
              let value = Decimal(string: "\(digits.isEmpty ? "0" : digits).\(part.isEmpty ? "0" : part)", locale: Locale(identifier: "en_US_POSIX"))
        else { return nil }
        return Number(value: minus ? -value : value, decimals: part.count, commas: commas)
    }

    /// The numbers in `text` added up, exactly (no rounding), saying which they were. "." is the
    /// decimal point and "," groups thousands or separates numbers. nil for fewer than two.
    private static func sum(_ text: String) -> Outcome? {
        var found: [Number] = [], words = 0
        for line in lines(text) {
            let parts = line.split { $0.isWhitespace || $0 == "|" || $0 == ";" || $0 == "=" }
            for (i, word) in parts.enumerated() {
                // "1." or "2)" at the start of a line numbers the line.
                if i == 0, parts.count > 1, word.count > 1, word.last == "." || word.last == ")", word.dropLast().utf8.allSatisfy(isDigit) { continue }
                words += 1
                if let n = number(word) {
                    found.append(n)
                    continue
                }
                for separator in [Character(","), "+"] where word.contains(separator) {
                    let list = word.split(separator: separator)
                    let numbers = list.compactMap(number)
                    if numbers.count == list.count { found += numbers; break }
                }
            }
        }
        guard found.count >= 2 else { return nil }
        var total = Decimal(0)
        for n in found {
            var next = Decimal(), a = total, b = n.value
            // Anything else is a total too long to be exact.
            guard NSDecimalAdd(&next, &a, &b, .plain) == .noError else { return nil }
            total = next
        }
        let shown = 20
        var list = ""
        for n in found.prefix(shown) {
            if n.value < 0 { list += list.isEmpty ? "-" : " - " } else if !list.isEmpty { list += " + " }
            list += Number(value: abs(n.value), decimals: n.decimals, commas: n.commas).written
        }
        if found.count > shown { list += " …" }
        let result = Number(value: total, decimals: found.map(\.decimals).max() ?? 0, commas: found.contains(where: \.commas))
        return Outcome(text: result.written, note: "\(found.count) numbers: \(list)", copyOnly: true, fits: found.count * 2 >= words)
    }
}
