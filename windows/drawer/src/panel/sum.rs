//! A sum typed in Drawer's panel, worked out: `1250*1.08`, `15% of 85`, `(3 + 4) ^ 2`, `√144`.
//! Pure. The rules are in `shared/panel-cases.json`, for the Mac too.
//!
//! It says nothing rather than something wrong: about a number alone, a date, a phone number, or
//! text it doesn't understand to the end.

use rust_decimal::prelude::{FromPrimitive, ToPrimitive};
use rust_decimal::{Decimal, RoundingStrategy};

/// The answer as it's shown, with commas: "1,350". `None`: `typed` isn't a sum.
pub fn sum(typed: &str) -> Option<String> {
    let text = typed.trim();
    if text.chars().count() > 200 || is_date(text) || is_phone(text) {
        return None;
    }
    let text = text.to_lowercase().replace(['−', '–'], "-").replace(['×', '·'], "*").replace('÷', "/");
    let mut parser = Parser { rest: &text, worked: false, depth: 0 };
    written(parser.all()?, 10)
}

/// `2026-12-28`, `28/12/26`: made of digits and dashes, but no sum.
fn is_date(text: &str) -> bool {
    ['-', '/', '.'].into_iter().any(|by| {
        let parts: Vec<&str> = text.split(by).collect();
        let [a, b, c] = parts[..] else { return false };
        let digits = |s: &str, most: usize| (1..=most).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit());
        (a.len() == 4 && digits(a, 4) && digits(b, 2) && digits(c, 2)) || (digits(a, 2) && digits(b, 2) && digits(c, 4) && matches!(c.len(), 2 | 4))
    })
}

/// `1-800-555-0199`. Three short numbers with dashes are a sum again ("100-20-5").
fn is_phone(text: &str) -> bool {
    let mut parts = text.strip_prefix('+').unwrap_or(text).split('-');
    let first = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    first.ends_with(|c: char| c.is_ascii_digit())
        && first.bytes().all(|c| c.is_ascii_digit() || c == b' ')
        && rest.len() >= 2
        && rest.iter().all(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
        && text.bytes().filter(u8::is_ascii_digit).count() >= 9
}

/// `value` with commas, rounded to `decimals` places; `None` when it's too long to be exact.
pub fn written(value: Decimal, decimals: u32) -> Option<String> {
    if value.abs() >= Decimal::from_i128_with_scale(10i128.pow(25), 0) {
        return None;
    }
    let rounded = value.round_dp_with_strategy(decimals, RoundingStrategy::MidpointAwayFromZero).normalize();
    let text = rounded.abs().to_string();
    let (digits, fraction) = text.split_once('.').map_or((text.as_str(), None), |(d, f)| (d, Some(f)));
    let mut shown = String::from(if rounded.is_sign_negative() && !rounded.is_zero() { "-" } else { "" });
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            shown.push(',');
        }
        shown.push(c);
    }
    if let Some(fraction) = fraction {
        shown.push('.');
        shown.push_str(fraction);
    }
    Some(shown)
}

/// An answer as it's copied: without commas.
pub fn copied(shown: &str) -> String {
    shown.replace(',', "")
}

