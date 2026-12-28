//! A conversion typed in Drawer's panel, worked out: `10 kg in lb`, `32f to c`, `5 miles in km`.
//! Pure. The rules are in `shared/panel-cases.json`, and the factors are the Mac's.

use crate::panel::sum::{number, written};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Length,
    Weight,
    Volume,
    Area,
    Speed,
    Time,
    Size,
    Temperature,
}

#[derive(Clone, Copy)]
struct Unit {
    kind: Kind,
    symbol: &'static str,
    /// How many of the kind's first unit one is.
    factor: Decimal,
    /// What 0 of it is, in kelvin.
    zero: Decimal,
}

/// The number, with commas, and its unit: ("22.0462", "lb"). `None`: `typed` isn't a conversion.
pub fn conversion(typed: &str) -> Option<(String, &'static str)> {
    let text = typed.trim();
    let (minus, unsigned) = match text.strip_prefix(['-', '−']) {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if text.chars().count() > 80 {
        return None;
    }
    let (number, rest) = number(unsigned)?;
    // "in" is a word here and also inches: the first place where both sides are units is the one.
    let words: Vec<String> = rest.split_whitespace().map(str::to_lowercase).collect();
    let (from, to) = (1..words.len())
        .filter(|i| ["in", "to", "as"].contains(&words[*i].as_str()))
        .find_map(|i| Some((*UNITS.get(&words[..i].join(" "))?, *UNITS.get(&words[i + 1..].join(" "))?)).filter(|(from, to)| from.kind == to.kind))?;
    if minus && from.kind != Kind::Temperature {
        return None;
    }
    let value = if minus { -number } else { number };
    let result = value.checked_mul(from.factor)?.checked_add(from.zero)?.checked_sub(to.zero)?.checked_div(to.factor)?;
    // Four decimals, or for a small number its first six digits.
    let small = !result.is_zero() && result.abs() < Decimal::ONE;
    let decimals = if small { ((-result.abs().to_f64()?.log10().ceil()).max(0.0) as u32 + 6).min(20) } else { 4 };
    Some((written(result, decimals)?, to.symbol))
}

type Row = (&'static str, &'static str, &'static str);

/// Every name of every unit, in small letters.
static UNITS: LazyLock<HashMap<String, Unit>> = LazyLock::new(|| {
    let exact = |text: &str| Decimal::from_str_exact(text).expect("a factor");
    let mut all: HashMap<String, Unit> = HashMap::new();
    let mut add = |kind, list: &[Row]| {
        for &(symbol, factor, names) in list {
            let unit = Unit { kind, symbol, factor: exact(factor), zero: Decimal::ZERO };
            for name in std::iter::once(symbol).chain(names.split('|')).map(str::to_lowercase) {
                // "miles", "inches" and "feet" are named; the rest take an s.
                if name.chars().count() > 3 {
                    all.entry(format!("{name}s")).or_insert(unit);
                }
                all.insert(name, unit);
            }
        }
    };
    add(
        Kind::Length,
        &[
            ("mm", "0.001", "millimeter|millimetre"),
            ("cm", "0.01", "centimeter|centimetre"),
            ("m", "1", "meter|metre"),
            ("km", "1000", "kilometer|kilometre"),
            ("in", "0.0254", "inch|inches|\""),
            ("ft", "0.3048", "foot|feet|'"),
            ("yd", "0.9144", "yard"),
            ("mi", "1609.344", "mile"),
            ("nmi", "1852", "nautical mile"),
        ],
    );
    add(
        Kind::Weight,
        &[
            ("mg", "0.001", "milligram"),
            ("g", "1", "gram"),
            ("kg", "1000", "kilo|kilogram"),
            ("t", "1000000", "tonne"),
            ("oz", "28.349523125", "ounce"),
            ("lb", "453.59237", "lbs|pound"),
            ("st", "6350.29318", "stone"),
        ],
    );
    add(
        Kind::Volume,
        &[
            ("ml", "1", "milliliter|millilitre"),
            ("l", "1000", "liter|litre"),
            ("m³", "1000000", "m3|cubic meter|cubic metre"),
            ("tsp", "4.92892159375", "teaspoon"),
            ("tbsp", "14.78676478125", "tablespoon"),
            ("fl oz", "29.5735295625", "floz|fluid ounce"),
            ("cup", "236.5882365", "cups"),
            ("pt", "473.176473", "pint"),
            ("qt", "946.352946", "quart"),
            ("gal", "3785.411784", "gallon"),
        ],
    );
    add(
        Kind::Area,
        &[
            ("cm²", "0.0001", "cm2|sq cm|sqcm"),
            ("m²", "1", "m2|sq m|sqm|square meter|square metre"),
            ("km²", "1000000", "km2|sq km|sqkm"),
            ("ft²", "0.09290304", "ft2|sq ft|sqft|square foot|square feet"),
            ("ac", "4046.8564224", "acre"),
            ("ha", "10000", "hectare"),
            ("mi²", "2589988.110336", "mi2|sq mi|square mile"),
        ],
    );
    add(Kind::Speed, &[("km/h", "1", "kmh|kph"), ("mph", "1.609344", "mi/h"), ("m/s", "3.6", "mps"), ("kn", "1.852", "knot")]);
    add(
        Kind::Time,
        &[
            ("ms", "0.001", "millisecond"),
            ("s", "1", "sec|secs|second"),
            ("min", "60", "mins|minute"),
            ("h", "3600", "hr|hrs|hour"),
            ("days", "86400", "d|day"),
            ("weeks", "604800", "wk|week"),
        ],
    );
    add(
        Kind::Size,
        &[
            ("B", "1", "byte"),
            ("KB", "1000", "kilobyte"),
            ("MB", "1000000", "megabyte"),
            ("GB", "1000000000", "gigabyte"),
            ("TB", "1000000000000", "terabyte"),
            ("KiB", "1024", "kibibyte"),
            ("MiB", "1048576", "mebibyte"),
            ("GiB", "1073741824", "gibibyte"),
            ("TiB", "1099511627776", "tebibyte"),
        ],
    );
    let (freezing, fahrenheit) = (exact("273.15"), Decimal::from(5) / Decimal::from(9));
    for (symbol, factor, zero, names) in [
        ("°C", Decimal::ONE, freezing, ["c", "°c", "celsius"].as_slice()),
        ("°F", fahrenheit, freezing - Decimal::from(32) * fahrenheit, &["f", "°f", "fahrenheit"]),
        ("K", Decimal::ONE, Decimal::ZERO, &["k", "kelvin"]),
    ] {
        for name in names {
            all.insert(name.to_string(), Unit { kind: Kind::Temperature, symbol, factor, zero });
        }
    }
    all
});
