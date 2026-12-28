import Foundation

/// A conversion typed in Drawer's panel, worked out: `10 kg in lb`, `32f to c`, `5 miles in km`.
/// Pure. The rules are in `shared/panel-cases.json`, for Windows too, so the factors are here
/// rather than taken from Foundation.
struct Conversion: Equatable {
    /// "22.0462"
    let shown: String
    /// "lb"
    let unit: String
    /// The number alone, without commas.
    var copied: String { shown.replacingOccurrences(of: ",", with: "") }

    private enum Kind { case length, weight, volume, area, speed, time, size, temperature }

    private struct Unit {
        let kind: Kind
        let symbol: String
        /// How many of the kind's first unit one is.
        let factor: Decimal
        /// What 0 of it is, in kelvin.
        var zero: Decimal = 0
    }

    init?(_ typed: String) {
        let text = typed.trimmingCharacters(in: .whitespaces)
        let minus = text.hasPrefix("-") || text.hasPrefix("−")
        guard text.count <= 80, let (number, rest) = Sum.number(at: Substring(text).dropFirst(minus ? 1 : 0)) else { return nil }
        // "in" is a word here and also inches: the first place where both sides are units is the one.
        let words = rest.split(whereSeparator: \.isWhitespace).map(String.init)
        for (i, word) in words.enumerated() where i > 0 && ["in", "to", "as"].contains(word.lowercased()) {
            guard let from = Self.unit(words[..<i].joined(separator: " ")), let to = Self.unit(words[(i + 1)...].joined(separator: " ")),
                  from.kind == to.kind else { continue }
            let value = minus ? -number : number
            guard !minus || from.kind == .temperature else { return nil }
            let result = (value * from.factor + from.zero - to.zero) / to.factor
            // Four decimals, or for a small number its first six digits.
            let small = result != 0 && abs(result) < 1
            let zeros = small ? max(0, -Int(log10(NSDecimalNumber(decimal: abs(result)).doubleValue).rounded(.up))) : 0
            guard let shown = Sum.written(result, decimals: small ? min(zeros + 6, 20) : 4) else { return nil }
            (self.shown, unit) = (shown, to.symbol)
            return
        }
        return nil
    }

    private static func unit(_ name: String) -> Unit? { units[name.lowercased()] }

    private static let units: [String: Unit] = {
        var all: [String: Unit] = [:]
        func add(_ kind: Kind, _ list: [(String, String, String)]) {
            for (symbol, factor, names) in list {
                let unit = Unit(kind: kind, symbol: symbol, factor: Decimal(string: factor, locale: Locale(identifier: "en_US_POSIX"))!)
                for name in [symbol] + names.split(separator: "|").map(String.init) {
                    all[name.lowercased()] = unit
                    // "miles", "inches" and "feet" are named; the rest take an s.
                    if name.count > 3 { all[name.lowercased() + "s"] = all[name.lowercased() + "s"] ?? unit }
                }
            }
        }
        add(.length, [("mm", "0.001", "millimeter|millimetre"), ("cm", "0.01", "centimeter|centimetre"), ("m", "1", "meter|metre"),
                      ("km", "1000", "kilometer|kilometre"), ("in", "0.0254", "inch|inches|\""), ("ft", "0.3048", "foot|feet|'"),
                      ("yd", "0.9144", "yard"), ("mi", "1609.344", "mile"), ("nmi", "1852", "nautical mile")])
        add(.weight, [("mg", "0.001", "milligram"), ("g", "1", "gram"), ("kg", "1000", "kilo|kilogram"), ("t", "1000000", "tonne"),
                      ("oz", "28.349523125", "ounce"), ("lb", "453.59237", "lbs|pound"), ("st", "6350.29318", "stone")])
        add(.volume, [("ml", "1", "milliliter|millilitre"), ("l", "1000", "liter|litre"), ("m³", "1000000", "m3|cubic meter|cubic metre"),
                      ("tsp", "4.92892159375", "teaspoon"), ("tbsp", "14.78676478125", "tablespoon"), ("fl oz", "29.5735295625", "floz|fluid ounce"),
                      ("cup", "236.5882365", "cups"), ("pt", "473.176473", "pint"), ("qt", "946.352946", "quart"), ("gal", "3785.411784", "gallon")])
        add(.area, [("cm²", "0.0001", "cm2|sq cm|sqcm"), ("m²", "1", "m2|sq m|sqm|square meter|square metre"), ("km²", "1000000", "km2|sq km|sqkm"),
                    ("ft²", "0.09290304", "ft2|sq ft|sqft|square foot|square feet"), ("ac", "4046.8564224", "acre"), ("ha", "10000", "hectare"),
                    ("mi²", "2589988.110336", "mi2|sq mi|square mile")])
        add(.speed, [("km/h", "1", "kmh|kph"), ("mph", "1.609344", "mi/h"), ("m/s", "3.6", "mps"), ("kn", "1.852", "knot")])
        add(.time, [("ms", "0.001", "millisecond"), ("s", "1", "sec|secs|second"), ("min", "60", "mins|minute"), ("h", "3600", "hr|hrs|hour"),
                    ("days", "86400", "d|day"), ("weeks", "604800", "wk|week")])
        add(.size, [("B", "1", "byte"), ("KB", "1000", "kilobyte"), ("MB", "1000000", "megabyte"), ("GB", "1000000000", "gigabyte"), ("TB", "1000000000000", "terabyte"),
                    ("KiB", "1024", "kibibyte"), ("MiB", "1048576", "mebibyte"), ("GiB", "1073741824", "gibibyte"), ("TiB", "1099511627776", "tebibyte")])
        let fahrenheit = Decimal(5) / Decimal(9)
        for (symbol, factor, zero, names) in [("°C", Decimal(1), Decimal(string: "273.15")!, ["c", "°c", "celsius"]),
                                              ("°F", fahrenheit, Decimal(string: "273.15")! - 32 * fahrenheit, ["f", "°f", "fahrenheit"]),
                                              ("K", Decimal(1), Decimal(0), ["k", "kelvin"])] {
            for name in names { all[name] = Unit(kind: .temperature, symbol: symbol, factor: factor, zero: zero) }
        }
        return all
    }()
}
