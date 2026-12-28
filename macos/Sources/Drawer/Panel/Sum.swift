import Foundation

/// A sum typed in Drawer's panel, worked out: `1250*1.08`, `15% of 85`, `(3 + 4) ^ 2`, `√144`.
/// Pure. The rules are in `shared/panel-cases.json`, for Windows too.
///
/// It says nothing rather than something wrong: about a number alone, a date, a phone number, or
/// text it doesn't understand to the end. (Not `NSExpression`, which ends the app on such text.)
struct Sum: Equatable {
    /// As it's shown, with commas: "1,350".
    let shown: String
    /// As it's copied: "1350".
    var copied: String { shown.replacingOccurrences(of: ",", with: "") }

    init?(_ typed: String) {
        let text = typed.trimmingCharacters(in: .whitespaces)
        guard text.count <= 200, !Self.isDateOrPhone(text) else { return nil }
        var parser = Parser(text)
        guard let value = parser.all(), let shown = Self.written(value, decimals: 10) else { return nil }
        self.shown = shown
    }

    /// `2026-12-28`, `28/12/26`, `1-800-555-0199`: made of digits and dashes, but no sum.
    private static func isDateOrPhone(_ text: String) -> Bool {
        func matches(_ pattern: String) -> Bool { text.range(of: "^(?:\(pattern))$", options: .regularExpression) != nil }
        if matches(#"\d{4}([-/.])\d{1,2}\1\d{1,2}"#) || matches(#"\d{1,2}([-/.])\d{1,2}\1(\d{4}|\d{2})"#) { return true }
        // Three short numbers with dashes are a sum again ("100-20-5").
        return matches(#"\+?[\d ]*\d-\d+(-\d+)+"#) && text.count(where: \.isNumber) >= 9
    }

    /// `value` with commas, rounded to `decimals` places; nil when it's too long to be exact.
    static func written(_ value: Decimal, decimals: Int) -> String? {
        guard value.isFinite, abs(value) < Decimal(sign: .plus, exponent: 25, significand: 1) else { return nil }
        var from = value, rounded = Decimal()
        NSDecimalRound(&rounded, &from, decimals, .plain)
        let parts = "\(abs(rounded))".split(separator: ".")
        let digits = Array(parts[0])
        let whole = digits.enumerated().map { i, c in (i > 0 && (digits.count - i) % 3 == 0 ? "," : "") + String(c) }.joined()
        return (rounded < 0 ? "-" : "") + whole + (parts.count > 1 ? "." + parts[1] : "")
    }

    /// Reads a number at the start of `text`: digits, commas only between thousands, "." for decimals.
    static func number(at text: Substring) -> (value: Decimal, rest: Substring)? {
        guard let end = text.range(of: #"^(\d{1,3}(,\d{3})+(?![\d,])|\d+)?(\.\d+)?"#, options: .regularExpression)?.upperBound, end > text.startIndex else { return nil }
        let word = text[..<end], rest = text[end...]
        // "1.2.3", "1,5" and "0123" are something else.
        if let next = rest.first, next == "." || next == "," || next.isNumber { return nil }
        if word.count > 1, word.first == "0", word.dropFirst().first != "." { return nil }
        guard let value = Decimal(string: word.replacingOccurrences(of: ",", with: ""), locale: Locale(identifier: "en_US_POSIX")) else { return nil }
        return (value, rest)
    }

    /// `+ −`, then `× ÷ of`, then signs, roots and powers.
    private struct Parser {
        private var rest: Substring
        /// Something was worked out: a number alone is no sum.
        private var worked = false
        private var depth = 0

        init(_ text: String) {
            rest = Substring(text.lowercased().replacingOccurrences(of: "−", with: "-").replacingOccurrences(of: "–", with: "-")
                .replacingOccurrences(of: "×", with: "*").replacingOccurrences(of: "·", with: "*").replacingOccurrences(of: "÷", with: "/"))
        }

        mutating func all() -> Decimal? {
            // "=" in front, as in a spreadsheet, or at the end.
            _ = take("=")
            guard let value = sum() else { return nil }
            _ = take("=")
            return worked && rest.isEmpty ? value : nil
        }

        private mutating func take(_ word: String) -> Bool {
            rest = rest.drop(while: \.isWhitespace)
            guard rest.hasPrefix(word) else { return false }
            rest = rest.dropFirst(word.count).drop(while: \.isWhitespace)
            return true
        }

        private mutating func sum() -> Decimal? {
            guard var total = product()?.value else { return nil }
            while true {
                let minus: Bool
                if take("+") { minus = false } else if take("-") { minus = true } else { return total }
                guard var next = product() else { return nil }
                worked = true
                // 200 + 10% is 220, as on a calculator.
                if next.percent { next.value = total * next.value }
                total = minus ? total - next.value : total + next.value
                guard total.isFinite else { return nil }
            }
        }

        /// `percent`: it's only that, such as the 10% of "200 + 10%".
        private mutating func product() -> (value: Decimal, percent: Bool)? {
            guard var (total, percent) = signed() else { return nil }
            while true {
                let divide: Bool
                if take("*") || (percent && take("of ")) { divide = false } else if take("/") { divide = true }
                // 1920x1080, but not 0x12.
                else if total != 0, rest.hasPrefix("x"), take("x") { divide = false } else { return (total, percent) }
                guard let next = signed()?.value, !divide || next != 0 else { return nil }
                worked = true
                percent = false
                total = divide ? total / next : total * next
                guard total.isFinite else { return nil }
            }
        }

        private mutating func signed() -> (value: Decimal, percent: Bool)? {
            depth += 1
            defer { depth -= 1 }
            guard depth < 50 else { return nil }
            if take("-") { return signed().map { (-$0.value, $0.percent) } }
            return power()
        }

        private mutating func power() -> (value: Decimal, percent: Bool)? {
            guard let base = single() else { return nil }
            if take("%") {
                worked = true
                return (base / 100, true)
            }
            guard take("^") else { return (base, false) }
            guard let exponent = signed()?.value, let value = Self.raise(base, to: exponent) else { return nil }
            worked = true
            return (value, false)
        }

        private mutating func single() -> Decimal? {
            if take("√") || take("sqrt") {
                guard let of = single(), of >= 0 else { return nil }
                worked = true
                return Self.raise(of, to: Decimal(string: "0.5")!)
            }
            if take("(") {
                depth += 1
                defer { depth -= 1 }
                guard depth < 50, let value = sum(), take(")") else { return nil }
                return value
            }
            guard let (value, after) = Sum.number(at: rest) else { return nil }
            rest = after.drop(while: \.isWhitespace)
            return value
        }

        private static func raise(_ base: Decimal, to exponent: Decimal) -> Decimal? {
            let power = NSDecimalNumber(decimal: exponent).doubleValue, number = NSDecimalNumber(decimal: base).doubleValue
            let size = pow(number, power)
            guard size.isFinite, Swift.abs(size) < 1e25 else { return nil }
            // Whole powers are worked out exactly; roots only as exactly as the Mac can.
            if exponent >= 0, exponent <= 200, power == power.rounded() { return Foundation.pow(base, Int(power)) }
            return Decimal(string: String(format: "%.14g", size), locale: Locale(identifier: "en_US_POSIX"))
        }
    }
}