/// Reads a number at the start of `text`: digits, commas only between thousands, "." for
/// decimals. Gives it and what comes after.
pub fn number(text: &str) -> Option<(Decimal, &str)> {
    let bytes = text.as_bytes();
    let digits = |from: usize| bytes[from.min(bytes.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut end = digits(0);
    if (1..=3).contains(&end) {
        let mut with_commas = end;
        while bytes.get(with_commas) == Some(&b',') && digits(with_commas + 1) >= 3 {
            with_commas += 4;
        }
        if !matches!(bytes.get(with_commas), Some(c) if c.is_ascii_digit() || *c == b',') {
            end = with_commas;
        }
    }
    if bytes.get(end) == Some(&b'.') && digits(end + 1) > 0 {
        end += 1 + digits(end + 1);
    }
    let (word, rest) = text.split_at(end);
    // "1.2.3", "1,5" and "0123" are something else.
    let is_other = rest.starts_with(|c: char| c == '.' || c == ',' || c.is_numeric()) || (word.len() > 1 && word.starts_with('0') && !word.starts_with("0."));
    if word.is_empty() || is_other {
        return None;
    }
    let plain = word.replace(',', "");
    let plain = if plain.starts_with('.') { format!("0{plain}") } else { plain };
    Some((Decimal::from_str_exact(&plain).ok()?, rest))
}

/// A value, and whether it's only a percentage, such as the 10% of "200 + 10%".
type Part = (Decimal, bool);

/// `+ −`, then `× ÷ of`, then signs, roots and powers.
struct Parser<'a> {
    rest: &'a str,
    /// Something was worked out: a number alone is no sum.
    worked: bool,
    depth: u32,
}

impl Parser<'_> {
    fn all(&mut self) -> Option<Decimal> {
        // "=" in front, as in a spreadsheet, or at the end.
        self.take("=");
        let value = self.sum()?;
        self.take("=");
        (self.worked && self.rest.is_empty()).then_some(value)
    }

    fn take(&mut self, word: &str) -> bool {
        self.rest = self.rest.trim_start();
        let Some(after) = self.rest.strip_prefix(word) else { return false };
        self.rest = after.trim_start();
        true
    }

    fn sum(&mut self) -> Option<Decimal> {
        let mut total = self.product()?.0;
        loop {
            let minus = if self.take("+") {
                false
            } else if self.take("-") {
                true
            } else {
                return Some(total);
            };
            let (mut next, percent) = self.product()?;
            self.worked = true;
            // 200 + 10% is 220, as on a calculator.
            if percent {
                next = total.checked_mul(next)?;
            }
            total = if minus { total.checked_sub(next)? } else { total.checked_add(next)? };
        }
    }

    fn product(&mut self) -> Option<Part> {
        let (mut total, mut percent) = self.signed()?;
        loop {
            let divide = if self.take("*") || (percent && self.take("of ")) {
                false
            } else if self.take("/") {
                true
            } else if !total.is_zero() && self.take("x") {
                // 1920x1080, but not 0x12.
                false
            } else {
                return Some((total, percent));
            };
            let next = self.signed()?.0;
            self.worked = true;
            percent = false;
            // Dividing by 0 gives nothing.
            total = if divide { total.checked_div(next)? } else { total.checked_mul(next)? };
        }
    }

    /// `f`, unless it's too deep in brackets and signs already.
    fn deeper<T>(&mut self, f: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        if self.depth >= 50 {
            return None;
        }
        self.depth += 1;
        let result = f(self);
        self.depth -= 1;
        result
    }

    fn signed(&mut self) -> Option<Part> {
        self.deeper(|p| if p.take("-") { p.signed().map(|(value, percent)| (-value, percent)) } else { p.power() })
    }

    fn power(&mut self) -> Option<Part> {
        let base = self.single()?;
        if self.take("%") {
            self.worked = true;
            return Some((base.checked_div(Decimal::ONE_HUNDRED)?, true));
        }
        if !self.take("^") {
            return Some((base, false));
        }
        let exponent = self.signed()?.0;
        self.worked = true;
        Some((raise(base, exponent)?, false))
    }

    fn single(&mut self) -> Option<Decimal> {
        if self.take("√") || self.take("sqrt") {
            let of = self.deeper(Self::single)?;
            self.worked = true;
            return if of.is_sign_negative() && !of.is_zero() { None } else { raise(of, Decimal::new(5, 1)) };
        }
        if self.take("(") {
            return self.deeper(|p| p.sum().filter(|_| p.take(")")));
        }
        let (value, after) = number(self.rest)?;
        self.rest = after.trim_start();
        Some(value)
    }
}

fn raise(base: Decimal, exponent: Decimal) -> Option<Decimal> {
    let (number, power) = (base.to_f64()?, exponent.to_f64()?);
    let size = number.powf(power);
    if !size.is_finite() || size.abs() >= 1e25 {
        return None;
    }
    // Whole powers are worked out exactly; roots only as exactly as the PC can.
    if exponent.fract().is_zero() && (0.0..=200.0).contains(&power) {
        return (0..power as u32).try_fold(Decimal::ONE, |total, _| total.checked_mul(base));
    }
    // To 14 digits: 9 ^ 0.5 is 3, not 3.0000000000000004.
    Decimal::from_scientific(&format!("{size:.13e}")).ok().or_else(|| Decimal::from_f64(size))
}
